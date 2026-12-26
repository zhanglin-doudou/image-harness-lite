//! API 调用实现（dev-design §7）：请求组装 + 响应解析 + 脱敏错误。
//!
//! 契约：
//! - 认证统一 `Authorization: Bearer <api_key>`
//! - BodyStyle 由 `params_schema.image.type` 决定（types.rs）
//! - multipart 路线：文件字段 `image` + 文本字段 `prompt` + 额外参数文本字段
//! - JSON 路线：`image` = Base64 字符串（`string[]` 时为字符串数组，多图逐张编码），参数并入顶层
//! - system_prompt 注入 prompt 前缀（pipeline 负责拼接）
//! - 响应：`{"data":[{"b64_json"|"url": ...}, ...]}` 全量解析（多图/图层），兼容顶层 `b64_json`/`url`

pub mod types;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use ureq::unversioned::multipart::Form;

use crate::config::schema::{self, ImageEncoding, ProviderConfig};
use crate::error::{redact, AppError, AppResult};
use types::{BodyStyle, IMAGE_FIELD, PROMPT_FIELD};

/// 连接/整体超时（dev-design §7.3）
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const GLOBAL_TIMEOUT: Duration = Duration::from_secs(120);
/// 错误摘要截断长度（dev-design §9.2）
const SUMMARY_LIMIT: usize = 512;
/// 响应体读取上限（ureq 默认 10MB 不够容纳图层拆分/组图的多张 Base64 图，
/// 提高到 256MB；一次读入内存解析，超大结果建议改用 response_format=url）
const MAX_RESPONSE_SIZE: u64 = 256 * 1024 * 1024;

/// 单张结果图（OpenAI images/edits 风格）：b64_json 或 url 二选一
#[derive(Debug, Clone)]
pub struct ApiImage {
    pub b64_json: Option<String>,
    pub url: Option<String>,
}

/// 期望响应形态：`data` 数组**全量**解析（图层拆分/组图返回多张，dev-design §7.2）
#[derive(Debug, Clone)]
pub struct ApiResponse {
    pub images: Vec<ApiImage>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        // 非 2xx 不转为错误，便于读取响应体提取错误摘要
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(GLOBAL_TIMEOUT))
        .build()
        .new_agent()
}

/// 组装并发送请求。所有对外错误经 `error::redact` 脱敏（不含 api_key）。
/// `image_paths` 为压缩后的缓存图片；多图仅 `string[]`（`JsonBase64 { array: true }`）形态支持。
pub fn call(
    provider: &ProviderConfig,
    style: BodyStyle,
    prompt: &str,
    image_paths: &[PathBuf],
    params: &Value,
) -> AppResult<ApiResponse> {
    let auth = format!("Bearer {}", provider.api_key);
    let agent = agent();

    let result = (|| -> AppResult<(u16, Vec<u8>)> {
        let mut response = match style {
            BodyStyle::Multipart => {
                // 嵌套对象展开为点号字段名（dev-design §7.1），参数值需要活过 send 调用
                let param_pairs: Vec<(String, String)> = types::flatten_params(params);
                let mut form = Form::new().text(PROMPT_FIELD, prompt);
                for image_path in image_paths {
                    form = form
                        .file(IMAGE_FIELD, image_path)
                        .map_err(|e| AppError::Image(format!("读取图片失败：{e}")))?;
                }
                for (key, value) in &param_pairs {
                    form = form.text(key, value);
                }
                agent
                    .post(provider.api.as_str())
                    .header("Authorization", auth.as_str())
                    .send(form)
                    .map_err(map_ureq_err)?
            }
            BodyStyle::JsonBase64 { array } => {
                // 编码形态由 params_schema.image.encoding 决定（dev-design §3.2/§5.3）；
                // string[] 形态逐张编码组装数组，保持输入顺序
                let mut images_b64 = Vec::with_capacity(image_paths.len());
                for image_path in image_paths {
                    images_b64.push(match schema::image_encoding(&provider.params_schema) {
                        ImageEncoding::DataUrl => {
                            crate::image::base64::encode_data_url(image_path)?
                        }
                        ImageEncoding::Raw => crate::image::base64::encode_file(image_path)?,
                    });
                }
                let body = types::build_json_body(prompt, &images_b64, array, params)
                    .map_err(AppError::ConfigInvalid)?;
                agent
                    .post(provider.api.as_str())
                    .header("Authorization", auth.as_str())
                    .header("Content-Type", "application/json")
                    .send(body)
                    .map_err(map_ureq_err)?
            }
        };
        let status = response.status().as_u16();
        let bytes = read_body(response.body_mut())?;
        Ok((status, bytes))
    })();

    let (status, bytes) = result.map_err(|e| redact_error(e, &provider.api_key))?;
    if !(200..300).contains(&status) {
        let summary = extract_error_summary(&bytes);
        return Err(redact_error(
            AppError::Api { status, summary },
            &provider.api_key,
        ));
    }
    parse_response(&bytes).map_err(|e| redact_error(e, &provider.api_key))
}

/// 响应解析（纯函数）：`data` 数组全量解析（每项 b64_json / url 二选一），
/// 兼容顶层单图形态；无图片但含 error.message 时转为 Api 错误
pub fn parse_response(body: &[u8]) -> AppResult<ApiResponse> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| AppError::ApiUnexpectedResponse(summarize_bytes(body)))?;

    let mut images = Vec::new();
    if let Some(items) = value.get("data").and_then(Value::as_array) {
        for item in items {
            if let Some(image) = extract_image(item) {
                images.push(image);
            }
        }
    } else if let Some(image) = extract_image(&value) {
        images.push(image);
    }
    if !images.is_empty() {
        return Ok(ApiResponse { images });
    }

    if let Some(message) = value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(AppError::Api {
            status: 0,
            summary: message.to_string(),
        });
    }

    Err(AppError::ApiUnexpectedResponse(summarize_bytes(body)))
}

/// 单项提取：b64_json / url 二选一，都没有则跳过（如组图中失败项）
fn extract_image(item: &Value) -> Option<ApiImage> {
    let b64_json = item
        .get("b64_json")
        .and_then(Value::as_str)
        .map(str::to_string);
    let url = item.get("url").and_then(Value::as_str).map(str::to_string);
    if b64_json.is_some() || url.is_some() {
        Some(ApiImage { b64_json, url })
    } else {
        None
    }
}

/// 从错误响应体提取可读摘要：优先 `error.message`，否则截断原文
pub fn extract_error_summary(body: &[u8]) -> String {
    if let Ok(value) = serde_json::from_slice::<Value>(body) {
        if let Some(message) = value
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
        {
            return message.to_string();
        }
    }
    summarize_bytes(body)
}

/// 下载远程结果到本地（dev-design §7.2）
pub fn download(url: &str, dest: &Path) -> AppResult<()> {
    let mut response = agent().get(url).call().map_err(map_ureq_err)?;
    if !response.status().is_success() {
        return Err(AppError::Api {
            status: response.status().as_u16(),
            summary: "结果图片下载失败".to_string(),
        });
    }
    let bytes = read_body(response.body_mut())?;
    std::fs::write(dest, bytes).map_err(|e| AppError::Image(format!("写入结果图片失败：{e}")))
}

/// 错误脱敏（AGENT.md §3.2）：api_key 与 sk- 形态 token 一律剔除
pub fn redact_error(error: AppError, secret: &str) -> AppError {
    match error {
        AppError::Api { status, summary } => AppError::Api {
            status,
            summary: redact(&summary, &[secret]),
        },
        AppError::ApiUnexpectedResponse(summary) => {
            AppError::ApiUnexpectedResponse(redact(&summary, &[secret]))
        }
        AppError::Image(message) => AppError::Image(redact(&message, &[secret])),
        other => other,
    }
}

/// 读响应体：显式提高 ureq 的 10MB 默认上限（多图 Base64 响应会更大）
fn read_body(body: &mut ureq::Body) -> AppResult<Vec<u8>> {
    body.with_config()
        .limit(MAX_RESPONSE_SIZE)
        .read_to_vec()
        .map_err(map_ureq_err)
}

fn map_ureq_err(error: ureq::Error) -> AppError {
    AppError::Api {
        status: 0,
        summary: error.to_string(),
    }
}

fn summarize_bytes(body: &[u8]) -> String {
    let slice = &body[..body.len().min(SUMMARY_LIMIT)];
    String::from_utf8_lossy(slice).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: &str = "sk-super-secret";

    fn provider(url: &str) -> ProviderConfig {
        provider_with_schema(url, serde_yaml::Mapping::new())
    }

    fn provider_with_schema(url: &str, params_schema: serde_yaml::Mapping) -> ProviderConfig {
        ProviderConfig {
            name: "Test".to_string(),
            api: url.to_string(),
            params_schema,
            api_key: KEY.to_string(),
        }
    }

    #[test]
    fn parse_接受b64_json形态() {
        let resp = parse_response(br#"{"data":[{"b64_json":"AAA="}]}"#).unwrap();
        assert_eq!(resp.images.len(), 1);
        assert_eq!(resp.images[0].b64_json.as_deref(), Some("AAA="));
        assert!(resp.images[0].url.is_none());
    }

    #[test]
    fn parse_接受url形态() {
        let resp = parse_response(br#"{"data":[{"url":"https://cdn/x.png"}]}"#).unwrap();
        assert_eq!(resp.images[0].url.as_deref(), Some("https://cdn/x.png"));
    }

    #[test]
    fn parse_兼容顶层形态() {
        let resp = parse_response(br#"{"b64_json":"BBB="}"#).unwrap();
        assert_eq!(resp.images[0].b64_json.as_deref(), Some("BBB="));
    }

    #[test]
    fn parse_多图全量返回并保持顺序() {
        let resp = parse_response(
            r#"{"data":[
                {"b64_json":"BASE=","z_index":0,"name":"底图"},
                {"url":"https://cdn/layer-1.png","z_index":1},
                {"error":{"message":"layer failed"}}
            ]}"#
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(resp.images.len(), 2, "无图数据的条目跳过，其余全量返回");
        assert_eq!(resp.images[0].b64_json.as_deref(), Some("BASE="));
        assert_eq!(
            resp.images[1].url.as_deref(),
            Some("https://cdn/layer-1.png")
        );
    }

    #[test]
    fn parse_error对象转api错误() {
        let err = parse_response(br#"{"error":{"message":"quota exceeded"}}"#).unwrap_err();
        assert!(matches!(err, AppError::Api { summary, .. } if summary == "quota exceeded"));
    }

    #[test]
    fn parse_无图片且无error时截断摘要() {
        let err = parse_response(br#"{"data":[]}"#).unwrap_err();
        assert!(matches!(err, AppError::ApiUnexpectedResponse(s) if s.contains("data")));
    }

    #[test]
    fn parse_无法解析时截断摘要() {
        let err = parse_response(b"not json at all").unwrap_err();
        assert!(matches!(err, AppError::ApiUnexpectedResponse(s) if s.starts_with("not json")));
    }

    #[test]
    fn extract_error_summary_优先error_message() {
        assert_eq!(
            extract_error_summary(br#"{"error":{"message":"bad key sk-super-secret"}}"#),
            "bad key sk-super-secret"
        );
        assert_eq!(extract_error_summary(b"oops"), "oops");
    }

    #[test]
    fn redact_error_剔除api_key() {
        let err = AppError::Api {
            status: 401,
            summary: format!("unauthorized: {KEY}"),
        };
        let redacted = redact_error(err, KEY).to_string();
        assert!(!redacted.contains(KEY));
    }

    // ---------- mockito 集成：请求形态契约 ----------

    #[test]
    fn call_json路线_发送base64与参数() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("POST", "/edits")
            .match_header("authorization", format!("Bearer {KEY}").as_str())
            .match_body(mockito::Matcher::Regex(
                "\"image\":\"[A-Za-z0-9+/=]+\"".to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"data":[{"b64_json":"aGVsbG8="}]}"#)
            .create();

        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("in.png");
        std::fs::write(&image_path, tiny_png()).unwrap();

        let resp = call(
            &provider(&format!("{}/edits", server.url())),
            BodyStyle::JsonBase64 { array: false },
            "p",
            std::slice::from_ref(&image_path),
            &json!({"model": "m"}),
        )
        .unwrap();

        mock.assert();
        assert_eq!(resp.images[0].b64_json.as_deref(), Some("aGVsbG8="));
    }

    #[test]
    fn call_json路线_array形态_多图逐张编码入数组() {
        let mut server = mockito::Server::new();
        // 两张图（tiny_png 编码后同串）按数组形态逐张入 image 字段
        let mock = server
            .mock("POST", "/edits")
            .match_body(mockito::Matcher::Regex(
                r#""image":\["[A-Za-z0-9+/=]+","[A-Za-z0-9+/=]+"\]"#.to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"data":[{"b64_json":"aGVsbG8="}]}"#)
            .create();

        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.png");
        std::fs::write(&first, tiny_png()).unwrap();
        let mut second_bytes = tiny_png();
        second_bytes.push(0);
        let second = dir.path().join("second.png");
        std::fs::write(&second, second_bytes).unwrap();

        let resp = call(
            &provider(&format!("{}/edits", server.url())),
            BodyStyle::JsonBase64 { array: true },
            "p",
            &[first, second],
            &json!({}),
        )
        .unwrap();

        mock.assert();
        assert_eq!(resp.images[0].b64_json.as_deref(), Some("aGVsbG8="));
    }

    #[test]
    fn call_json路线_按encoding发送data_url() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("POST", "/edits")
            .match_body(mockito::Matcher::Regex(
                "\"image\":\"data:image/png;base64,[A-Za-z0-9+/=]+\"".to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"data":[{"b64_json":"aGVsbG8="}]}"#)
            .create();

        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("in.png");
        std::fs::write(&image_path, tiny_png()).unwrap();

        let schema: serde_yaml::Mapping =
            serde_yaml::from_str("image: {type: string, encoding: data-url}").unwrap();
        let resp = call(
            &provider_with_schema(&format!("{}/edits", server.url()), schema),
            BodyStyle::JsonBase64 { array: false },
            "p",
            std::slice::from_ref(&image_path),
            &json!({}),
        )
        .unwrap();

        mock.assert();
        assert_eq!(resp.images[0].b64_json.as_deref(), Some("aGVsbG8="));
    }

    #[test]
    fn call_multipart路线_发送文件字段() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("POST", "/edits")
            .match_header("authorization", format!("Bearer {KEY}").as_str())
            .match_body(mockito::Matcher::Regex("name=\"image\"".to_string()))
            .match_body(mockito::Matcher::Regex("name=\"prompt\"".to_string()))
            .with_status(200)
            .with_body(r#"{"data":[{"url":"https://cdn/x.png"}]}"#)
            .create();

        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("in.png");
        std::fs::write(&image_path, tiny_png()).unwrap();

        let resp = call(
            &provider(&format!("{}/edits", server.url())),
            BodyStyle::Multipart,
            "p",
            std::slice::from_ref(&image_path),
            &json!({"size": "512x512"}),
        )
        .unwrap();

        mock.assert();
        assert_eq!(resp.images[0].url.as_deref(), Some("https://cdn/x.png"));
    }

    #[test]
    fn call_非2xx_错误摘要脱敏() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("POST", "/edits")
            .with_status(401)
            .with_body(format!(r#"{{"error":{{"message":"bad key {KEY}"}}}}"#))
            .create();

        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("in.png");
        std::fs::write(&image_path, tiny_png()).unwrap();

        let err = call(
            &provider(&format!("{}/edits", server.url())),
            BodyStyle::Multipart,
            "p",
            std::slice::from_ref(&image_path),
            &json!({}),
        )
        .unwrap_err();

        mock.assert();
        let text = err.to_string();
        assert!(!text.contains(KEY), "错误信息不得回显 api_key：{text}");
        assert!(text.contains("bad key"));
    }

    #[test]
    fn download_结果落盘() {
        let mut server = mockito::Server::new();
        let mock = server
            .mock("GET", "/out.png")
            .with_status(200)
            .with_body(b"PNGDATA")
            .create();

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.png");
        download(&format!("{}/out.png", server.url()), &dest).unwrap();

        mock.assert();
        assert_eq!(std::fs::read(&dest).unwrap(), b"PNGDATA");
    }

    fn tiny_png() -> Vec<u8> {
        use image::{ImageEncoder, Rgb, RgbImage};
        let img = RgbImage::from_fn(4, 4, |x, y| Rgb([x as u8, y as u8, 9]));
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(img.as_raw(), 4, 4, image::ExtendedColorType::Rgb8)
            .unwrap();
        buf
    }

    /// 联调样例图（size x size）：宽高 > 14px；图生图总像素 ≥ 196、
    /// 图层拆分总像素 ≥ 512x512（262144px），按场景传入尺寸
    fn sample_png(size: u32) -> Vec<u8> {
        use image::{ImageEncoder, Rgb, RgbImage};
        let img = RgbImage::from_fn(size, size, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(img.as_raw(), size, size, image::ExtendedColorType::Rgb8)
            .unwrap();
        buf
    }

    // ---------- 联调冒烟：内置预置 + 真实 API（需 ARK_API_KEY 与外网） ----------

    /// 用内置预置「火山方舟图片生成API」打通真实链路：预置解析 → 请求组装
    /// （data-url Base64 + 预置默认参数）→ Bearer 鉴权 → 响应解析。
    /// 默认忽略；联调时运行 `scripts/ark-smoke.sh`（自动加载 .env 的 ARK_API_KEY）。
    /// 注意：api_key 只从环境变量读取，不入代码/日志（AGENT.md §3.2、§8）。
    #[test]
    #[ignore = "需要 ARK_API_KEY 与外网，联调时手动运行"]
    fn live_火山方舟预置_图生图() {
        use base64::Engine;

        use crate::config::schema::image_style;

        let api_key = std::env::var("ARK_API_KEY")
            .expect("请先在 .env 配置 ARK_API_KEY 并注入环境变量（见 scripts/ark-smoke.sh）");
        let preset = crate::config::presets::list()
            .into_iter()
            .find(|p| p.id == "volcano-ark-image-generation")
            .expect("内置预置应存在");

        let params =
            types::merge_params(&preset.params_schema, &json!({})).expect("预置默认参数应可合并");
        let mut provider = provider_with_schema(&preset.api, preset.params_schema.clone());
        provider.api_key = api_key;

        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("input.png");
        std::fs::write(&image_path, sample_png(64)).unwrap();

        let resp = call(
            &provider,
            BodyStyle::from(image_style(&provider.params_schema)),
            "给这张图添加一圈细的红色边框",
            std::slice::from_ref(&image_path),
            &params,
        )
        .expect("预置链路应调用成功（检查 ARK_API_KEY 是否有效、模型是否开通）");

        // 响应契约：response_format=b64_json → data[0].b64_json 可解码为合法图片
        let b64 = resp.images[0].b64_json.clone().expect("应返回 b64_json");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .expect("b64_json 应为合法 Base64");
        image::load_from_memory(&bytes).expect("返回内容应为合法图片");
    }

    /// 图层拆分冒烟：`layer_decomposition` + `layer_decomposition_options`（点号嵌套键）
    /// 走完整链路，断言多图全量返回（底图 + 图层）且每张都是合法图片。
    #[test]
    #[ignore = "需要 ARK_API_KEY 与外网，联调时手动运行"]
    fn live_火山方舟预置_图层拆分() {
        use base64::Engine;

        use crate::config::schema::image_style;

        let api_key = std::env::var("ARK_API_KEY")
            .expect("请先在 .env 配置 ARK_API_KEY 并注入环境变量（见 scripts/ark-smoke.sh）");
        let preset = crate::config::presets::list()
            .into_iter()
            .find(|p| p.id == "volcano-ark-image-generation")
            .expect("内置预置应存在");

        let params = types::merge_params(
            &preset.params_schema,
            &json!({
                "layer_decomposition": true,
                "layer_decomposition_options.max_images": 3
            }),
        )
        .expect("图层拆分参数应可合并");
        assert_eq!(
            params["layer_decomposition_options"]["max_images"],
            json!(3),
            "点号嵌套键应展开为嵌套对象"
        );

        let mut provider = provider_with_schema(&preset.api, preset.params_schema.clone());
        provider.api_key = api_key;

        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("input.png");
        // 图层拆分要求总像素 ≥ 512x512（262144px），取 512x512
        std::fs::write(&image_path, sample_png(512)).unwrap();

        let resp = call(
            &provider,
            BodyStyle::from(image_style(&provider.params_schema)),
            "把这张图拆分为背景和主体两个图层",
            std::slice::from_ref(&image_path),
            &params,
        )
        .expect("图层拆分链路应调用成功（检查模型是否支持图层拆分）");

        assert!(!resp.images.is_empty(), "应返回底图与图层多张图片");
        for image in &resp.images {
            let raw = match (&image.b64_json, &image.url) {
                (Some(b64), _) => base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .expect("b64_json 应为合法 Base64"),
                (None, Some(url)) => {
                    let dest = dir.path().join("layer.png");
                    download(url, &dest).expect("图层 URL 应可下载");
                    std::fs::read(&dest).unwrap()
                }
                _ => panic!("每张图应有 b64_json 或 url"),
            };
            image::load_from_memory(&raw).expect("返回内容应为合法图片");
        }
    }
}

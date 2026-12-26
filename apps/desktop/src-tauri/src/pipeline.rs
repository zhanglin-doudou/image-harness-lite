//! 发送流水线（dev-design §6）：一次完成 PRD §3.2.3 的 1–7 步。
//!
//! 失败语义（契约）：
//! - API 调用前失败（无配置/配置无效/图片处理）→ 直接返回错误，不写消息
//! - API 调用失败 → user 消息保留（status: done）、assistant 标记 failed（脱敏摘要），
//!   返回错误；前端刷新后可对 failed 消息重试
//! - 重试以原 user 消息的 image_refs（旧数据 image_ref）/text/params 重跑请求，复用压缩缓存

use std::path::{Path, PathBuf};

use serde_json::Value;
use uuid::Uuid;

use crate::api::{self, types::BodyStyle};
use crate::config;
use crate::config::schema::{self, AppSettings, ProviderConfig};
use crate::conversation::store::MessageStore;
use crate::conversation::{self, trim, Message, Role, Status};
use crate::error::{AppError, AppResult};
use crate::image;

#[derive(Debug, Clone)]
pub struct SendInput {
    /// 输入图片绝对路径；多图仅 `params_schema.image.type: string[]` 形态支持
    pub image_paths: Vec<PathBuf>,
    pub prompt: String,
    /// 当前配置文件名；为空时回退 settings.current_provider_file
    pub provider_file: String,
    pub param_overrides: Value,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SendResult {
    pub user: Message,
    pub assistant: Message,
}

/// 进度阶段（前端经 `send_progress` 事件消费）
pub const PHASE_COMPRESSING: &str = "compressing";
pub const PHASE_REQUESTING: &str = "requesting";
pub const PHASE_SAVING: &str = "saving";

/// 发送图片 + 提示词（dev-design §6 步骤 1–7）
pub fn send_message(
    store: &dyn MessageStore,
    config_dir: &Path,
    cache_root: &Path,
    input: &SendInput,
    progress: &dyn Fn(&str),
) -> AppResult<SendResult> {
    // 1–2：当前配置（IPC 传入优先，回退 settings）
    let settings = config::load_settings(config_dir)?;
    let provider_file = if input.provider_file.is_empty() {
        settings.current_provider_file.clone()
    } else {
        Some(input.provider_file.clone())
    }
    .ok_or(AppError::NoProvider)?;
    let provider = load_provider(config_dir, &provider_file)?;

    // 3：逐张压缩 + 缓存去重（命中跳过压缩）；多图仅 `string[]` 形态支持（dev-design §7.1）
    let style = BodyStyle::from(schema::image_style(&provider.params_schema));
    if input.image_paths.is_empty() {
        return Err(AppError::Image("请先选择图片".to_string()));
    }
    if input.image_paths.len() > 1 && !matches!(style, BodyStyle::JsonBase64 { array: true }) {
        return Err(AppError::Image(
            "当前配置的图片传输格式不支持多张图片，请只保留一张".to_string(),
        ));
    }

    progress(PHASE_COMPRESSING);
    let mut compressed_images = Vec::with_capacity(input.image_paths.len());
    for image_path in &input.image_paths {
        let compressed = image::prepare(image_path, &cache_root.join(crate::cache::IMAGES_DIR))?;
        log::debug!(
            "图片处理：{}（{} -> {} bytes，缓存命中 {}，sha256 {}）",
            compressed.path.display(),
            compressed.bytes_before,
            compressed.bytes_after,
            compressed.from_cache,
            compressed.sha256
        );
        compressed_images.push(compressed);
    }

    // 4–5：参数合并与请求形态（API 调用前失败不写消息）
    let params = api::types::merge_params(&provider.params_schema, &input.param_overrides)
        .map_err(AppError::ConfigInvalid)?;
    let prompt = build_prompt(&settings, &input.prompt);

    // 引用存相对缓存根的路径（dev-design D5）；image_ref 保留第一张兼容旧数据
    let image_refs: Vec<String> = compressed_images
        .iter()
        .map(|compressed| cache_relative(&compressed.path, cache_root))
        .collect();

    let user = Message {
        id: Uuid::new_v4().to_string(),
        role: Role::User,
        text: input.prompt.clone(),
        image_ref: image_refs.first().cloned(),
        image_refs,
        result_ref: None,
        result_refs: Vec::new(),
        provider_name: Some(provider.name.clone()),
        provider_file: Some(provider_file.clone()),
        params: Some(params.clone()),
        created_at: conversation::now_ts(),
        status: Status::Done,
        ref_cleared: false,
    };

    // 6：API 调用（保持输入顺序逐张发送）
    progress(PHASE_REQUESTING);
    let image_paths: Vec<PathBuf> = compressed_images
        .iter()
        .map(|compressed| compressed.path.clone())
        .collect();
    let response = api::call(&provider, style, &prompt, &image_paths, &params);

    let assistant = match response {
        Ok(response) => {
            progress(PHASE_SAVING);
            let result_refs = save_result(cache_root, &user.id, &response)?;
            Message {
                id: Uuid::new_v4().to_string(),
                role: Role::Assistant,
                text: String::new(),
                image_ref: None,
                image_refs: Vec::new(),
                result_ref: result_refs.first().cloned(),
                result_refs,
                provider_name: Some(provider.name.clone()),
                provider_file: Some(provider_file),
                params: Some(params),
                created_at: conversation::now_ts(),
                status: Status::Done,
                ref_cleared: false,
            }
        }
        Err(error) => {
            // 用户输入不丢：user 消息（done）+ assistant 失败摘要（脱敏）
            let assistant = Message {
                id: Uuid::new_v4().to_string(),
                role: Role::Assistant,
                text: error.to_string(),
                image_ref: None,
                image_refs: Vec::new(),
                result_ref: None,
                result_refs: Vec::new(),
                provider_name: Some(provider.name.clone()),
                provider_file: Some(provider_file),
                params: Some(params),
                created_at: conversation::now_ts(),
                status: Status::Failed,
                ref_cleared: false,
            };
            append_and_trim(store, vec![user.clone(), assistant.clone()])?;
            return Err(error);
        }
    };

    // 7：落盘消息
    append_and_trim(store, vec![user.clone(), assistant.clone()])?;
    Ok(SendResult { user, assistant })
}

/// 重试：以原 user 消息的 image_refs（旧数据 image_ref）/text/params 重跑请求（dev-design §6 失败语义）
pub fn retry_message(
    store: &dyn MessageStore,
    config_dir: &Path,
    cache_root: &Path,
    message_id: &str,
    progress: &dyn Fn(&str),
) -> AppResult<Message> {
    let mut messages = store.load()?;

    let index = messages
        .iter()
        .position(|m| m.id == message_id && m.role == Role::Assistant)
        .ok_or_else(|| AppError::Storage("找不到待重试的消息".to_string()))?;

    // 找它前面最近的 user 消息作为输入来源
    let user = messages[..index]
        .iter()
        .rev()
        .find(|m| m.role == Role::User)
        .cloned()
        .ok_or_else(|| AppError::Storage("找不到原始用户消息".to_string()))?;

    let image_refs: Vec<String> = if user.image_refs.is_empty() {
        user.image_ref.iter().cloned().collect()
    } else {
        user.image_refs.clone()
    };
    if image_refs.is_empty() {
        return Err(AppError::Image("原图片已清理，无法重试".to_string()));
    }
    let image_paths: Vec<PathBuf> = image_refs.iter().map(|r| cache_root.join(r)).collect();
    if image_paths.iter().any(|p| !p.exists()) {
        return Err(AppError::Image("原图片缓存已清理，请重新发送".to_string()));
    }

    let failed = &messages[index];
    let provider_file = failed
        .provider_file
        .clone()
        .or_else(|| {
            config::load_settings(config_dir)
                .ok()
                .and_then(|s| s.current_provider_file)
        })
        .ok_or(AppError::NoProvider)?;
    let provider = load_provider(config_dir, &provider_file)?;
    let style = BodyStyle::from(schema::image_style(&provider.params_schema));
    // 多图仅 `string[]` 形态支持（dev-design §7.1），切换配置后重试多图需拒绝
    if image_paths.len() > 1 && !matches!(style, BodyStyle::JsonBase64 { array: true }) {
        return Err(AppError::Image(
            "当前配置的图片传输格式不支持多张图片，请只保留一张".to_string(),
        ));
    }

    let settings = config::load_settings(config_dir)?;
    let prompt = build_prompt(&settings, &user.text);
    // 参数直接用发送时的合并快照（dev-design §3.2.2 params）
    let params = failed
        .params
        .clone()
        .or_else(|| user.params.clone())
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

    progress(PHASE_REQUESTING);
    let response = api::call(&provider, style, &prompt, &image_paths, &params);

    let now = conversation::now_ts();
    match response {
        Ok(response) => {
            progress(PHASE_SAVING);
            let result_refs = save_result(cache_root, &user.id, &response)?;
            let updated = &mut messages[index];
            updated.text = String::new();
            updated.result_ref = result_refs.first().cloned();
            updated.result_refs = result_refs;
            updated.status = Status::Done;
            updated.created_at = now;
            let updated = updated.clone();
            trim::trim(&mut messages, now);
            store.save(&messages)?;
            Ok(updated)
        }
        Err(error) => {
            let updated = &mut messages[index];
            updated.text = error.to_string();
            updated.result_ref = None;
            updated.result_refs.clear();
            updated.status = Status::Failed;
            updated.created_at = now;
            trim::trim(&mut messages, now);
            store.save(&messages)?;
            Err(error)
        }
    }
}

fn load_provider(config_dir: &Path, provider_file: &str) -> AppResult<ProviderConfig> {
    let providers_dir = config_dir.join(config::PROVIDERS_DIR);
    config::load(&providers_dir, provider_file)
}

/// system_prompt 注入 prompt 前缀（dev-design §7.1）
fn build_prompt(settings: &AppSettings, user_prompt: &str) -> String {
    let system_prompt = if settings.system_prompt.trim().is_empty() {
        schema::DEFAULT_SYSTEM_PROMPT
    } else {
        settings.system_prompt.as_str()
    };
    format!("{system_prompt}\n\n{user_prompt}")
}

/// 结果落盘（dev-design §7.2）：逐张解码 b64_json / 下载 url，写
/// `cache/results/<user_id>-<n>.png`（n 从 1 起，多图/图层逐张落盘）；
/// 下载失败的条目保留远程 URL 供前端直显。返回全部引用（保持接口返回顺序）。
fn save_result(
    cache_root: &Path,
    user_message_id: &str,
    response: &api::ApiResponse,
) -> AppResult<Vec<String>> {
    if response.images.is_empty() {
        return Err(AppError::ApiUnexpectedResponse(
            "响应中没有图片数据".to_string(),
        ));
    }

    let results_dir = cache_root.join(crate::cache::RESULTS_DIR);
    std::fs::create_dir_all(&results_dir)
        .map_err(|e| AppError::Image(format!("创建结果目录失败：{e}")))?;

    let mut refs = Vec::new();
    for (index, image) in response.images.iter().enumerate() {
        let file_name = format!("{user_message_id}-{}.png", index + 1);
        let dest = results_dir.join(&file_name);
        let relative = format!("{}/{}", crate::cache::RESULTS_DIR, file_name);

        if let Some(b64) = &image.b64_json {
            use ::base64::{engine::general_purpose::STANDARD, Engine};
            let bytes = STANDARD
                .decode(b64)
                .map_err(|e| AppError::ApiUnexpectedResponse(format!("结果图片解码失败：{e}")))?;
            std::fs::write(&dest, bytes)
                .map_err(|e| AppError::Image(format!("写入结果图片失败：{e}")))?;
            refs.push(relative);
        } else if let Some(url) = &image.url {
            refs.push(match api::download(url, &dest) {
                Ok(()) => relative,
                Err(_) => url.clone(),
            });
        }
    }
    Ok(refs)
}

fn append_and_trim(store: &dyn MessageStore, new_messages: Vec<Message>) -> AppResult<()> {
    let mut messages = store.load()?;
    messages.extend(new_messages);
    trim::trim(&mut messages, conversation::now_ts());
    store.save(&messages)
}

/// 消息引用存相对缓存根的路径（dev-design D5）
fn cache_relative(path: &Path, cache_root: &Path) -> String {
    path.strip_prefix(cache_root)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::store::JsonFileStore;
    use ::image::{ImageEncoder, Rgb, RgbImage};
    use serde_json::json;
    use std::sync::Mutex;
    use tempfile::tempdir;

    const KEY: &str = "sk-test-key";

    struct Env {
        _dir: tempfile::TempDir,
        config_dir: PathBuf,
        cache_root: PathBuf,
        store: JsonFileStore,
        image_path: PathBuf,
        server: mockito::ServerGuard,
    }

    /// 搭建测试环境：配置目录 + settings + 提供商 YAML + 图片 + JSON store + mock 服务
    fn setup_env(schema_yaml: &str) -> Env {
        let dir = tempdir().unwrap();
        let config_dir = dir.path().join("config");
        let cache_root = dir.path().join("cache");
        let providers_dir = config_dir.join(config::PROVIDERS_DIR);
        std::fs::create_dir_all(&providers_dir).unwrap();
        std::fs::create_dir_all(&cache_root).unwrap();

        let mut params_schema: serde_yaml::Mapping =
            serde_yaml::from_str(schema_yaml).expect("测试 schema 合法");

        let server = mockito::Server::new();
        let config = ProviderConfig {
            name: "Test Provider".to_string(),
            api: format!("{}/edits", server.url()),
            params_schema: std::mem::take(&mut params_schema),
            api_key: KEY.to_string(),
        };
        config::save(&providers_dir, Some("test.yaml"), &config).unwrap();
        config::save_settings(
            &config_dir,
            &AppSettings {
                current_provider_file: Some("test.yaml".to_string()),
                system_prompt: "系统提示".to_string(),
            },
        )
        .unwrap();

        let image_path = dir.path().join("input.png");
        std::fs::write(&image_path, tiny_png()).unwrap();

        let store = JsonFileStore::new(config_dir.join("conversations.json"));
        Env {
            _dir: dir,
            config_dir,
            cache_root,
            store,
            image_path,
            server,
        }
    }

    fn tiny_png() -> Vec<u8> {
        let img = RgbImage::from_fn(8, 8, |x, y| Rgb([x as u8, y as u8, 7]));
        let mut buf = Vec::new();
        ::image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(img.as_raw(), 8, 8, ::image::ExtendedColorType::Rgb8)
            .unwrap();
        buf
    }

    fn send_input(env: &Env, overrides: Value) -> SendInput {
        SendInput {
            image_paths: vec![env.image_path.clone()],
            prompt: "用户提示词".to_string(),
            provider_file: "test.yaml".to_string(),
            param_overrides: overrides,
        }
    }

    /// 多图输入：在环境目录下另写一张内容不同的图，与主图一起发送
    fn send_input_multi(env: &Env, overrides: Value) -> SendInput {
        let second = env.image_path.with_file_name("second.png");
        let mut bytes = tiny_png();
        bytes.push(0);
        std::fs::write(&second, bytes).unwrap();
        SendInput {
            image_paths: vec![env.image_path.clone(), second],
            ..send_input(env, overrides)
        }
    }

    #[test]
    fn send_多图输入_string数组形态_逐张写入image_refs() {
        let mut env = setup_env("image: {type: 'string[]'}");
        // 两张图（内容不同）逐张 base64 编码组成数组
        let mock = env
            .server
            .mock("POST", "/edits")
            .match_body(mockito::Matcher::Regex(
                r#""image":\["[A-Za-z0-9+/=]+","[A-Za-z0-9+/=]+"\]"#.to_string(),
            ))
            .with_status(200)
            .with_body(r#"{"data":[{"b64_json":"aGVsbG8="}]}"#)
            .create();

        let result = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input_multi(&env, json!({})),
            &|_| {},
        )
        .unwrap();

        mock.assert();
        assert_eq!(result.user.image_refs.len(), 2, "两张输入图逐条落引用");
        assert_eq!(
            result.user.image_ref.as_deref(),
            Some(result.user.image_refs[0].as_str()),
            "image_ref 兼容旧数据取第一张"
        );
        let images_dir = env.cache_root.join(crate::cache::IMAGES_DIR);
        let cache_files = std::fs::read_dir(images_dir).unwrap().count();
        assert_eq!(cache_files, 2, "两张不同图片各一份压缩缓存");
    }

    #[test]
    fn send_多图输入_非数组形态拒绝且不写消息() {
        let mut env = setup_env("image: {type: string}");
        let mock = env.server.mock("POST", "/edits").expect(0).create();

        let err = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input_multi(&env, json!({})),
            &|_| {},
        )
        .unwrap_err();

        mock.assert();
        assert!(matches!(err, AppError::Image(_)));
        assert!(err.to_string().contains("不支持多张图片"));
        assert!(
            env.store.load().unwrap().is_empty(),
            "API 调用前失败不写消息"
        );
    }

    #[test]
    fn send_成功链路_写消息与结果落盘() {
        let mut env = setup_env("image: {type: string}\nmodel: {type: string, default: m1}");
        let mock = env
            .server
            .mock("POST", "/edits")
            .with_status(200)
            .with_body(r#"{"data":[{"b64_json":"aGVsbG8="}]}"#)
            .create();

        let phases: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let result = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({"model": "m2"})),
            &|p| phases.lock().unwrap().push(p.to_string()),
        )
        .unwrap();

        mock.assert();
        assert_eq!(result.user.role, Role::User);
        assert_eq!(result.user.status, Status::Done);
        assert_eq!(result.user.text, "用户提示词");
        assert!(result
            .user
            .image_ref
            .as_deref()
            .unwrap()
            .starts_with("images/"));
        // 快照：provider 名/文件 + 合并后参数
        assert_eq!(result.user.provider_name.as_deref(), Some("Test Provider"));
        assert_eq!(result.user.provider_file.as_deref(), Some("test.yaml"));
        assert_eq!(result.user.params.as_ref().unwrap()["model"], "m2");

        assert_eq!(result.assistant.status, Status::Done);
        let result_ref = result.assistant.result_ref.as_deref().unwrap();
        assert!(result_ref.starts_with("results/"));
        // 单图：result_refs 与 result_ref（第一张）一致
        assert_eq!(result.assistant.result_refs, vec![result_ref.to_string()]);
        // b64 "aGVsbG8=" = "hello"
        let result_file = env.cache_root.join(result_ref);
        assert_eq!(std::fs::read(result_file).unwrap(), b"hello");

        let messages = env.store.load().unwrap();
        assert_eq!(messages.len(), 2);

        // 进度事件：压缩/请求/保存
        let phases = phases.lock().unwrap().clone();
        assert_eq!(
            phases,
            vec![PHASE_COMPRESSING, PHASE_REQUESTING, PHASE_SAVING]
        );
    }

    #[test]
    fn send_多图响应_全部结果落盘() {
        let mut env = setup_env("image: {type: string}");
        // 图层拆分形态：底图 + 图层两张（b64 "aGVsbG8=" = "hello"、"d29ybGQ=" = "world"）
        let mock = env
            .server
            .mock("POST", "/edits")
            .with_status(200)
            .with_body(
                r#"{"data":[{"b64_json":"aGVsbG8=","z_index":0},{"b64_json":"d29ybGQ=","z_index":1}]}"#,
            )
            .create();

        let result = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({})),
            &|_| {},
        )
        .unwrap();

        mock.assert();
        let result_refs = &result.assistant.result_refs;
        assert_eq!(result_refs.len(), 2, "多图应全部落盘");
        assert_eq!(
            result.assistant.result_ref.as_deref(),
            Some(result_refs[0].as_str())
        );
        let contents: Vec<Vec<u8>> = result_refs
            .iter()
            .map(|reference| std::fs::read(env.cache_root.join(reference)).unwrap())
            .collect();
        assert_eq!(contents[0], b"hello".to_vec());
        assert_eq!(contents[1], b"world".to_vec());
    }

    #[test]
    fn send_同图二次_命中压缩缓存() {
        let mut env = setup_env("image: {type: string}");
        let mock = env
            .server
            .mock("POST", "/edits")
            .expect(2)
            .with_status(200)
            .with_body(r#"{"data":[{"b64_json":"aGVsbG8="}]}"#)
            .create();

        let first = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({})),
            &|_| {},
        )
        .unwrap();
        let second = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({})),
            &|_| {},
        )
        .unwrap();

        mock.assert();
        assert_eq!(first.user.image_ref, second.user.image_ref);
        let images_dir = env.cache_root.join(crate::cache::IMAGES_DIR);
        let cache_files = std::fs::read_dir(images_dir).unwrap().count();
        assert_eq!(cache_files, 1, "同一图片只应有一个压缩缓存文件");
    }

    #[test]
    fn send_api失败_保留输入并标记failed_且脱敏() {
        let mut env = setup_env("image: {type: string}");
        let mock = env
            .server
            .mock("POST", "/edits")
            .with_status(500)
            .with_body(format!(r#"{{"error":{{"message":"boom {KEY}"}}}}"#))
            .create();

        let err = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({})),
            &|_| {},
        )
        .unwrap_err();

        mock.assert();
        let text = err.to_string();
        assert!(!text.contains(KEY), "命令错误不得回显 api_key：{text}");

        let messages = env.store.load().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, Role::User);
        assert_eq!(messages[0].status, Status::Done);
        assert_eq!(messages[0].text, "用户提示词", "用户输入不丢");
        assert_eq!(messages[1].status, Status::Failed);
        assert!(!messages[1].text.contains(KEY), "失败摘要不得回显 api_key");
        assert!(messages[1].text.contains("boom"));
    }

    #[test]
    fn retry_成功后assistant更新为done() {
        let mut env = setup_env("image: {type: string}");
        // 第一次失败
        env.server
            .mock("POST", "/edits")
            .with_status(502)
            .with_body(r#"{"error":{"message":"upstream down"}}"#)
            .create();
        send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({})),
            &|_| {},
        )
        .unwrap_err();

        let failed_id = env
            .store
            .load()
            .unwrap()
            .iter()
            .find(|m| m.status == Status::Failed)
            .unwrap()
            .id
            .clone();

        // 重试成功
        let mock = env
            .server
            .mock("POST", "/edits")
            .with_status(200)
            .with_body(r#"{"data":[{"b64_json":"aGVsbG8="}]}"#)
            .create();
        let updated = retry_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &failed_id,
            &|_| {},
        )
        .unwrap();

        mock.assert();
        assert_eq!(updated.status, Status::Done);
        assert!(updated.result_ref.is_some());
        assert_eq!(updated.result_refs.len(), 1);

        let messages = env.store.load().unwrap();
        assert_eq!(messages.len(), 2, "重试不新增消息");
        assert_eq!(messages[1].status, Status::Done);
    }

    #[test]
    fn retry_原图已清理时报错() {
        let mut env = setup_env("image: {type: string}");
        env.server
            .mock("POST", "/edits")
            .with_status(500)
            .with_body(r#"{"error":{"message":"x"}}"#)
            .create();
        send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({})),
            &|_| {},
        )
        .unwrap_err();

        crate::cache::clear_images(&env.cache_root).unwrap();
        let failed_id = env
            .store
            .load()
            .unwrap()
            .iter()
            .find(|m| m.status == Status::Failed)
            .unwrap()
            .id
            .clone();

        let err = retry_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &failed_id,
            &|_| {},
        )
        .unwrap_err();
        assert!(matches!(err, AppError::Image(_)));
    }

    #[test]
    fn send_无当前配置_不写消息() {
        let env = setup_env("");
        config::save_settings(
            &env.config_dir,
            &AppSettings {
                current_provider_file: None,
                system_prompt: String::new(),
            },
        )
        .unwrap();

        let mut input = send_input(&env, json!({}));
        input.provider_file = String::new();

        let err = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &input,
            &|_| {},
        )
        .unwrap_err();

        assert!(matches!(err, AppError::NoProvider));
        assert!(env.store.load().unwrap().is_empty());
    }

    #[test]
    fn send_配置无效_不写消息() {
        let env = setup_env("");
        // 覆盖为非法配置文件
        std::fs::write(
            env.config_dir.join(config::PROVIDERS_DIR).join("test.yaml"),
            "name: X\napi: not-a-url\napi_key: sk-x\n",
        )
        .unwrap();

        let err = send_message(
            &env.store,
            &env.config_dir,
            &env.cache_root,
            &send_input(&env, json!({})),
            &|_| {},
        )
        .unwrap_err();

        assert!(matches!(err, AppError::ConfigInvalid(_)));
        assert!(env.store.load().unwrap().is_empty());
    }
}

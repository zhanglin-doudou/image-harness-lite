//! 提供商配置与应用设置的数据模型及校验（dev-design §3.1–§3.2）。

use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value};

/// 默认系统提示词（settings.system_prompt 为空时使用）
pub const DEFAULT_SYSTEM_PROMPT: &str =
    "你是一个图像编辑助手，根据用户的提示词对输入图片进行修改或重绘。";

/// 提供商 YAML 顶层四字段白名单（AGENT.md §3.1 硬约束）
const TOP_LEVEL_KEYS: [&str; 4] = ["name", "api", "params_schema", "api_key"];

/// 保留项 `params_schema.image` 的取值：决定图片传输格式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFieldStyle {
    /// `type: string` → JSON + Base64 字符串
    Base64String,
    /// `type: string[]` → JSON + Base64 数组
    Base64Array,
    /// `type: multipart` 或省略 → multipart 二进制文件字段
    Multipart,
}

/// 保留项 `params_schema.image.encoding` 的取值：Base64 包装形态（dev-design §3.2）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageEncoding {
    /// `raw` 或省略 → 纯 Base64 字符串
    Raw,
    /// `data-url` → `data:image/<格式>;base64,<base64>`
    DataUrl,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProviderConfig {
    pub name: String,
    pub api: String,
    #[serde(default)]
    pub params_schema: Mapping,
    pub api_key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AppSettings {
    #[serde(default)]
    pub current_provider_file: Option<String>,
    #[serde(default)]
    pub system_prompt: String,
}

/// 在 mapping 中按键名取值（避免 serde_yaml Index API 差异）；api::types 参数合并也使用
pub(crate) fn get_key<'a>(mapping: &'a Mapping, key: &str) -> Option<&'a Value> {
    mapping
        .iter()
        .find(|(k, _)| k.as_str() == Some(key))
        .map(|(_, v)| v)
}

/// 解析提供商 YAML：先做四字段白名单，再反序列化
pub fn parse_provider(yaml: &str) -> Result<ProviderConfig, String> {
    let value: Value = serde_yaml::from_str(yaml).map_err(|e| format!("YAML 解析失败：{e}"))?;
    let mapping = value
        .as_mapping()
        .ok_or_else(|| "顶层必须是 mapping（键值对）".to_string())?;

    for (k, _) in mapping {
        let key = k.as_str().unwrap_or("");
        if !TOP_LEVEL_KEYS.contains(&key) {
            return Err(format!(
                "未知顶层字段：{key}（只允许 name/api/params_schema/api_key）"
            ));
        }
    }

    let config: ProviderConfig =
        serde_yaml::from_value(value).map_err(|e| format!("字段校验失败：{e}"))?;
    validate_fields(&config)?;
    Ok(config)
}

/// 字段级校验（不含 name 全局唯一性，唯一性在 config::save 时按目录检查）
pub fn validate_fields(config: &ProviderConfig) -> Result<(), String> {
    if config.api_key.trim().is_empty() {
        return Err("api_key 不能为空".to_string());
    }
    validate_template(&config.name, &config.api, &config.params_schema)
}

/// name/api/params_schema 三项校验；预置模板复用（预置不含 api_key，dev-design §4.7）
pub fn validate_template(name: &str, api: &str, params_schema: &Mapping) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("name 不能为空".to_string());
    }

    match url::Url::parse(api) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() => {}
        _ => return Err(format!("api 不是合法的 http(s) URL：{api}")),
    }

    validate_params_schema(params_schema)
}

/// params_schema 校验：普通参数 type ∈ {string, number, integer, boolean}；
/// 保留项 image 的 type ∈ {string, string[], multipart}（dev-design §3.2）
pub fn validate_params_schema(schema: &Mapping) -> Result<(), String> {
    for (key, value) in schema {
        let key = key
            .as_str()
            .ok_or_else(|| "params_schema 的键必须是字符串".to_string())?;

        let entry = value
            .as_mapping()
            .ok_or_else(|| format!("params_schema.{key} 必须是 mapping"))?;
        let entry_type = get_key(entry, "type")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("params_schema.{key} 缺少 type"))?;

        if key == "image" {
            match entry_type {
                "string" | "string[]" | "multipart" => {}
                other => {
                    return Err(format!(
                        "params_schema.image.type 取值非法：{other}（只允许 string/string[]/multipart）"
                    ))
                }
            }
            // 保留项只允许 type/encoding 两个键（dev-design §3.2）
            for (entry_key, _) in entry {
                match entry_key.as_str().unwrap_or("") {
                    "type" | "encoding" => {}
                    other => {
                        return Err(format!(
                            "params_schema.image 含未知键：{other}（只允许 type/encoding）"
                        ))
                    }
                }
            }
            if let Some(encoding) = get_key(entry, "encoding") {
                if entry_type == "multipart" {
                    return Err(
                        "params_schema.image.encoding 仅对 string/string[] 有效".to_string()
                    );
                }
                match encoding.as_str() {
                    Some("raw") | Some("data-url") => {}
                    other => {
                        return Err(format!(
                        "params_schema.image.encoding 取值非法：{other:?}（只允许 raw/data-url）"
                    ))
                    }
                }
            }
        } else {
            match entry_type {
                "string" | "number" | "integer" | "boolean" => {}
                other => {
                    return Err(format!(
                        "params_schema.{key}.type 取值非法：{other}（只允许 string/number/integer/boolean）"
                    ))
                }
            }
        }
    }
    Ok(())
}

/// 解析图片传输格式（dev-design §7.1）
pub fn image_style(schema: &Mapping) -> ImageFieldStyle {
    match get_key(schema, "image")
        .and_then(|v| v.as_mapping())
        .and_then(|m| get_key(m, "type"))
        .and_then(Value::as_str)
    {
        Some("string") => ImageFieldStyle::Base64String,
        Some("string[]") => ImageFieldStyle::Base64Array,
        // "multipart" 与未指定统一走 multipart
        _ => ImageFieldStyle::Multipart,
    }
}

/// 解析 Base64 包装形态（dev-design §3.2）；未声明按 raw
pub fn image_encoding(schema: &Mapping) -> ImageEncoding {
    match get_key(schema, "image")
        .and_then(|v| v.as_mapping())
        .and_then(|m| get_key(m, "encoding"))
        .and_then(Value::as_str)
    {
        Some("data-url") => ImageEncoding::DataUrl,
        _ => ImageEncoding::Raw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_schema(yaml: &str) -> Mapping {
        serde_yaml::from_str(yaml).expect("测试 schema 合法")
    }

    fn sample_yaml() -> String {
        r#"
name: "OpenAI Images"
api: "https://api.example.com/v1/images/edits"
params_schema:
  model:
    type: string
    default: "gpt-image-1"
api_key: "sk-test"
"#
        .to_string()
    }

    #[test]
    fn parse_接受四字段配置() {
        let cfg = parse_provider(&sample_yaml()).expect("应解析成功");
        assert_eq!(cfg.name, "OpenAI Images");
    }

    #[test]
    fn parse_拒绝未知顶层字段() {
        let yaml = sample_yaml() + "extra: 1\n";
        let err = parse_provider(&yaml).unwrap_err();
        assert!(err.contains("未知顶层字段"));
    }

    #[test]
    fn parse_拒绝非法url() {
        let yaml = sample_yaml().replace("https://api.example.com/v1/images/edits", "not a url");
        assert!(parse_provider(&yaml).is_err());
    }

    #[test]
    fn parse_拒绝空api_key() {
        let yaml = sample_yaml().replace("sk-test", " ");
        assert!(parse_provider(&yaml).is_err());
    }

    #[test]
    fn params_schema_校验普通参数与保留项() {
        assert!(validate_params_schema(&parse_schema("model: {type: string}")).is_ok());
        assert!(validate_params_schema(&parse_schema("image: {type: \"string[]\"}")).is_ok());
        assert!(validate_params_schema(&parse_schema("image: {type: multipart}")).is_ok());
        assert!(validate_params_schema(&Mapping::new()).is_ok());
        assert!(validate_params_schema(&parse_schema("bad: {type: \"string[]\"}")).is_err());
        assert!(validate_params_schema(&parse_schema("image: {type: number}")).is_err());
    }

    #[test]
    fn image_style_按schema分派() {
        assert_eq!(
            image_style(&parse_schema("image: {type: string}")),
            ImageFieldStyle::Base64String
        );
        assert_eq!(
            image_style(&parse_schema("image: {type: \"string[]\"}")),
            ImageFieldStyle::Base64Array
        );
        assert_eq!(
            image_style(&parse_schema("image: {type: multipart}")),
            ImageFieldStyle::Multipart
        );
        assert_eq!(image_style(&Mapping::new()), ImageFieldStyle::Multipart);
    }

    #[test]
    fn image_encoding_按schema分派() {
        assert_eq!(
            image_encoding(&parse_schema("image: {type: string, encoding: data-url}")),
            ImageEncoding::DataUrl
        );
        assert_eq!(
            image_encoding(&parse_schema("image: {type: string, encoding: raw}")),
            ImageEncoding::Raw
        );
        assert_eq!(
            image_encoding(&parse_schema("image: {type: string}")),
            ImageEncoding::Raw
        );
        assert_eq!(image_encoding(&Mapping::new()), ImageEncoding::Raw);
    }

    #[test]
    fn params_schema_校验image编码形态与未知键() {
        assert!(
            validate_params_schema(&parse_schema("image: {type: string, encoding: data-url}"))
                .is_ok()
        );
        assert!(validate_params_schema(&parse_schema(
            "image: {type: \"string[]\", encoding: raw}"
        ))
        .is_ok());
        assert!(
            validate_params_schema(&parse_schema("image: {type: string, encoding: nope}")).is_err()
        );
        assert!(validate_params_schema(&parse_schema("image: {type: string, foo: 1}")).is_err());
        // encoding 仅对 string/string[] 有意义，multipart 声明属未知组合，拒绝
        assert!(validate_params_schema(&parse_schema(
            "image: {type: multipart, encoding: data-url}"
        ))
        .is_err());
    }

    #[test]
    fn validate_template_不校验api_key() {
        assert!(validate_template(
            "n",
            "https://api.example.com/v1/images",
            &parse_schema("model: {type: string}")
        )
        .is_ok());
        assert!(
            validate_template("", "https://api.example.com/v1/images", &Mapping::new()).is_err()
        );
        assert!(validate_template("n", "not a url", &Mapping::new()).is_err());
    }
}

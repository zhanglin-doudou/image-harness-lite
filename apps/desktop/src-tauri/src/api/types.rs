//! 请求契约与纯函数（dev-design §7.1）：
//! - `BodyStyle` 由 `params_schema.image.type` 决定（D2）
//! - 参数合并只接受 schema 内 key（排除保留项 `image`），类型校验
//! - JSON 请求体构造为纯函数，便于单测

use serde_json::{json, Value};
use serde_yaml::Mapping;

use crate::config::schema::{get_key, ImageFieldStyle};

/// 请求中的固定字段名（MVP 协议不抽象图片字段名，dev-design §7.1）
pub const PROMPT_FIELD: &str = "prompt";
pub const IMAGE_FIELD: &str = "image";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyStyle {
    /// multipart/form-data：二进制文件字段 `image`
    Multipart,
    /// application/json：`image` 为 Base64 字符串或字符串数组
    JsonBase64 { array: bool },
}

impl From<ImageFieldStyle> for BodyStyle {
    fn from(style: ImageFieldStyle) -> Self {
        match style {
            ImageFieldStyle::Base64String => BodyStyle::JsonBase64 { array: false },
            ImageFieldStyle::Base64Array => BodyStyle::JsonBase64 { array: true },
            ImageFieldStyle::Multipart => BodyStyle::Multipart,
        }
    }
}

/// 参数合并（dev-design §7.1 params 合并）：
/// schema 默认值 ← 用户覆盖值；仅 schema 内 key（排除保留项 `image`）；
/// 类型不符报错；schema 外的覆盖值直接丢弃。
pub fn merge_params(schema: &Mapping, overrides: &Value) -> Result<Value, String> {
    let mut merged = serde_json::Map::new();

    for (key, entry) in schema {
        let key = key
            .as_str()
            .ok_or_else(|| "params_schema 的键必须是字符串".to_string())?;
        if key == IMAGE_FIELD {
            continue;
        }
        let entry = entry
            .as_mapping()
            .ok_or_else(|| format!("params_schema.{key} 必须是 mapping"))?;
        let entry_type = get_key(entry, "type")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("params_schema.{key} 缺少 type"))?;

        let value = match overrides.get(key) {
            Some(v) if !v.is_null() => {
                if !value_matches_type(entry_type, v) {
                    return Err(format!("参数 {key} 类型不符：期望 {entry_type}"));
                }
                v.clone()
            }
            _ => match get_key(entry, "default") {
                Some(default) => serde_json::to_value(default)
                    .map_err(|e| format!("params_schema.{key} 默认值非法：{e}"))?,
                None => continue,
            },
        };
        merged.insert(key.to_string(), value);
    }

    Ok(Value::Object(merged))
}

/// JSON 请求体（`image.type` = string/string[]）；`prompt` 已注入 system_prompt
pub fn build_json_body(
    prompt: &str,
    image_b64: &str,
    array: bool,
    params: &Value,
) -> Result<String, String> {
    let mut body = match params {
        Value::Object(map) => map.clone(),
        _ => serde_json::Map::new(),
    };
    body.insert(PROMPT_FIELD.to_string(), json!(prompt));
    body.insert(
        IMAGE_FIELD.to_string(),
        if array {
            json!([image_b64])
        } else {
            json!(image_b64)
        },
    );
    serde_json::to_string(&Value::Object(body)).map_err(|e| e.to_string())
}

/// multipart 表单文本字段：字符串原样，其余值序列化为 JSON 文本
pub fn value_to_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn value_matches_type(entry_type: &str, value: &Value) -> bool {
    match entry_type {
        "string" => value.is_string(),
        "number" => value.is_f64() || value.is_i64() || value.is_u64(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema(yaml: &str) -> Mapping {
        serde_yaml::from_str(yaml).expect("测试 schema 合法")
    }

    #[test]
    fn body_style_由image字段格式决定() {
        assert_eq!(
            BodyStyle::from(ImageFieldStyle::Base64String),
            BodyStyle::JsonBase64 { array: false }
        );
        assert_eq!(
            BodyStyle::from(ImageFieldStyle::Base64Array),
            BodyStyle::JsonBase64 { array: true }
        );
        assert_eq!(
            BodyStyle::from(ImageFieldStyle::Multipart),
            BodyStyle::Multipart
        );
    }

    #[test]
    fn merge_使用schema默认值() {
        let s = schema("model: {type: string, default: gpt-image-1}");
        let merged = merge_params(&s, &json!({})).unwrap();
        assert_eq!(merged, json!({"model": "gpt-image-1"}));
    }

    #[test]
    fn merge_用户覆盖默认值() {
        let s = schema("size: {type: string, default: 1024x1024}");
        let merged = merge_params(&s, &json!({"size": "512x512"})).unwrap();
        assert_eq!(merged, json!({"size": "512x512"}));
    }

    #[test]
    fn merge_排除保留项image() {
        let s = schema("image: {type: string}\nmodel: {type: string, default: m}");
        let merged = merge_params(&s, &json!({})).unwrap();
        assert!(merged.get("image").is_none());
        assert_eq!(merged.get("model").unwrap(), "m");
    }

    #[test]
    fn merge_丢弃schema外的覆盖值() {
        let s = schema("model: {type: string, default: m}");
        let merged = merge_params(&s, &json!({"hack": "x"})).unwrap();
        assert!(merged.get("hack").is_none());
    }

    #[test]
    fn merge_类型不符报错() {
        let s = schema("n: {type: integer, default: 1}\nb: {type: boolean}");
        assert!(merge_params(&s, &json!({"n": "oops"})).is_err());
        assert!(merge_params(&s, &json!({"b": 1})).is_err());
        assert!(merge_params(&s, &json!({"n": 2})).is_ok());
    }

    #[test]
    fn json请求体_按array形态包装image() {
        let body = build_json_body("p", "AAA", false, &json!({"model": "m"})).unwrap();
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["prompt"], "p");
        assert_eq!(value["image"], "AAA");
        assert_eq!(value["model"], "m");

        let body = build_json_body("p", "AAA", true, &json!({})).unwrap();
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["image"], json!(["AAA"]));
    }

    #[test]
    fn value_to_text_字符串原样其余序列化() {
        assert_eq!(value_to_text(&json!("s")), "s");
        assert_eq!(value_to_text(&json!(12)), "12");
    }
}

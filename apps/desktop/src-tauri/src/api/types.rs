//! 请求契约与纯函数（dev-design §7.1）：
//! - `BodyStyle` 由 `params_schema.image.type` 决定（D2）
//! - 参数合并只接受 schema 内 key（排除保留项 `image`），类型校验
//! - JSON 请求体构造为纯函数，便于单测

use serde_json::{json, Value};
use serde_yaml::Mapping;

use crate::config::schema::{get_key, option_values, value_matches_type, ImageFieldStyle};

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
/// 类型不符报错；声明了 `options` 的参数取值必须命中枚举；
/// 点号嵌套键（§3.2）展开为嵌套对象；schema 外的覆盖值直接丢弃。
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
                if let Some(options) = option_values(entry) {
                    if !options.contains(v) {
                        return Err(format!(
                            "参数 {key} 的取值不在可选范围内，请从下拉选项中选择"
                        ));
                    }
                }
                v.clone()
            }
            _ => match get_key(entry, "default") {
                Some(default) => serde_json::to_value(default)
                    .map_err(|e| format!("params_schema.{key} 默认值非法：{e}"))?,
                None => continue,
            },
        };
        insert_nested(&mut merged, key, value)?;
    }

    Ok(Value::Object(merged))
}

/// 点号嵌套键插入（dev-design §3.2）：`a.b` → `{"a": {"b": …}}`；
/// 中间节点已存在且非对象时报嵌套冲突
fn insert_nested(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    value: Value,
) -> Result<(), String> {
    let mut segments: Vec<&str> = key.split('.').collect();
    let last = segments
        .pop()
        .filter(|segment| !segment.is_empty())
        .ok_or_else(|| format!("参数键非法：{key}"))?;
    let mut cursor = map;
    for segment in segments {
        let node = cursor
            .entry(segment.to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        cursor = node
            .as_object_mut()
            .ok_or_else(|| format!("参数键存在嵌套冲突：{key}"))?;
    }
    cursor.insert(last.to_string(), value);
    Ok(())
}

/// multipart 文本字段展开（dev-design §7.1）：嵌套对象展开为点号字段名，
/// 如 `layer_decomposition_options.max_images=30`
pub fn flatten_params(params: &Value) -> Vec<(String, String)> {
    fn walk(prefix: &str, value: &Value, out: &mut Vec<(String, String)>) {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    let nested = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    walk(&nested, child, out);
                }
            }
            other => out.push((prefix.to_string(), value_to_text(other))),
        }
    }

    let mut flattened = Vec::new();
    if let Value::Object(map) = params {
        for (key, value) in map {
            walk(key, value, &mut flattened);
        }
    }
    flattened
}

/// JSON 请求体（`image.type` = string/string[]）；`prompt` 已注入 system_prompt
/// JSON 请求体（dev-design §7.1）：`image` 承载形态由 `array` 决定——
/// `string[]` 形态（`array=true`）为 Base64 字符串数组（多图逐张入数组）；
/// `string` 形态仅接受单张，多图直接报错
pub fn build_json_body(
    prompt: &str,
    images_b64: &[String],
    array: bool,
    params: &Value,
) -> Result<String, String> {
    if images_b64.is_empty() {
        return Err("至少需要一张图片".to_string());
    }
    let mut body = match params {
        Value::Object(map) => map.clone(),
        _ => serde_json::Map::new(),
    };
    body.insert(PROMPT_FIELD.to_string(), json!(prompt));
    body.insert(
        IMAGE_FIELD.to_string(),
        if array {
            json!(images_b64)
        } else if images_b64.len() == 1 {
            json!(images_b64[0])
        } else {
            return Err("当前配置的 image 为单字符串形态，不支持多张图片".to_string());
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
    fn merge_点号键展开为嵌套对象() {
        let s = schema(
            "layer_decomposition_options.max_images: {type: integer, default: 30}\nlayer_decomposition_options.text_recognition: {type: boolean}",
        );
        let merged = merge_params(
            &s,
            &json!({"layer_decomposition_options.text_recognition": true}),
        )
        .unwrap();
        assert_eq!(
            merged,
            json!({"layer_decomposition_options": {"max_images": 30, "text_recognition": true}})
        );
    }

    #[test]
    fn merge_options取值约束() {
        let s = schema("bg: {type: string, options: [auto, transparent]}");
        assert!(merge_params(&s, &json!({"bg": "transparent"})).is_ok());
        let err = merge_params(&s, &json!({"bg": "red"})).unwrap_err();
        assert!(err.contains("不在可选范围"));
    }

    #[test]
    fn flatten_嵌套对象展开为点号字段() {
        let flattened = flatten_params(&json!({
            "model": "m",
            "layer_decomposition_options": {"max_images": 30}
        }));
        assert_eq!(flattened.len(), 2);
        assert!(flattened.contains(&("model".to_string(), "m".to_string())));
        assert!(flattened.contains(&(
            "layer_decomposition_options.max_images".to_string(),
            "30".to_string()
        )));
    }

    #[test]
    fn json请求体_按array形态包装image() {
        let body =
            build_json_body("p", &["AAA".to_string()], false, &json!({"model": "m"})).unwrap();
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["prompt"], "p");
        assert_eq!(value["image"], "AAA");
        assert_eq!(value["model"], "m");

        let body = build_json_body("p", &["AAA".to_string()], true, &json!({})).unwrap();
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["image"], json!(["AAA"]));
    }

    #[test]
    fn json请求体_array形态多图逐张入数组() {
        let body = build_json_body(
            "p",
            &["AAA".to_string(), "BBB".to_string(), "CCC".to_string()],
            true,
            &json!({}),
        )
        .unwrap();
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["image"], json!(["AAA", "BBB", "CCC"]));
    }

    #[test]
    fn json请求体_单字符串形态拒绝多图与空图() {
        assert!(build_json_body("p", &[], true, &json!({})).is_err());
        let err = build_json_body(
            "p",
            &["AAA".to_string(), "BBB".to_string()],
            false,
            &json!({}),
        )
        .unwrap_err();
        assert!(err.contains("不支持多张图片"));
    }

    #[test]
    fn value_to_text_字符串原样其余序列化() {
        assert_eq!(value_to_text(&json!("s")), "s");
        assert_eq!(value_to_text(&json!(12)), "12");
    }
}

//! 预置提供商模板（dev-design §4.7、PRD §3.1.6）：编译期内置，仅含 name/api/params_schema。
//! 预置不是 `providers/*.yaml`，不参与配置扫描；应用预置 = 前端预填表单 → `config::save` 新建。

use serde::Serialize;
use serde_yaml::{Mapping, Value};

use crate::config::schema::{self, get_key};

/// 预置模板（不含 api_key，由用户在“从预置新增”时填写）
#[derive(Debug, Clone, Serialize)]
pub struct ProviderPreset {
    /// 稳定 id：即 `presets/<id>.yaml` 的文件名（去扩展名）
    pub id: String,
    pub name: String,
    pub api: String,
    pub params_schema: Mapping,
}

/// 内置预置定义：(id, YAML)
const PRESETS: &[(&str, &str)] = &[(
    "volcano-ark-image-generation",
    include_str!("../../presets/volcano-ark-image-generation.yaml"),
)];

/// 全部预置模板；解析失败的条目跳过（单测保证内置模板合法，dev-design §13.1）
pub fn list() -> Vec<ProviderPreset> {
    PRESETS
        .iter()
        .filter_map(|(id, raw)| parse(id, raw).ok())
        .collect()
}

/// 解析单个预置：顶层仅 name/api/params_schema 三键，三项复用 schema 校验（无 api_key）
pub fn parse(id: &str, raw: &str) -> Result<ProviderPreset, String> {
    let value: Value =
        serde_yaml::from_str(raw).map_err(|e| format!("预置 {id} YAML 解析失败：{e}"))?;
    let mapping = value
        .as_mapping()
        .ok_or_else(|| format!("预置 {id} 顶层必须是 mapping（键值对）"))?;

    for (k, _) in mapping {
        match k.as_str().unwrap_or("") {
            "name" | "api" | "params_schema" => {}
            other => {
                return Err(format!(
                    "预置 {id} 未知顶层字段：{other}（只允许 name/api/params_schema）"
                ))
            }
        }
    }

    let text = |key: &str| -> Result<String, String> {
        get_key(mapping, key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("预置 {id} 缺少 {key} 或其不是字符串"))
    };
    let name = text("name")?;
    let api = text("api")?;
    let params_schema = match get_key(mapping, "params_schema") {
        None => Mapping::new(),
        Some(Value::Mapping(m)) => m.clone(),
        Some(_) => return Err(format!("预置 {id} 的 params_schema 必须是 mapping")),
    };

    schema::validate_template(&name, &api, &params_schema)?;
    Ok(ProviderPreset {
        id: id.to_string(),
        name,
        api,
        params_schema,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::{ImageEncoding, ImageFieldStyle};

    #[test]
    fn 内置预置_火山方舟图片生成api() {
        let presets = list();
        let preset = presets
            .iter()
            .find(|p| p.id == "volcano-ark-image-generation")
            .expect("内置预置应存在");

        assert_eq!(preset.name, "火山方舟图片生成API");
        assert_eq!(
            preset.api,
            "https://ark.cn-beijing.volces.com/api/plan/v3/images/generations"
        );
        schema::validate_params_schema(&preset.params_schema).expect("params_schema 应合法");

        // 传输形态：JSON + Base64（data URL），与文档要求一致
        assert_eq!(
            schema::image_style(&preset.params_schema),
            ImageFieldStyle::Base64String
        );
        assert_eq!(
            schema::image_encoding(&preset.params_schema),
            ImageEncoding::DataUrl
        );

        // 文档必选参数 model 必须带默认 Model ID，否则请求必败
        let model = schema::get_key(&preset.params_schema, "model")
            .and_then(|m| m.as_mapping())
            .and_then(|m| get_key(m, "default"))
            .and_then(Value::as_str)
            .expect("model 应带默认 Model ID");
        assert_eq!(model, "doubao-seedream-5-5-261028");

        // 图层拆分开关与配置（点号嵌套键，dev-design §3.2/§4.7）
        for key in [
            "layer_decomposition",
            "layer_decomposition_options.max_images",
            "layer_decomposition_options.text_recognition",
        ] {
            assert!(
                schema::get_key(&preset.params_schema, key).is_some(),
                "预置应声明图层拆分参数 {key}"
            );
        }
        assert_eq!(
            schema::get_key(&preset.params_schema, "layer_decomposition")
                .and_then(|m| m.as_mapping())
                .and_then(|m| get_key(m, "default")),
            Some(&Value::Bool(false)),
            "layer_decomposition 默认关闭"
        );

        // options 选项与描述：声明后前端以 select 展示（dev-design §3.2）
        let background = schema::get_key(&preset.params_schema, "background")
            .and_then(|m| m.as_mapping())
            .expect("background 应存在");
        let options = get_key(background, "options")
            .and_then(Value::as_sequence)
            .expect("background 应声明 options");
        assert_eq!(
            options.len(),
            3,
            "background 有 auto/transparent/opaque 三个选项"
        );
        for item in options {
            assert!(
                get_key(item.as_mapping().unwrap(), "description").is_some(),
                "每个选项应带描述"
            );
        }
    }

    #[test]
    fn 预置_拒绝未知顶层字段() {
        let err = parse("t", "name: n\napi: https://api.example.com/x\napi_key: k").unwrap_err();
        assert!(err.contains("未知顶层字段"));
    }

    #[test]
    fn 预置_拒绝缺字段与非法schema() {
        assert!(parse("t", "api: https://api.example.com/x").is_err());
        assert!(parse("t", "name: n\napi: not a url\nparams_schema: {}").is_err());
        assert!(parse(
            "t",
            "name: n\napi: https://api.example.com/x\nparams_schema: {bad: {type: nope}}"
        )
        .is_err());
        assert!(parse(
            "t",
            "name: n\napi: https://api.example.com/x\nparams_schema: 1"
        )
        .is_err());
    }
}

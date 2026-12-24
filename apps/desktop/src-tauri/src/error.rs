use serde::Serializer;

/// 统一错误类型（dev-design §9）。`Display` 文案即前端提示语，必须是可读中文。
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("未配置当前提供商，请先在设置页配置")]
    NoProvider,
    #[error("配置无效：{0}")]
    ConfigInvalid(String),
    #[error("配置名已存在：{name}（见 {existing_file}）")]
    NameConflict { name: String, existing_file: String },
    #[error("图片超过 8MB，请降低分辨率或换图")]
    ImageTooLarge,
    #[error("图片处理失败：{0}")]
    Image(String),
    #[error("API 调用失败（HTTP {status}）：{summary}")]
    Api { status: u16, summary: String },
    #[error("接口返回格式无法解析：{0}")]
    ApiUnexpectedResponse(String),
    #[error("存储失败：{0}")]
    Storage(String),
    #[error("{0}")]
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

// Tauri IPC 错误 payload 序列化为纯文案（不含任何结构化敏感字段）
impl serde::Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// 脱敏（AGENT.md §3.2 硬约束）：把已知密钥值与 `sk-` 形态 token 替换为 `***`。
/// 所有对外错误文案、日志在输出前必须经过本函数。
pub fn redact(input: &str, secrets: &[&str]) -> String {
    let mut out = input.to_string();
    for secret in secrets {
        if !secret.is_empty() {
            out = out.replace(secret, "***");
        }
    }

    // 兜底：扫描 sk- 前缀 token（避免依赖 regex 以控制体积）
    let mut result = String::with_capacity(out.len());
    let bytes = out.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if out[i..].starts_with("sk-") {
            result.push_str("***");
            i += 3;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
            {
                i += 1;
            }
        } else {
            let ch = out[i..].chars().next().expect("合法 UTF-8 边界");
            result.push(ch);
            i += ch.len_utf8();
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-secret-123456";

    #[test]
    fn redact_移除已知密钥值() {
        let out = redact("请求失败，使用的 key 是 sk-secret-123456", &[KEY]);
        assert!(!out.contains(KEY));
        assert!(out.contains("***"));
    }

    #[test]
    fn redact_兜底移除sk形态token() {
        let out = redact("token=sk-other_key-99 失败", &[]);
        assert!(!out.contains("sk-other_key-99"));
    }

    #[test]
    fn redact_保持普通文本不变() {
        assert_eq!(redact("图片超过 8MB", &[]), "图片超过 8MB");
    }

    #[test]
    fn redact_中文与utf8边界安全() {
        let out = redact("图片处理失败：sk-abc测试", &[]);
        assert!(out.starts_with("图片处理失败："));
        assert!(!out.contains("sk-abc"));
    }
}

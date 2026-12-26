//! 对话存储（dev-design §8）：tauri-plugin-store 承载 messages 数组。
//! 持久化契约见 `store::MessageStore`。

pub mod store;
pub mod trim;

use serde::{Deserialize, Serialize};

/// tauri-plugin-store 文件名与键（dev-design §3.3）
pub const CONVERSATION_STORE: &str = "conversations.json";
pub const MESSAGES_KEY: &str = "messages";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Done,
    Failed,
}

/// 消息模型（dev-design §3.2.2）；`ref_cleared` 为清理标记的前向兼容附加字段（§12 Q3）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub text: String,
    #[serde(default)]
    pub image_ref: Option<String>,
    /// 用户上传的全部图片（多图场景，dev-design §7.1）；旧数据为空时前端回退 image_ref
    #[serde(default)]
    pub image_refs: Vec<String>,
    #[serde(default)]
    pub result_ref: Option<String>,
    /// 全部生成结果（图层拆分/组图多图，dev-design §7.2）；旧数据为空时前端回退 result_ref
    #[serde(default)]
    pub result_refs: Vec<String>,
    #[serde(default)]
    pub provider_name: Option<String>,
    #[serde(default)]
    pub provider_file: Option<String>,
    #[serde(default)]
    pub params: Option<serde_json::Value>,
    pub created_at: i64,
    pub status: Status,
    #[serde(default)]
    pub ref_cleared: bool,
}

/// 当前时间（Unix 秒）
pub fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 清理图片缓存后，将指向本地缓存文件的引用置空并标记 `ref_cleared`（dev-design §8.3）。
/// 远程 URL 引用（result_ref/result_refs 为 http(s) URL）不受影响。返回被改动的消息数。
pub fn mark_refs_cleared(messages: &mut [Message]) -> u64 {
    let mut changed = 0u64;
    for message in messages {
        let mut touched = false;
        if message.image_ref.as_deref().is_some_and(is_cache_ref) {
            message.image_ref = None;
            touched = true;
        }
        let kept_images = message
            .image_refs
            .iter()
            .filter(|reference| !is_cache_ref(reference))
            .cloned()
            .collect::<Vec<_>>();
        if kept_images.len() != message.image_refs.len() {
            message.image_refs = kept_images;
            touched = true;
        }
        if message.result_ref.as_deref().is_some_and(is_cache_ref) {
            message.result_ref = None;
            touched = true;
        }
        let kept = message
            .result_refs
            .iter()
            .filter(|reference| !is_cache_ref(reference))
            .cloned()
            .collect::<Vec<_>>();
        if kept.len() != message.result_refs.len() {
            message.result_refs = kept;
            touched = true;
        }
        if touched {
            message.ref_cleared = true;
            changed += 1;
        }
    }
    changed
}

/// 引用是否指向本地缓存（相对缓存根的路径，dev-design D5）
pub fn is_cache_ref(reference: &str) -> bool {
    reference.starts_with("images/") || reference.starts_with("results/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(image_ref: Option<&str>, result_ref: Option<&str>) -> Message {
        Message {
            id: "m".to_string(),
            role: Role::User,
            text: "t".to_string(),
            image_ref: image_ref.map(str::to_string),
            image_refs: image_ref.iter().map(|r| r.to_string()).collect(),
            result_ref: result_ref.map(str::to_string),
            result_refs: Vec::new(),
            provider_name: None,
            provider_file: None,
            params: None,
            created_at: 0,
            status: Status::Done,
            ref_cleared: false,
        }
    }

    #[test]
    fn mark_本地引用置空并标记() {
        let mut messages = vec![
            message(Some("images/a.png"), Some("results/b.png")),
            message(None, Some("https://cdn.example.com/x.png")),
        ];
        let changed = mark_refs_cleared(&mut messages);

        assert_eq!(changed, 1);
        assert!(messages[0].ref_cleared);
        assert!(messages[0].image_ref.is_none());
        assert!(messages[0].image_refs.is_empty());
        assert!(messages[0].result_ref.is_none());
        // 远程 URL 不受影响，不标记
        assert!(!messages[1].ref_cleared);
        assert_eq!(
            messages[1].result_ref.as_deref(),
            Some("https://cdn.example.com/x.png")
        );
    }

    #[test]
    fn mark_多图引用逐条清理() {
        let mut message = message(None, Some("results/a-1.png"));
        message.image_refs = vec![
            "images/a.png".to_string(),
            "https://cdn.example.com/keep-input.png".to_string(),
        ];
        message.result_refs = vec![
            "results/a-1.png".to_string(),
            "results/a-2.png".to_string(),
            "https://cdn.example.com/keep.png".to_string(),
        ];
        let changed = mark_refs_cleared(std::slice::from_mut(&mut message));

        assert_eq!(changed, 1);
        assert!(message.ref_cleared);
        assert!(message.result_ref.is_none());
        assert_eq!(
            message.result_refs,
            vec!["https://cdn.example.com/keep.png".to_string()],
            "本地缓存引用逐条移除，远程 URL 保留"
        );
        assert_eq!(
            message.image_refs,
            vec!["https://cdn.example.com/keep-input.png".to_string()],
            "输入图的本地缓存引用同样逐条清理"
        );
    }

    #[test]
    fn is_cache_ref_只认本地缓存前缀() {
        assert!(is_cache_ref("images/a.png"));
        assert!(is_cache_ref("results/b.png"));
        assert!(!is_cache_ref("https://cdn.example.com/x.png"));
        assert!(!is_cache_ref("/abs/path.png"));
    }
}

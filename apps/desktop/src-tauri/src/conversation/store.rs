//! 对话持久化契约（dev-design §8.1）。
//!
//! `MessageStore` 抽象消息数组的读写：
//! - 运行时实现 `PluginStore`：tauri-plugin-store（`conversations.json` 的 `messages` 键）
//! - 测试/非 tauri 环境实现 `JsonFileStore`：同格式 JSON 文件（`{"messages":[...]}`），原子写
//!
//! 两个实现共享同一文件格式，迁移/调试可互换读取。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use tauri::Runtime;

use super::{Message, CONVERSATION_STORE, MESSAGES_KEY};
use crate::config::write_atomic;
use crate::error::{AppError, AppResult};

/// 消息持久化契约
pub trait MessageStore {
    fn load(&self) -> AppResult<Vec<Message>>;
    fn save(&self, messages: &[Message]) -> AppResult<()>;
}

/// tauri-plugin-store 实现（对话 JSON 的正式存储，dev-design §8.1）
pub struct PluginStore<R: Runtime>(Arc<tauri_plugin_store::Store<R>>);

impl<R: Runtime> PluginStore<R> {
    pub fn new(app: &tauri::AppHandle<R>) -> AppResult<Self> {
        use tauri_plugin_store::StoreExt;
        let store = app
            .store(CONVERSATION_STORE)
            .map_err(|e| AppError::Storage(format!("打开对话存储失败：{e}")))?;
        Ok(Self(store))
    }
}

impl<R: Runtime> MessageStore for PluginStore<R> {
    fn load(&self) -> AppResult<Vec<Message>> {
        match self.0.get(MESSAGES_KEY) {
            Some(value) => serde_json::from_value(value)
                .map_err(|e| AppError::Storage(format!("对话数据解析失败：{e}"))),
            None => Ok(Vec::new()),
        }
    }

    fn save(&self, messages: &[Message]) -> AppResult<()> {
        let value = serde_json::to_value(messages)
            .map_err(|e| AppError::Storage(format!("对话序列化失败：{e}")))?;
        self.0.set(MESSAGES_KEY, value);
        self.0
            .save()
            .map_err(|e| AppError::Storage(format!("写入对话失败：{e}")))
    }
}

/// JSON 文件实现（与 plugin store 文件格式一致）。
/// 契约测试与工具脚本使用；生产链路由 `PluginStore` 承担（dev-design §8.1）。
#[allow(dead_code)]
pub struct JsonFileStore {
    path: PathBuf,
}

#[allow(dead_code)]
impl JsonFileStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl MessageStore for JsonFileStore {
    fn load(&self) -> AppResult<Vec<Message>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|e| AppError::Storage(format!("读取对话失败：{e}")))?;
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        let value: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| AppError::Storage(format!("对话文件解析失败：{e}")))?;
        match value.get(MESSAGES_KEY) {
            Some(messages) => serde_json::from_value(messages.clone())
                .map_err(|e| AppError::Storage(format!("对话数据解析失败：{e}"))),
            None => Ok(Vec::new()),
        }
    }

    fn save(&self, messages: &[Message]) -> AppResult<()> {
        let mut object = serde_json::Map::new();
        object.insert(
            MESSAGES_KEY.to_string(),
            serde_json::to_value(messages)
                .map_err(|e| AppError::Storage(format!("对话序列化失败：{e}")))?,
        );
        let content = serde_json::to_string_pretty(&serde_json::Value::Object(object))
            .map_err(|e| AppError::Storage(format!("对话序列化失败：{e}")))?;
        let dir = self
            .path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."));
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::Storage("对话文件名非法".to_string()))?;
        write_atomic(dir, file_name, &content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::{Role, Status};
    use tempfile::tempdir;

    fn sample(id: &str) -> Message {
        Message {
            id: id.to_string(),
            role: Role::User,
            text: "t".to_string(),
            image_ref: Some("images/a.png".to_string()),
            image_refs: Vec::new(),
            result_ref: None,
            result_refs: Vec::new(),
            provider_name: Some("P".to_string()),
            provider_file: Some("p.yaml".to_string()),
            params: Some(serde_json::json!({"model": "m"})),
            created_at: 1_000,
            status: Status::Done,
            ref_cleared: false,
        }
    }

    #[test]
    fn json_store_往返与格式契约() {
        let dir = tempdir().unwrap();
        let store = JsonFileStore::new(dir.path().join("conversations.json"));

        assert!(store.load().unwrap().is_empty());

        let messages = vec![sample("a"), sample("b")];
        store.save(&messages).unwrap();
        assert_eq!(store.load().unwrap(), messages);

        // 文件格式契约：{"messages":[...]}（与 tauri-plugin-store 一致）
        let raw = fs::read_to_string(dir.path().join("conversations.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["messages"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn json_store_缺文件与空内容安全() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("conversations.json");
        fs::write(&path, "").unwrap();
        assert!(JsonFileStore::new(&path).load().unwrap().is_empty());
        assert!(JsonFileStore::new(dir.path().join("missing.json"))
            .load()
            .unwrap()
            .is_empty());
    }
}

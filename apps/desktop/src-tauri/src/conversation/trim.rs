//! 消息裁剪（dev-design §8.2，已评审确认）：保留「最新 100 条 且 30 天内」取交集。
//! messages 按写入顺序（created_at 升序）存储。

use super::Message;

pub const MAX_MESSAGES: usize = 100;
pub const MAX_AGE_SECS: i64 = 30 * 24 * 60 * 60;

/// 先按时间过滤（30 天），再截取最新 100 条；保持原有顺序
pub fn trim(messages: &mut Vec<Message>, now: i64) {
    messages.retain(|m| m.created_at >= now - MAX_AGE_SECS);
    let len = messages.len();
    if len > MAX_MESSAGES {
        messages.drain(..len - MAX_MESSAGES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::{Role, Status};

    fn msg(created_at: i64) -> Message {
        Message {
            id: format!("m-{created_at}"),
            role: Role::User,
            text: "t".to_string(),
            image_ref: None,
            image_refs: Vec::new(),
            result_ref: None,
            result_refs: Vec::new(),
            provider_name: None,
            provider_file: None,
            params: None,
            created_at,
            status: Status::Done,
            ref_cleared: false,
        }
    }

    #[test]
    fn 超过100条只保留最新100条() {
        let now = 1_000_000_i64;
        let mut messages: Vec<Message> = (0..150).map(|i| msg(now - 150 + i)).collect();
        trim(&mut messages, now);
        assert_eq!(messages.len(), MAX_MESSAGES);
        // 保留的是最新的那批（尾部）
        assert_eq!(messages.last().unwrap().created_at, now - 1);
        assert_eq!(messages.first().unwrap().created_at, now - 100);
    }

    #[test]
    fn 超过30天被移除() {
        let now = 1_000_000_i64;
        let old = now - MAX_AGE_SECS - 1;
        let boundary = now - MAX_AGE_SECS;
        let mut messages = vec![msg(old), msg(boundary), msg(now)];
        trim(&mut messages, now);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].created_at, boundary);
    }

    #[test]
    fn 交集语义_旧消息不占100条名额() {
        let now = 1_000_000_i64;
        let mut messages: Vec<Message> =
            (0..105).map(|i| msg(now - MAX_AGE_SECS - 10 + i)).collect();
        // 前 10 条超期；剩余 95 条在期内且不足 100
        trim(&mut messages, now);
        assert_eq!(messages.len(), 95);
    }
}

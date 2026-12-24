//! 图片缓存去重（dev-design §5.2）：以内容哈希为文件名。

use sha2::{Digest, Sha256};

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex_稳定且正确长度() {
        let hash = sha256_hex(b"image-harness-lite");
        assert_eq!(hash.len(), 64);
        assert_eq!(hash, sha256_hex(b"image-harness-lite"));
        assert_ne!(hash, sha256_hex(b"other"));
    }
}

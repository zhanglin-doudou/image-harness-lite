//! 缓存统计与清理（dev-design §8.3）。
//! 只操作 cache/images 与 cache/results；绝不触碰 providers/*.yaml 与 settings.yaml。

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::error::{AppError, AppResult};

pub const IMAGES_DIR: &str = "images";
pub const RESULTS_DIR: &str = "results";

#[derive(Debug, Clone, Default, Serialize)]
pub struct CacheStats {
    pub images_count: u64,
    pub images_bytes: u64,
    pub results_count: u64,
    pub results_bytes: u64,
}

/// 统计缓存条数与字节数（设置页展示）
pub fn stats(cache_root: &Path) -> AppResult<CacheStats> {
    let (images_count, images_bytes) = dir_stats(&cache_root.join(IMAGES_DIR))?;
    let (results_count, results_bytes) = dir_stats(&cache_root.join(RESULTS_DIR))?;
    Ok(CacheStats {
        images_count,
        images_bytes,
        results_count,
        results_bytes,
    })
}

/// 清理图片缓存：删除 cache/images 与 cache/results 下的文件，返回删除数量。
/// 消息引用置换（ref_cleared）由 conversation 层在清理后处理（M5）。
pub fn clear_images(cache_root: &Path) -> AppResult<u64> {
    let mut removed = 0u64;
    for dir_name in [IMAGES_DIR, RESULTS_DIR] {
        let dir = cache_root.join(dir_name);
        if !dir.exists() {
            continue;
        }
        let entries =
            fs::read_dir(&dir).map_err(|e| AppError::Storage(format!("读取缓存目录失败：{e}")))?;
        for entry in entries {
            let entry = entry.map_err(|e| AppError::Storage(format!("读取缓存目录失败：{e}")))?;
            if entry.path().is_file() {
                fs::remove_file(entry.path())
                    .map_err(|e| AppError::Storage(format!("删除缓存文件失败：{e}")))?;
                removed += 1;
            }
        }
    }
    Ok(removed)
}

fn dir_stats(dir: &Path) -> AppResult<(u64, u64)> {
    if !dir.exists() {
        return Ok((0, 0));
    }
    let mut count = 0u64;
    let mut bytes = 0u64;
    let entries =
        fs::read_dir(dir).map_err(|e| AppError::Storage(format!("读取缓存目录失败：{e}")))?;
    for entry in entries {
        let entry = entry.map_err(|e| AppError::Storage(format!("读取缓存目录失败：{e}")))?;
        let path = entry.path();
        if path.is_dir() {
            let (c, b) = dir_stats(&path)?;
            count += c;
            bytes += b;
        } else if let Ok(meta) = entry.metadata() {
            count += 1;
            bytes += meta.len();
        }
    }
    Ok((count, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn stats_统计条数与字节() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join(IMAGES_DIR)).unwrap();
        fs::create_dir_all(root.path().join(RESULTS_DIR)).unwrap();
        fs::write(root.path().join(IMAGES_DIR).join("a.png"), vec![0u8; 10]).unwrap();
        fs::write(root.path().join(RESULTS_DIR).join("b.png"), vec![0u8; 5]).unwrap();

        let s = stats(root.path()).unwrap();
        assert_eq!(s.images_count, 1);
        assert_eq!(s.images_bytes, 10);
        assert_eq!(s.results_count, 1);
        assert_eq!(s.results_bytes, 5);
    }

    #[test]
    fn clear_只删缓存目录内的文件() {
        let root = tempdir().unwrap();
        let images = root.path().join(IMAGES_DIR);
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("a.png"), b"x").unwrap();
        // 缓存目录之外的文件（模拟 providers/settings）必须保留
        let keep = root.path().join("settings.yaml");
        fs::write(&keep, b"keep").unwrap();

        let removed = clear_images(root.path()).unwrap();
        assert_eq!(removed, 1);
        assert!(keep.exists());
        assert_eq!(stats(root.path()).unwrap().images_count, 0);
    }
}

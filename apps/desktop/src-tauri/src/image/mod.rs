//! 图片预处理（dev-design §5）：压缩 → 内容哈希缓存去重 → Base64。
//! 全部在 Rust 侧执行（AGENT.md §3.3 硬约束）。

pub mod base64;
pub mod cache;
pub mod compress;

use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

/// 发送前体积上限：压缩结果 > 8MB 拒绝（dev-design §5.2）
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Compressed {
    pub path: PathBuf,
    pub sha256: String,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub from_cache: bool,
}

/// 读取图片 → 计算哈希 → 命中缓存则直接返回 → 否则压缩并写入 cache/images/
pub fn prepare(input: &Path, images_dir: &Path) -> AppResult<Compressed> {
    let data = std::fs::read(input).map_err(|e| AppError::Image(format!("读取图片失败：{e}")))?;
    let bytes_before = data.len() as u64;
    let hash = cache::sha256_hex(&data);
    let ext = compress::ext_for(&data);
    let cache_path = images_dir.join(format!("{hash}.{ext}"));

    if cache_path.exists() {
        return Ok(Compressed {
            path: cache_path,
            sha256: hash,
            bytes_before,
            bytes_after: bytes_before,
            from_cache: true,
        });
    }

    let optimized = compress::optimize(&data)?;
    ensure_within_limit(optimized.len() as u64)?;

    std::fs::create_dir_all(images_dir)
        .map_err(|e| AppError::Image(format!("创建缓存目录失败：{e}")))?;
    std::fs::write(&cache_path, &optimized)
        .map_err(|e| AppError::Image(format!("写入缓存失败：{e}")))?;

    Ok(Compressed {
        bytes_after: optimized.len() as u64,
        path: cache_path,
        sha256: hash,
        bytes_before,
        from_cache: false,
    })
}

/// 发送前体积上限检查（dev-design §5.2）
pub fn ensure_within_limit(bytes: u64) -> AppResult<()> {
    if bytes > MAX_IMAGE_BYTES {
        return Err(AppError::ImageTooLarge);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use tempfile::tempdir;

    fn sample_png_bytes() -> Vec<u8> {
        use image::ImageEncoder;
        let img = RgbImage::from_fn(32, 32, |x, y| Rgb([x as u8, y as u8, 128]));
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(img.as_raw(), 32, 32, image::ExtendedColorType::Rgb8)
            .unwrap();
        buf
    }

    #[test]
    fn prepare_缓存去重命中同一路径() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("in.png");
        std::fs::write(&src, sample_png_bytes()).unwrap();
        let images = dir.path().join("images");

        let first = prepare(&src, &images).unwrap();
        assert!(!first.from_cache);
        let second = prepare(&src, &images).unwrap();
        assert!(second.from_cache);
        assert_eq!(first.path, second.path);
        assert_eq!(first.sha256, second.sha256);
    }

    #[test]
    fn base64_roundtrip_与原字节一致() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("in.png");
        let bytes = sample_png_bytes();
        std::fs::write(&src, &bytes).unwrap();

        let encoded = base64::encode_file(&src).unwrap();
        // 注意：::base64 指向外部 crate，区别于本地 image::base64 模块
        use ::base64::{engine::general_purpose::STANDARD, Engine};
        assert_eq!(STANDARD.decode(encoded).unwrap(), bytes);
    }

    #[test]
    fn 超过8mb上限被拒绝() {
        assert!(matches!(
            ensure_within_limit(MAX_IMAGE_BYTES + 1),
            Err(AppError::ImageTooLarge)
        ));
        assert!(ensure_within_limit(MAX_IMAGE_BYTES).is_ok());

        let dir = tempdir().unwrap();
        let big = dir.path().join("big.png");
        std::fs::write(&big, vec![0u8; (MAX_IMAGE_BYTES + 1) as usize]).unwrap();
        // 0 字节填充无法被识别为合法图片，先断言错误类型是 Image 系
        let err = prepare(&big, &dir.path().join("images")).unwrap_err();
        assert!(matches!(err, AppError::Image(_)));
    }
}

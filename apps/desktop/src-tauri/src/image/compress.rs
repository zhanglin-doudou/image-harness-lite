//! 图片压缩（dev-design §5.1）：无收益时保留原文件（D6）。

use image::ImageFormat;

use crate::error::{AppError, AppResult};

/// JPEG 重编码质量（smallpeg 不可得时的 mozjpeg 降级路线，dev-design §5.1/Q1）
const JPEG_QUALITY: f32 = 85.0;

/// 依据图片字节猜出缓存文件扩展名
pub fn ext_for(data: &[u8]) -> &'static str {
    match image::guess_format(data) {
        Ok(ImageFormat::Png) => "png",
        Ok(ImageFormat::Jpeg) => "jpg",
        Ok(ImageFormat::WebP) => "webp",
        _ => "bin",
    }
}

/// 按格式分派压缩；压缩产物不小于原文件时返回原字节
pub fn optimize(data: &[u8]) -> AppResult<Vec<u8>> {
    let format =
        image::guess_format(data).map_err(|e| AppError::Image(format!("无法识别图片格式：{e}")))?;

    let optimized = match format {
        ImageFormat::Png => oxipng::optimize_from_memory(data, &oxipng::Options::from_preset(2))
            .map_err(|e| AppError::Image(format!("PNG 压缩失败：{e}")))?,
        ImageFormat::WebP => webp_lossless(data)?,
        ImageFormat::Jpeg => jpeg_reencode(data)?,
        _ => data.to_vec(),
    };

    Ok(if optimized.len() < data.len() {
        optimized
    } else {
        data.to_vec()
    })
}

fn webp_lossless(data: &[u8]) -> AppResult<Vec<u8>> {
    use image::{codecs::webp::WebPEncoder, ImageEncoder};

    let img = image::load_from_memory(data)
        .map_err(|e| AppError::Image(format!("WebP 解码失败：{e}")))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();

    let mut buf = Vec::new();
    WebPEncoder::new_lossless(&mut buf)
        .write_image(
            rgba.as_raw(),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| AppError::Image(format!("WebP 无损编码失败：{e}")))?;
    Ok(buf)
}

/// JPEG：mozjpeg 重编码（质量 85）；由 optimize 比较体积，无收益保留原文件
fn jpeg_reencode(data: &[u8]) -> AppResult<Vec<u8>> {
    let img = image::load_from_memory(data)
        .map_err(|e| AppError::Image(format!("JPEG 解码失败：{e}")))?;
    let rgb = img.to_rgb8();
    let (width, height) = rgb.dimensions();

    let mut compress = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    compress.set_quality(JPEG_QUALITY);
    compress.set_size(width as usize, height as usize);
    let mut started = compress
        .start_compress(Vec::new())
        .map_err(|e| AppError::Image(format!("JPEG 编码失败：{e}")))?;
    started
        .write_scanlines(rgb.as_raw())
        .map_err(|e| AppError::Image(format!("JPEG 编码失败：{e}")))?;
    started
        .finish()
        .map_err(|e| AppError::Image(format!("JPEG 编码失败：{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn png_bytes() -> Vec<u8> {
        use image::ImageEncoder;
        let img = RgbImage::from_fn(16, 16, |x, y| Rgb([x as u8, y as u8, 200]));
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(img.as_raw(), 16, 16, image::ExtendedColorType::Rgb8)
            .unwrap();
        buf
    }

    #[test]
    fn ext_for_识别格式() {
        assert_eq!(ext_for(&png_bytes()), "png");
    }

    #[test]
    fn optimize_无收益时保留原文件() {
        let bytes = png_bytes();
        let out = optimize(&bytes).unwrap();
        // 两种结果都可接受：体积变小，或保持原字节
        assert!(out.len() <= bytes.len());
        if out.len() == bytes.len() {
            assert_eq!(out, bytes);
        }
    }

    #[test]
    fn optimize_jpeg_重编码仍为合法jpeg() {
        use image::{codecs::jpeg::JpegEncoder, ImageEncoder};
        let img = RgbImage::from_fn(64, 64, |x, y| Rgb([x as u8 * 4, y as u8 * 4, 100]));
        let mut buf = Vec::new();
        JpegEncoder::new(&mut buf)
            .write_image(img.as_raw(), 64, 64, image::ExtendedColorType::Rgb8)
            .unwrap();

        let out = optimize(&buf).unwrap();
        assert!(out.len() <= buf.len());
        assert_eq!(ext_for(&out), "jpg");
    }
}

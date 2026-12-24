//! Base64 编码（dev-design §5.3）：仅对压缩后文件即时编码，产物不落盘。
//! 触发条件：仅当 params_schema.image.type 为 string/string[] 时使用；
//! 编码形态由 params_schema.image.encoding 决定（raw 默认 / data-url）。

use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine};

use crate::error::{AppError, AppResult};

/// 纯 Base64 字符串（`encoding: raw`）
pub fn encode_file(path: &Path) -> AppResult<String> {
    Ok(STANDARD.encode(read(path)?))
}

/// data URL 形态（`encoding: data-url`）：`data:image/<格式>;base64,<数据>`
pub fn encode_data_url(path: &Path) -> AppResult<String> {
    Ok(format!(
        "data:image/{};base64,{}",
        data_url_format(path),
        STANDARD.encode(read(path)?)
    ))
}

fn read(path: &Path) -> AppResult<Vec<u8>> {
    std::fs::read(path).map_err(|e| AppError::Image(format!("读取图片失败：{e}")))
}

/// 扩展名 → 小写图片格式（jpg→jpeg、tif→tiff）；未知扩展名原样小写，无扩展名按 png
fn data_url_format(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "" | "png" => "png".to_string(),
        "jpg" | "jpeg" | "jpe" => "jpeg".to_string(),
        "tif" | "tiff" => "tiff".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_url_格式映射() {
        assert_eq!(data_url_format(Path::new("a/b.PNG")), "png");
        assert_eq!(data_url_format(Path::new("a/b.jpg")), "jpeg");
        assert_eq!(data_url_format(Path::new("b.tiff")), "tiff");
        assert_eq!(data_url_format(Path::new("b.webp")), "webp");
        assert_eq!(data_url_format(Path::new("noext")), "png");
    }

    #[test]
    fn 编码形态_原始与data_url() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.png");
        std::fs::write(&path, b"\x89PNG").unwrap();

        assert_eq!(encode_file(&path).unwrap(), STANDARD.encode(b"\x89PNG"));

        let data_url = encode_data_url(&path).unwrap();
        assert_eq!(
            data_url,
            format!("data:image/png;base64,{}", STANDARD.encode(b"\x89PNG"))
        );
    }
}

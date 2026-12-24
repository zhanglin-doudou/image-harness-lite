//! 提供商配置与应用设置的文件管理（dev-design §4）：
//! 扫描/读取/原子写/删除；逻辑函数只依赖 `&Path`，不依赖 tauri，便于单测。

pub mod presets;
pub mod schema;
pub mod slug;

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Serialize;

use crate::error::{AppError, AppResult};
use schema::{AppSettings, ProviderConfig};

pub const PROVIDERS_DIR: &str = "providers";
pub const SETTINGS_FILE: &str = "settings.yaml";

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum ProviderEntry {
    Valid {
        file: String,
        config: ProviderConfig,
    },
    Invalid {
        file: String,
        error: String,
    },
}

impl ProviderEntry {
    pub fn file(&self) -> &str {
        match self {
            ProviderEntry::Valid { file, .. } | ProviderEntry::Invalid { file, .. } => file,
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            ProviderEntry::Valid { config, .. } => Some(&config.name),
            ProviderEntry::Invalid { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderInfo {
    pub file: String,
    pub config: ProviderConfig,
}

/// 扫描 providers 目录；解析失败的文件以 Invalid 条目隔离展示，不阻塞其他配置
pub fn scan(providers_dir: &Path) -> Vec<ProviderEntry> {
    let mut entries = Vec::new();
    let Ok(read_dir) = fs::read_dir(providers_dir) else {
        return entries;
    };

    let mut files: Vec<String> = read_dir
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|f| f.ends_with(".yaml") || f.ends_with(".yml"))
        .collect();
    files.sort();

    for file in files {
        let path = providers_dir.join(&file);
        let entry = match fs::read_to_string(&path) {
            Ok(raw) => match schema::parse_provider(&raw) {
                Ok(config) => ProviderEntry::Valid { file, config },
                Err(error) => ProviderEntry::Invalid { file, error },
            },
            Err(e) => ProviderEntry::Invalid {
                file,
                error: format!("读取失败：{e}"),
            },
        };
        entries.push(entry);
    }
    entries
}

pub fn load(providers_dir: &Path, file: &str) -> AppResult<ProviderConfig> {
    let path = providers_dir.join(file);
    let raw = fs::read_to_string(&path)
        .map_err(|e| AppError::Storage(format!("读取 {file} 失败：{e}")))?;
    schema::parse_provider(&raw).map_err(AppError::ConfigInvalid)
}

/// 新增（file 为 None）或编辑（file 为 Some）配置。
/// 校验 → name 唯一性（排除自身）→ tempfile + rename 原子写 → 0600。
pub fn save(
    providers_dir: &Path,
    file: Option<&str>,
    config: &ProviderConfig,
) -> AppResult<ProviderInfo> {
    fs::create_dir_all(providers_dir)
        .map_err(|e| AppError::Storage(format!("创建配置目录失败：{e}")))?;
    schema::validate_fields(config).map_err(AppError::ConfigInvalid)?;

    let target_file = match file {
        Some(f) => f.to_string(),
        None => {
            // slug 首次生成后冻结；仅新建时生成（dev-design §4.2）
            let stem = slug::unique_slug(&config.name, &|s| {
                providers_dir.join(format!("{s}.yaml")).exists()
            });
            format!("{stem}.yaml")
        }
    };

    for entry in scan(providers_dir) {
        if entry.file() != target_file && entry.name() == Some(config.name.as_str()) {
            return Err(AppError::NameConflict {
                name: config.name.clone(),
                existing_file: entry.file().to_string(),
            });
        }
    }

    let yaml = serde_yaml::to_string(config)
        .map_err(|e| AppError::Storage(format!("序列化配置失败：{e}")))?;
    write_atomic(providers_dir, &target_file, &yaml)?;

    Ok(ProviderInfo {
        file: target_file,
        config: config.clone(),
    })
}

pub fn delete(providers_dir: &Path, file: &str) -> AppResult<()> {
    let path = providers_dir.join(file);
    fs::remove_file(&path).map_err(|e| AppError::Storage(format!("删除 {file} 失败：{e}")))
}

pub fn load_settings(config_dir: &Path) -> AppResult<AppSettings> {
    let path = config_dir.join(SETTINGS_FILE);
    if !path.exists() {
        return Ok(AppSettings::default());
    }
    let raw =
        fs::read_to_string(&path).map_err(|e| AppError::Storage(format!("读取设置失败：{e}")))?;
    serde_yaml::from_str(&raw).map_err(|e| AppError::Storage(format!("设置解析失败：{e}")))
}

pub fn save_settings(config_dir: &Path, settings: &AppSettings) -> AppResult<()> {
    fs::create_dir_all(config_dir)
        .map_err(|e| AppError::Storage(format!("创建配置目录失败：{e}")))?;
    let yaml = serde_yaml::to_string(settings)
        .map_err(|e| AppError::Storage(format!("序列化设置失败：{e}")))?;
    write_atomic(config_dir, SETTINGS_FILE, &yaml)
}

/// 原子写（dev-design D3）：写临时文件 → fsync → rename 覆盖；权限 0600
pub(crate) fn write_atomic(dir: &Path, file_name: &str, content: &str) -> AppResult<()> {
    let tmp_path = dir.join(format!(".{file_name}.tmp"));
    let target_path = dir.join(file_name);

    let result = (|| -> std::io::Result<()> {
        let mut tmp = fs::File::create(&tmp_path)?;
        tmp.write_all(content.as_bytes())?;
        tmp.sync_all()?;
        set_private(&tmp)?;
        drop(tmp);
        fs::rename(&tmp_path, &target_path)
    })();

    if let Err(e) = result {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::Storage(format!("写入 {file_name} 失败：{e}")));
    }
    set_private_path(&target_path);
    Ok(())
}

#[cfg(unix)]
fn set_private(file: &fs::File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn set_private(_file: &fs::File) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_private_path(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_private_path(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_config(name: &str) -> ProviderConfig {
        ProviderConfig {
            name: name.to_string(),
            api: "https://api.example.com/v1/images/edits".to_string(),
            params_schema: serde_yaml::Mapping::new(),
            api_key: "sk-test".to_string(),
        }
    }

    #[test]
    fn save_新建时生成slug且可扫描() {
        let dir = tempdir().unwrap();
        let info = save(dir.path(), None, &sample_config("OpenAI Images")).unwrap();
        assert_eq!(info.file, "openai-images.yaml");

        let entries = scan(dir.path());
        assert_eq!(entries.len(), 1);
        assert!(matches!(entries[0], ProviderEntry::Valid { .. }));
    }

    #[test]
    fn save_name冲突被拒绝() {
        let dir = tempdir().unwrap();
        save(dir.path(), None, &sample_config("OpenAI Images")).unwrap();
        let err = save(dir.path(), None, &sample_config("OpenAI Images")).unwrap_err();
        assert!(matches!(err, AppError::NameConflict { .. }));
    }

    #[test]
    fn 编辑name不重命名文件() {
        let dir = tempdir().unwrap();
        let info = save(dir.path(), None, &sample_config("OpenAI Images")).unwrap();
        let mut renamed = sample_config("改名后的配置");
        renamed.api_key = "sk-test".to_string();

        let edited = save(dir.path(), Some(&info.file), &renamed).unwrap();
        assert_eq!(edited.file, "openai-images.yaml");
        assert!(dir.path().join("openai-images.yaml").exists());
    }

    #[test]
    fn 未知字段在解析时被拒绝() {
        let raw = r#"
name: "X"
api: "https://api.example.com/a"
api_key: "sk-1"
extra: 1
"#;
        assert!(schema::parse_provider(raw).is_err());
    }

    #[test]
    fn scan_隔离无效文件() {
        let dir = tempdir().unwrap();
        save(dir.path(), None, &sample_config("Good")).unwrap();
        fs::write(dir.path().join("broken.yaml"), "not: [valid").unwrap();

        let entries = scan(dir.path());
        assert_eq!(entries.len(), 2);
        let valid = entries
            .iter()
            .filter(|e| matches!(e, ProviderEntry::Valid { .. }))
            .count();
        assert_eq!(valid, 1);
    }

    #[test]
    fn 写入文件权限为0600() {
        let dir = tempdir().unwrap();
        let info = save(dir.path(), None, &sample_config("Private")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join(&info.file))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn settings_默认与往返() {
        let dir = tempdir().unwrap();
        let s = load_settings(dir.path()).unwrap();
        assert_eq!(s, AppSettings::default());

        let next = AppSettings {
            current_provider_file: Some("a.yaml".to_string()),
            system_prompt: "自定义".to_string(),
        };
        save_settings(dir.path(), &next).unwrap();
        assert_eq!(load_settings(dir.path()).unwrap(), next);
    }
}

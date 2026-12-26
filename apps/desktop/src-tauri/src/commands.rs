//! IPC 命令层（dev-design §10）：薄壳，只做路径解析与参数转换，业务在 service 模块。
//!
//! 契约：
//! - `send_message` API 失败时消息已落盘（assistant = failed，脱敏摘要），命令返回脱敏错误
//! - 发送过程经 `send_progress` 事件推送阶段（compressing / requesting / saving）
//! - `send_message` / `retry_message` / `list_messages` / `clear_conversation`
//!   经 `conversation::store::MessageStore`（tauri-plugin-store）读写

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Emitter, Manager};

use crate::cache::CacheStats;
use crate::config::presets::ProviderPreset;
use crate::config::schema::{AppSettings, ProviderConfig};
use crate::config::{ProviderEntry, ProviderInfo, PROVIDERS_DIR};
use crate::conversation::store::{MessageStore, PluginStore};
use crate::conversation::{self, Message};
use crate::error::{AppError, AppResult};
use crate::menu;
use crate::pipeline;

fn config_dir(app: &AppHandle) -> AppResult<PathBuf> {
    app.path()
        .app_config_dir()
        .map_err(|e| AppError::Storage(e.to_string()))
}

fn cache_root(app: &AppHandle) -> AppResult<PathBuf> {
    app.path()
        .app_cache_dir()
        .map_err(|e| AppError::Storage(e.to_string()))
}

fn providers_dir(app: &AppHandle) -> AppResult<PathBuf> {
    Ok(config_dir(app)?.join(PROVIDERS_DIR))
}

fn conversation_store(app: &AppHandle) -> AppResult<PluginStore<tauri::Wry>> {
    PluginStore::new(app)
}

// ---------- 提供商配置 ----------

#[tauri::command]
pub fn list_providers(app: AppHandle) -> AppResult<Vec<ProviderEntry>> {
    Ok(crate::config::scan(&providers_dir(&app)?))
}

#[tauri::command]
pub fn save_provider(
    app: AppHandle,
    file: Option<String>,
    config: ProviderConfig,
) -> AppResult<ProviderInfo> {
    crate::config::save(&providers_dir(&app)?, file.as_deref(), &config)
}

#[tauri::command]
pub fn delete_provider(app: AppHandle, file: String) -> AppResult<Option<String>> {
    let dir = providers_dir(&app)?;
    crate::config::delete(&dir, &file)?;

    // 删除当前配置时自动切换（dev-design §4.4）：取剩余第一个有效配置，否则置空
    let mut settings = crate::config::load_settings(&config_dir(&app)?)?;
    if settings.current_provider_file.as_deref() == Some(file.as_str()) {
        let next = crate::config::scan(&dir).into_iter().find_map(|e| match e {
            ProviderEntry::Valid { file, .. } => Some(file),
            ProviderEntry::Invalid { .. } => None,
        });
        settings.current_provider_file = next.clone();
        crate::config::save_settings(&config_dir(&app)?, &settings)?;
        Ok(next)
    } else {
        Ok(settings.current_provider_file)
    }
}

#[tauri::command]
pub fn duplicate_provider(app: AppHandle, file: String) -> AppResult<ProviderInfo> {
    let dir = providers_dir(&app)?;
    let mut config = crate::config::load(&dir, &file)?;
    config.name = format!("{}副本", config.name);
    // api_key 复用由前端确认后才调用本命令（dev-design §3.1.3）
    crate::config::save(&dir, None, &config)
}

#[tauri::command]
pub fn set_current_provider(app: AppHandle, file: String) -> AppResult<AppSettings> {
    // 仅当配置存在且有效才允许设为当前
    crate::config::load(&providers_dir(&app)?, &file)?;

    let mut settings = crate::config::load_settings(&config_dir(&app)?)?;
    settings.current_provider_file = Some(file);
    crate::config::save_settings(&config_dir(&app)?, &settings)?;
    Ok(settings)
}

/// 导出单个 YAML 到目标路径（调用方负责提醒导出内容含明文 API Key）
#[tauri::command]
pub fn export_provider(app: AppHandle, file: String, dest: String) -> AppResult<()> {
    let dir = providers_dir(&app)?;
    crate::config::load(&dir, &file)?; // 源配置必须存在且有效
    std::fs::copy(dir.join(&file), Path::new(&dest))
        .map_err(|e| AppError::Storage(format!("导出失败：{e}")))?;
    Ok(())
}

/// 导入 YAML：
/// - `new_name` 提供时以新名创建（冲突时改为报错）
/// - 否则 name 冲突时，`overwrite=true` 覆盖冲突文件，未确认则返回 NameConflict
#[tauri::command]
pub fn import_provider(
    app: AppHandle,
    src: String,
    overwrite: Option<bool>,
    new_name: Option<String>,
) -> AppResult<ProviderInfo> {
    let dir = providers_dir(&app)?;
    let raw = std::fs::read_to_string(&src)
        .map_err(|e| AppError::Storage(format!("读取导入文件失败：{e}")))?;
    let mut config =
        crate::config::schema::parse_provider(&raw).map_err(AppError::ConfigInvalid)?;

    if let Some(new_name) = new_name {
        config.name = new_name;
        return crate::config::save(&dir, None, &config);
    }

    let conflict = crate::config::scan(&dir)
        .into_iter()
        .find(|e| e.name() == Some(config.name.as_str()));
    match conflict {
        None => crate::config::save(&dir, None, &config),
        Some(entry) if overwrite.unwrap_or(false) => {
            crate::config::save(&dir, Some(entry.file()), &config)
        }
        Some(entry) => Err(AppError::NameConflict {
            name: config.name.clone(),
            existing_file: entry.file().to_string(),
        }),
    }
}

// ---------- 预置模板 ----------

/// 内置预置模板（dev-design §4.7）：供“从预置新增”预填表单，不含 api_key
#[tauri::command]
pub fn list_presets() -> AppResult<Vec<ProviderPreset>> {
    Ok(crate::config::presets::list())
}

// ---------- 应用设置 ----------

#[tauri::command]
pub fn get_settings(app: AppHandle) -> AppResult<AppSettings> {
    crate::config::load_settings(&config_dir(&app)?)
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: AppSettings) -> AppResult<AppSettings> {
    crate::config::save_settings(&config_dir(&app)?, &settings)?;
    Ok(settings)
}

// ---------- 对话与发送 ----------

#[tauri::command]
pub fn list_messages(app: AppHandle) -> AppResult<Vec<Message>> {
    conversation_store(&app)?.load()
}

/// 发送图片 + 提示词。
///
/// 图片压缩 + API 调用是阻塞操作，放 blocking 线程池执行：
/// 同步命令默认跑在主线程的 invoke 处理里，会卡死 WebView（鼠标转圈、输入不刷新）。
/// `image_paths` 为图片绝对路径数组（多图仅 `params_schema.image.type: string[]` 配置可用）。
#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    image_paths: Vec<String>,
    prompt: String,
    provider_file: String,
    param_overrides: serde_json::Value,
) -> AppResult<pipeline::SendResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = conversation_store(&app)?;
        let input = pipeline::SendInput {
            image_paths: image_paths.into_iter().map(PathBuf::from).collect(),
            prompt,
            provider_file,
            param_overrides,
        };
        pipeline::send_message(
            &store,
            &config_dir(&app)?,
            &cache_root(&app)?,
            &input,
            &|phase| {
                let _ = app.emit("send_progress", phase);
            },
        )
    })
    .await
    .map_err(|_| AppError::Internal("发送任务意外中断，请重试".to_string()))?
}

/// 重试失败消息；同 `send_message`，阻塞请求走 blocking 线程池不卡主线程
#[tauri::command]
pub async fn retry_message(app: AppHandle, message_id: String) -> AppResult<Message> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = conversation_store(&app)?;
        pipeline::retry_message(
            &store,
            &config_dir(&app)?,
            &cache_root(&app)?,
            &message_id,
            &|phase| {
                let _ = app.emit("send_progress", phase);
            },
        )
    })
    .await
    .map_err(|_| AppError::Internal("重试任务意外中断，请重试".to_string()))?
}

/// 清空对话：只清 store 消息数组，不触碰 providers/*.yaml 与 settings.yaml
#[tauri::command]
pub fn clear_conversation(app: AppHandle) -> AppResult<()> {
    conversation_store(&app)?.save(&[])
}

// ---------- 缓存统计与清理 ----------

#[tauri::command]
pub fn get_cache_stats(app: AppHandle) -> AppResult<CacheStats> {
    crate::cache::stats(&cache_root(&app)?)
}

/// 清理图片缓存 + 置换消息引用（dev-design §8.3）；返回删除的缓存文件数
#[tauri::command]
pub fn clear_image_cache(app: AppHandle) -> AppResult<u64> {
    let removed = crate::cache::clear_images(&cache_root(&app)?)?;

    let store = conversation_store(&app)?;
    let mut messages = store.load()?;
    if conversation::mark_refs_cleared(&mut messages) > 0 {
        store.save(&messages)?;
    }
    Ok(removed)
}

/// 将消息中的相对缓存引用解析为绝对路径（前端经 convertFileSrc 加载缩略图）；
/// 远程 URL 原样返回
#[tauri::command]
pub fn resolve_asset_path(app: AppHandle, reference: String) -> AppResult<String> {
    if reference.starts_with("http://") || reference.starts_with("https://") {
        return Ok(reference);
    }
    Ok(cache_root(&app)?
        .join(&reference)
        .to_string_lossy()
        .into_owned())
}

/// 把用户在文件对话框中选定的**单个文件**放行给 asset protocol。
/// scope 仅 `$APPCACHE/**`，不放行则选定图片的缩略图（发送前预览、
/// 乐观上屏的用户消息）会被拦；发送后由 cache 副本接管，不再依赖此放行。
#[tauri::command]
pub fn allow_asset_file(app: AppHandle, path: String) -> AppResult<()> {
    app.asset_protocol_scope()
        .allow_file(Path::new(&path))
        .map_err(|e| AppError::Storage(e.to_string()))
}

// ---------- 右键菜单 ----------

/// 弹出右键菜单（tauri::menu 原生菜单，dev-design §11.2）。
/// 菜单项创建与弹出内部走 `run_on_main_thread_blocking`，主线程调用会死锁，
/// 因此必须放 blocking 线程池执行。
#[tauri::command]
pub async fn show_context_menu(app: AppHandle, request: menu::ContextMenuRequest) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || menu::show(&app, request))
        .await
        .map_err(|_| AppError::Internal("右键菜单弹出失败，请重试".to_string()))?
}

/// 保存图片：复制到用户在保存对话框中选定的 dest（用户显式选择的路径，dev-design §12 Q13）
#[tauri::command]
pub async fn save_image_file(path: String, dest: String) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::copy(Path::new(&path), Path::new(&dest))
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    })
    .await
    .map_err(|_| AppError::Internal("保存任务意外中断，请重试".to_string()))?
}

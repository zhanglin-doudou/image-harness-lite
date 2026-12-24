//! 右键菜单（dev-design §11.2）：用 `tauri::menu` 弹原生菜单，按右键目标分三种——
//! 图片（保存/复制/添加到对话）、选中文字（复制/剪切）、输入框（粘贴，剪贴板为空时禁用）。
//!
//! 分工与线程约束：
//! - 前端 `contextmenu` 事件判定目标，调 `show_context_menu` 并附图片绝对路径/选中文字；
//! - 菜单项创建与 `popup` 在 tauri 内部都走 `run_on_main_thread_blocking`，
//!   **主线程调用会死锁**，因此 `show` 必须在非主线程执行（commands 侧用 `spawn_blocking`）；
//! - 剪贴板读写、图片解码等阻塞工作放 blocking 线程池；
//! - 菜单动作经 `context_menu_action` 事件回前端做 DOM 侧效果（插入/删除选区、写入待发送图片）。

use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::menu::{ContextMenu, Menu, MenuEvent, MenuItem};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_clipboard_manager::ClipboardExt;

use crate::error::{AppError, AppResult};

/// 菜单动作回传事件名（前端 `listen(ACTION_EVENT)`）
pub const ACTION_EVENT: &str = "context_menu_action";

const ID_SAVE_IMAGE: &str = "save_image";
const ID_COPY_IMAGE: &str = "copy_image";
const ID_ADD_TO_CONVERSATION: &str = "add_to_conversation";
const ID_COPY_TEXT: &str = "copy_text";
const ID_CUT_TEXT: &str = "cut_text";
const ID_PASTE: &str = "paste";

/// 前端右键请求：`kind` = image / text / input
#[derive(Debug, Clone, Deserialize)]
pub struct ContextMenuRequest {
    pub kind: String,
    /// kind=image：图片绝对路径（前端已经 `resolve_asset_path` 解析）
    #[serde(default)]
    pub reference: Option<String>,
    /// kind=text：选中的文字
    #[serde(default)]
    pub text: Option<String>,
}

/// 最近一次右键请求；菜单点击时取回上下文
#[derive(Default)]
pub struct ContextMenuState {
    current: Mutex<Option<ContextMenuRequest>>,
}

/// 菜单动作（发回前端执行 DOM 侧效果与提示）
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum MenuAction {
    SaveImage { reference: String },
    AddToConversation { reference: String },
    CopyImage { ok: bool },
    CopyText { ok: bool, cut: bool },
    Paste { text: String },
}

fn menu_err(e: tauri::Error) -> AppError {
    AppError::Internal(format!("右键菜单创建失败：{e}"))
}

/// 构建并在光标处弹出右键菜单（须在非主线程调用，见模块注释）
pub fn show(app: &AppHandle, request: ContextMenuRequest) -> AppResult<()> {
    let menu = build_menu(app, &request)?;
    *app.state::<ContextMenuState>().current.lock().unwrap() = Some(request);
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| AppError::Internal("找不到主窗口".to_string()))?
        .as_ref()
        .window();
    menu.popup(window)
        .map_err(|e| AppError::Internal(format!("右键菜单弹出失败：{e}")))?;
    Ok(())
}

fn build_menu(app: &AppHandle, request: &ContextMenuRequest) -> AppResult<Menu<Wry>> {
    match request.kind.as_str() {
        "image" => {
            let m_save = item(app, ID_SAVE_IMAGE, "保存", true)?;
            let m_copy = item(app, ID_COPY_IMAGE, "复制", true)?;
            let m_add = item(app, ID_ADD_TO_CONVERSATION, "添加到对话", true)?;
            Menu::with_items(app, &[&m_save, &m_copy, &m_add]).map_err(menu_err)
        }
        "text" => {
            let m_copy = item(app, ID_COPY_TEXT, "复制", true)?;
            let m_cut = item(app, ID_CUT_TEXT, "剪切", true)?;
            Menu::with_items(app, &[&m_copy, &m_cut]).map_err(menu_err)
        }
        "input" => {
            // 剪贴板没有内容（或只有图片）时禁用粘贴
            let enabled = clipboard_text(app).is_some_and(|t| !t.is_empty());
            let m_paste = item(app, ID_PASTE, "粘贴", enabled)?;
            Menu::with_items(app, &[&m_paste]).map_err(menu_err)
        }
        _ => Err(AppError::Internal("未知的右键菜单类型".to_string())),
    }
}

fn item(app: &AppHandle, id: &str, text: &str, enabled: bool) -> AppResult<MenuItem<Wry>> {
    MenuItem::with_id(app, id, text, enabled, None::<&str>).map_err(menu_err)
}

/// 菜单点击分发（`main.rs` 里 `on_menu_event` 注册）；阻塞工作放 blocking 线程池
pub fn handle_event(app: &AppHandle, event: MenuEvent) {
    let request = app
        .state::<ContextMenuState>()
        .current
        .lock()
        .unwrap()
        .clone();
    let Some(request) = request else { return };

    match event.id().as_ref() {
        ID_SAVE_IMAGE => {
            if let Some(reference) = request.reference {
                emit_action(app, &MenuAction::SaveImage { reference });
            }
        }
        ID_ADD_TO_CONVERSATION => {
            if let Some(reference) = request.reference {
                emit_action(app, &MenuAction::AddToConversation { reference });
            }
        }
        ID_COPY_IMAGE => {
            let Some(path) = request.reference else {
                return;
            };
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let ok = copy_image(&app, Path::new(&path)).is_ok();
                emit_action(&app, &MenuAction::CopyImage { ok });
            });
        }
        ID_COPY_TEXT | ID_CUT_TEXT => {
            let cut = event.id().as_ref() == ID_CUT_TEXT;
            let text = request.text.unwrap_or_default();
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let ok = app.clipboard().write_text(&text).is_ok();
                emit_action(&app, &MenuAction::CopyText { ok, cut });
            });
        }
        ID_PASTE => {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let text = clipboard_text(&app).unwrap_or_default();
                emit_action(&app, &MenuAction::Paste { text });
            });
        }
        _ => {}
    }
}

fn clipboard_text(app: &AppHandle) -> Option<String> {
    app.clipboard().read_text().ok()
}

/// 复制图片到系统剪贴板：解码为 RGBA 后交给剪贴板插件（图片字节不经过 IPC）
fn copy_image(app: &AppHandle, path: &Path) -> AppResult<()> {
    let img = image::open(path).map_err(|e| AppError::Image(format!("读取图片失败：{e}")))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    let image = tauri::image::Image::new_owned(rgba.into_raw(), width, height);
    app.clipboard()
        .write_image(&image)
        .map_err(|e| AppError::Internal(format!("写入剪贴板失败：{e}")))?;
    Ok(())
}

fn emit_action(app: &AppHandle, action: &MenuAction) {
    if let Err(e) = app.emit(ACTION_EVENT, action) {
        log::warn!("右键菜单动作事件发送失败：{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 菜单动作序列化带action标签() {
        let value = serde_json::to_value(&MenuAction::CopyText {
            ok: true,
            cut: true,
        })
        .unwrap();
        assert_eq!(value["action"], "copy_text");
        assert_eq!(value["ok"], true);
        assert_eq!(value["cut"], true);

        let paste = serde_json::to_value(&MenuAction::Paste { text: "hi".into() }).unwrap();
        assert_eq!(paste["action"], "paste");
        assert_eq!(paste["text"], "hi");
    }

    #[test]
    fn 请求反序列化容忍缺省字段() {
        let request: ContextMenuRequest = serde_json::from_str(r#"{"kind":"input"}"#).unwrap();
        assert_eq!(request.kind, "input");
        assert!(request.reference.is_none());
        assert!(request.text.is_none());
    }
}

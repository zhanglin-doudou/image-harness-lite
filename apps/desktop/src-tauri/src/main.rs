mod api;
mod cache;
mod commands;
mod config;
mod conversation;
mod error;
mod image;
mod menu;
mod pipeline;

use conversation::store::MessageStore;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(log::LevelFilter::Warn)
                .build(),
        )
        .setup(|app| {
            // 启动时执行对话裁剪（dev-design §8.2）：最新 100 条 且 30 天内（交集）
            let store = conversation::store::PluginStore::new(app.handle())?;
            let mut messages = store.load()?;
            let before = messages.len();
            conversation::trim::trim(&mut messages, conversation::now_ts());
            if messages.len() != before {
                store.save(&messages)?;
            }
            Ok(())
        })
        // 右键菜单上下文与动作分发（dev-design §11.2）
        .manage(menu::ContextMenuState::default())
        .on_menu_event(menu::handle_event)
        .invoke_handler(tauri::generate_handler![
            commands::list_providers,
            commands::list_presets,
            commands::save_provider,
            commands::delete_provider,
            commands::duplicate_provider,
            commands::set_current_provider,
            commands::export_provider,
            commands::import_provider,
            commands::get_settings,
            commands::save_settings,
            commands::list_messages,
            commands::send_message,
            commands::retry_message,
            commands::get_cache_stats,
            commands::clear_image_cache,
            commands::clear_conversation,
            commands::resolve_asset_path,
            commands::allow_asset_file,
            commands::show_context_menu,
            commands::save_image_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

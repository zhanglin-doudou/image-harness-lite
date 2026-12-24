mod api;
mod cache;
mod commands;
mod config;
mod conversation;
mod error;
mod image;
mod pipeline;

use conversation::store::MessageStore;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

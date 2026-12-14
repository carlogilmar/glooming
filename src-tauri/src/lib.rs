// `pub` for the same reason `db` is: `tests/pipeline.rs` runs the real chain
// rather than a copy of it.
pub mod commands;
mod error;
pub mod git;

// `db` is public for its serde models, which the integration tests construct.
pub mod db;

pub mod index;
// The project model and Gloom-lang (IMPLEMENTATION_PLAN.md §12).
pub mod model;
pub mod query;
// Public so the integration tests in tests/ can exercise the pipeline directly.
pub mod parse;

use commands::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let path = db::default_db_path()?;
            let pool = tauri::async_runtime::block_on(db::open_pool(&path))?;
            app.manage(AppState { pool, models: Default::default() });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::files::open_file,
            commands::files::branch_of,
            commands::files::blame_file,
            commands::docs::create_doc,
            commands::docs::save_doc,
            commands::docs::set_doc_kind,
            commands::docs::load_doc,
            commands::docs::list_docs,
            commands::docs::delete_doc,
            commands::docs::export_note,
            commands::hub::hub,
            commands::hub::create_topic,
            commands::hub::rename_topic,
            commands::hub::delete_topic,
            commands::hub::arrange_hub,
            commands::projects::open_project,
            commands::projects::recent_projects,
            commands::projects::forget_project,
            commands::projects::project_files,
            commands::projects::project_index,
            commands::query::model_build,
            commands::query::model_refresh,
            commands::query::run_query,
            commands::query::analyze_query,
            commands::query::gloom_lang,
        ])
        .run(tauri::generate_context!())
        .expect("error while running lgtm");
}

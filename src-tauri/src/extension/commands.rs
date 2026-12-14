//! 桌面端调用。安装分两步：先预览，用户确认后再提交。

use tauri::State;

use crate::database::AppState;

#[tauri::command]
pub fn list_extensions(state: State<'_, AppState>) -> Result<Vec<serde_json::Value>, String> {
    let db = state.lock_db()?;
    let _ = super::example::ensure(&db);
    Ok(super::load_all(&db)
        .iter()
        .map(|item| super::describe(&db, item))
        .collect())
}

#[tauri::command]
pub fn preview_extension(
    source: String,
    _state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    super::install::preview(&source)
}

#[tauri::command]
pub fn commit_extension(
    staging_id: String,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let db = state.lock_db()?;
    let loaded = super::install::commit(&db, &staging_id)?;
    Ok(super::describe(&db, &loaded))
}

#[tauri::command]
pub fn set_extension_enabled(
    id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let db = state.lock_db()?;
    super::set_enabled(&db, &id, enabled)
}

#[tauri::command]
pub fn uninstall_extension(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.lock_db()?;
    super::install::uninstall(&db, &id)
}

#[tauri::command]
pub fn fork_extension(id: String, state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let db = state.lock_db()?;
    let loaded = super::install::fork(&db, &id)?;
    Ok(super::describe(&db, &loaded))
}

#[tauri::command]
pub fn extension_views(
    location: String,
    state: State<'_, AppState>,
) -> Result<Vec<serde_json::Value>, String> {
    let db = state.lock_db()?;
    super::site::views(&db, &location)
}

#[tauri::command]
pub fn restore_example_extension(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let db = state.lock_db()?;
    let loaded = super::example::restore(&db)?;
    Ok(super::describe(&db, &loaded))
}

#[tauri::command]
pub fn scaffold_extension(
    dir: String,
    id: String,
    template: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    super::scaffold::scaffold(std::path::Path::new(&dir), &id, &template, &title)?;
    let db = state.lock_db()?;
    let loaded = super::register_dev(&db, std::path::Path::new(&dir), super::store::State::Dev)?;
    Ok(super::describe(&db, &loaded))
}

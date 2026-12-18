//! 前端调用的用量探测命令。

use tauri::{AppHandle, Manager};

use super::{account::probe_stored, probe, RuntimeUsage};

#[tauri::command]
pub async fn probe_runtime_usage(
    runtime_id: String,
    _app: AppHandle,
) -> Result<RuntimeUsage, String> {
    let _span = crate::diag::span("probe_runtime_usage");
    tauri::async_runtime::spawn_blocking(move || probe(&runtime_id))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn probe_runtime_usages(
    runtime_ids: Vec<String>,
    _app: AppHandle,
) -> Result<Vec<RuntimeUsage>, String> {
    let _span = crate::diag::span("probe_runtime_usages");
    tauri::async_runtime::spawn_blocking(move || {
        runtime_ids
            .into_iter()
            .filter(|id| super::is_supported(id))
            .map(|id| probe(&id))
            .collect()
    })
    .await
    .map_err(|error| error.to_string())
}

/// 用账号库里这个账号保存的登录查用量。不切换当前 CLI 登录。
#[tauri::command]
pub async fn probe_runtime_account_usage(
    runtime_id: String,
    account_id: String,
    app: AppHandle,
) -> Result<RuntimeUsage, String> {
    let _span = crate::diag::span("probe_runtime_account_usage");
    tauri::async_runtime::spawn_blocking(move || {
        let dir = app
            .path()
            .app_data_dir()
            .map_err(|error| error.to_string())?
            .join(crate::runtime_accounts::STORE_DIR);
        let account = crate::runtime_accounts::load_account(&dir, &runtime_id, &account_id)?;
        Ok(probe_stored(&runtime_id, &account))
    })
    .await
    .map_err(|error| error.to_string())?
}

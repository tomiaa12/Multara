use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use super::{
    admin::{self, Actor},
    client,
    frame::RemoteError,
    gateway, identity, network, pairing,
    server::{self, HostStatus},
    store, terminals,
    web::{self, WebStatus},
};
use crate::database::AppState;

fn off_main<T: Send + 'static>(
    app: AppHandle,
    task: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static,
) -> impl std::future::Future<Output = Result<T, String>> {
    async move {
        tauri::async_runtime::spawn_blocking(move || task(&app))
            .await
            .map_err(|error| error.to_string())?
    }
}

fn devices_in_group(db: &rusqlite::Connection, group_id: &str) -> Vec<String> {
    store::list_devices(db)
        .unwrap_or_default()
        .into_iter()
        .filter(|device| device.group_id == group_id)
        .map(|device| device.id)
        .collect()
}

// ---------- 主机端 ----------

#[tauri::command]
pub async fn remote_host_get_status(app: AppHandle) -> Result<HostStatus, String> {
    off_main(app, server::status).await
}

#[tauri::command]
pub async fn remote_host_set_enabled(enabled: bool, app: AppHandle) -> Result<HostStatus, String> {
    off_main(app, move |app| {
        {
            let state = app.state::<AppState>();
            let db = state.lock_db()?;
            store::set_setting(
                &db,
                store::HOST_ENABLED_KEY,
                if enabled { "true" } else { "false" },
            )?;
        }
        if enabled {
            server::listen(app)?;
        } else {
            server::stop();
            if !web::running() {
                pairing::cancel_code();
            }
        }
        server::status(app)
    })
    .await
}

#[tauri::command]
pub async fn remote_host_set_port(port: u16, app: AppHandle) -> Result<HostStatus, String> {
    off_main(app, move |app| {
        if port == 0 {
            return Err(tr!("端口无效"));
        }
        let enabled = {
            let state = app.state::<AppState>();
            let db = state.lock_db()?;
            store::set_setting(&db, store::HOST_PORT_KEY, &port.to_string())?;
            store::host_enabled(&db)
        };
        if enabled {
            server::listen(app)?;
        }
        server::status(app)
    })
    .await
}

#[tauri::command]
pub async fn remote_host_set_network_allowed(
    cidr: String,
    allowed: bool,
    app: AppHandle,
) -> Result<HostStatus, String> {
    off_main(app, move |app| {
        {
            let state = app.state::<AppState>();
            let db = state.lock_db()?;
            network::set_network_allowed(&db, &cidr, allowed)?;
        }
        server::disconnect_disallowed(app);
        server::status(app)
    })
    .await
}

#[tauri::command]
pub async fn remote_host_set_allow_other(
    allowed: bool,
    app: AppHandle,
) -> Result<HostStatus, String> {
    off_main(app, move |app| {
        {
            let state = app.state::<AppState>();
            let db = state.lock_db()?;
            network::set_allow_other(&db, allowed)?;
        }
        server::disconnect_disallowed(app);
        server::status(app)
    })
    .await
}

#[tauri::command]
pub fn remote_host_connection_log() -> Vec<network::ConnectionAttempt> {
    network::connection_log()
}

#[tauri::command]
pub async fn remote_pairing_create(app: AppHandle) -> Result<pairing::PairingCode, String> {
    off_main(app, |app| {
        let status = server::status(app)?;
        if !status.running && !web::running() {
            return Err(tr!("请先开启主机模式"));
        }
        pairing::create_code(&status.fingerprint, &status.addresses, status.port)
    })
    .await
}

#[tauri::command]
pub fn remote_pairing_cancel() {
    pairing::cancel_code();
}

#[tauri::command]
pub fn remote_pairing_pending() -> Vec<pairing::PendingPairing> {
    pairing::list_pending()
}

#[tauri::command]
pub async fn remote_pairing_confirm(
    id: String,
    accept: bool,
    name: String,
    owner_note: String,
    group_id: String,
    app: AppHandle,
) -> Result<Option<store::Device>, String> {
    off_main(app, move |app| {
        admin::pairing_confirm(
            app,
            Actor::Local,
            &id,
            accept,
            &name,
            &owner_note,
            &group_id,
        )
        .map_err(|error| error.message)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    #[serde(flatten)]
    pub device: store::Device,
    pub online: bool,
    /// 在线时取自连接：`app` / `http` / `https`。
    pub transport: Option<String>,
    /// 当前（或最近一次）来源地址所在的已知网段。
    pub network: Option<String>,
    pub running: u32,
    pub total_tokens: i64,
    pub cost_usd: f64,
}

fn address_ip(address: &str) -> Option<std::net::IpAddr> {
    address
        .parse::<std::net::SocketAddr>()
        .map(|addr| addr.ip())
        .or_else(|_| address.parse())
        .ok()
}

#[tauri::command]
pub async fn remote_devices_list(app: AppHandle) -> Result<Vec<DeviceView>, String> {
    off_main(app, |app| {
        let connections = server::paired_connections();
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        store::list_devices(&db)?
            .into_iter()
            .map(|device| {
                let (running, total_tokens, cost_usd) = db
                    .query_row(
                        "SELECT COALESCE(SUM(status IN ('queued', 'running')), 0),
                                COALESCE(SUM(input_tokens + output_tokens + cache_read_tokens + cache_write_tokens), 0),
                                COALESCE(SUM(cost_usd), 0)
                         FROM agent_runs WHERE origin_principal=?1",
                        [format!("device:{}", device.id)],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .unwrap_or((0, 0, 0.0));
                let conn = connections.iter().find(|(id, _)| *id == device.id).map(|(_, conn)| conn);
                let address = conn.map(|conn| conn.address.as_str()).or(device.last_address.as_deref());
                Ok(DeviceView {
                    online: conn.is_some(),
                    transport: conn.map(|conn| conn.transport.to_string()),
                    network: address.and_then(address_ip).and_then(|ip| network::check(&db, ip).1),
                    running,
                    total_tokens,
                    cost_usd,
                    device,
                })
            })
            .collect()
    })
    .await
}

#[tauri::command]
pub async fn remote_device_update(
    id: String,
    name: String,
    owner_note: String,
    group_id: String,
    app: AppHandle,
) -> Result<(), String> {
    off_main(app, move |app| {
        let group_changed = {
            let state = app.state::<AppState>();
            let db = state.lock_db()?;
            let previous = store::get_device(&db, &id)?.map(|device| device.group_id);
            store::update_device(&db, &id, &name, &owner_note, &group_id)?;
            previous.as_deref() != Some(group_id.trim())
        };
        // 只改设备名不改角色，对端权限没变，不要让对方整页重载。
        if group_changed {
            gateway::notify_permissions_changed(&[id]);
        }
        let _ = app.emit(server::DEVICES_CHANGED_EVENT, ());
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn remote_device_disconnect(id: String) {
    server::disconnect_device(&id);
}

#[tauri::command]
pub async fn remote_device_remove(id: String, app: AppHandle) -> Result<(), String> {
    off_main(app, move |app| {
        {
            let state = app.state::<AppState>();
            let db = state.lock_db()?;
            store::audit_device(&db, &id, "remove", None, None, "ok", Value::Null);
            store::delete_device(&db, &id)?;
        }
        server::disconnect_device(&id);
        terminals::close_all(app, &id);
        let _ = app.emit(server::DEVICES_CHANGED_EVENT, ());
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn remote_groups_list(app: AppHandle) -> Result<Vec<store::Group>, String> {
    off_main(app, |app| {
        store::list_groups(&*app.state::<AppState>().lock_db()?)
    })
    .await
}

#[tauri::command]
pub async fn remote_group_save(
    group: store::Group,
    app: AppHandle,
) -> Result<store::Group, String> {
    off_main(app, move |app| {
        let (saved, devices) = {
            let state = app.state::<AppState>();
            let db = state.lock_db()?;
            let saved = store::save_group(&db, &group)?;
            let devices = devices_in_group(&db, &saved.id);
            (saved, devices)
        };
        gateway::notify_permissions_changed(&devices);
        Ok(saved)
    })
    .await
}

#[tauri::command]
pub async fn remote_group_delete(id: String, app: AppHandle) -> Result<(), String> {
    off_main(app, move |app| {
        store::delete_group(&*app.state::<AppState>().lock_db()?, &id)
    })
    .await
}

#[tauri::command]
pub async fn remote_approvals_list(
    pending_only: bool,
    app: AppHandle,
) -> Result<Vec<store::Approval>, String> {
    off_main(app, move |app| {
        store::list_approvals(&*app.state::<AppState>().lock_db()?, pending_only)
    })
    .await
}

#[tauri::command]
pub async fn remote_approval_decide(
    id: String,
    approve: bool,
    app: AppHandle,
) -> Result<(), String> {
    off_main(app, move |app| {
        admin::approval_decide(app, Actor::Local, &id, approve).map_err(|error| error.message)
    })
    .await
}

// ---------- 网页访问 ----------

#[tauri::command]
pub async fn remote_web_get_status(app: AppHandle) -> Result<WebStatus, String> {
    off_main(app, web::status).await
}

#[tauri::command]
pub async fn remote_web_set_enabled(enabled: bool, app: AppHandle) -> Result<WebStatus, String> {
    off_main(app, move |app| web::set_enabled(app, enabled)).await
}

#[tauri::command]
pub async fn remote_web_set_port(port: u16, app: AppHandle) -> Result<WebStatus, String> {
    off_main(app, move |app| web::set_port(app, port)).await
}

#[tauri::command]
pub async fn remote_web_set_https(https: bool, app: AppHandle) -> Result<WebStatus, String> {
    off_main(app, move |app| web::set_https(app, https)).await
}

#[tauri::command]
pub async fn remote_audit_query(
    query: store::AuditQuery,
    app: AppHandle,
) -> Result<store::AuditPage, String> {
    off_main(app, move |app| {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        store::prune_audit(&db);
        store::query_audit(&db, &query)
    })
    .await
}

// ---------- 控制端 ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostView {
    #[serde(flatten)]
    pub host: store::Host,
    pub status: Option<client::HostConnStatus>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFace {
    pub name: String,
    pub avatar: String,
    pub revision: String,
}

#[tauri::command]
pub async fn remote_publish_profile(
    name: String,
    avatar: String,
    app: AppHandle,
) -> Result<(), String> {
    off_main(app, move |app| {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        store::publish_host_face(&db, &name, &avatar)
    })
    .await
}

/// 本机已发布的头像。开发页和生产包的 localStorage 不共用，界面用这份对齐。
#[tauri::command]
pub async fn remote_local_face(app: AppHandle) -> Result<Option<LocalFace>, String> {
    off_main(app, |app| {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        Ok(store::host_face(&db).map(|face| LocalFace {
            name: face.name,
            avatar: face.avatar,
            revision: face.revision,
        }))
    })
    .await
}

#[tauri::command]
pub async fn remote_hosts_list(app: AppHandle) -> Result<Vec<HostView>, String> {
    off_main(app, |app| {
        let statuses = client::statuses();
        let hosts = store::list_hosts(&*app.state::<AppState>().lock_db()?)?;
        Ok(hosts
            .into_iter()
            .map(|host| HostView {
                status: statuses
                    .iter()
                    .find(|status| status.host_id == host.id)
                    .cloned(),
                host,
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub fn remote_identity(app: AppHandle) -> Result<String, String> {
    identity::load_or_create(&server::app_data(&app)?).map(|identity| identity.fingerprint)
}

#[tauri::command]
pub async fn remote_host_pair(
    address: String,
    port: u16,
    code: String,
    fingerprint: Option<String>,
    device_name: String,
    app: AppHandle,
) -> Result<store::Host, String> {
    off_main(app, move |app| {
        let fingerprint = fingerprint
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let device_name = {
            let trimmed = device_name.trim();
            if trimmed.is_empty() {
                identity::local_device_name()
            } else {
                trimmed.chars().take(64).collect()
            }
        };
        let host = client::pair(app, &address, port, &code, fingerprint, &device_name)?;
        client::connect(app, &host.id);
        Ok(host)
    })
    .await
}

#[tauri::command]
pub async fn remote_host_update(
    id: String,
    name: String,
    address: String,
    port: u16,
    app: AppHandle,
) -> Result<(), String> {
    off_main(app, move |app| {
        store::update_host(
            &*app.state::<AppState>().lock_db()?,
            &id,
            &name,
            &address,
            port,
        )?;
        client::disconnect(&id);
        client::connect(app, &id);
        Ok(())
    })
    .await
}

/// 连接成功后把占位主机名换成对方电脑名；用户手动改过的名字不会动。
#[tauri::command]
pub async fn remote_host_sync_name(id: String, name: String, app: AppHandle) -> Result<(), String> {
    off_main(app, move |app| {
        store::sync_host_name(&*app.state::<AppState>().lock_db()?, &id, &name)
    })
    .await
}

#[tauri::command]
pub async fn remote_host_remove(id: String, app: AppHandle) -> Result<(), String> {
    off_main(app, move |app| {
        client::disconnect(&id);
        store::delete_host(&*app.state::<AppState>().lock_db()?, &id)
    })
    .await
}

#[tauri::command]
pub fn remote_host_connect(id: String, app: AppHandle) {
    client::connect(&app, &id);
}

#[tauri::command]
pub fn remote_host_disconnect(id: String) {
    client::disconnect(&id);
}

#[tauri::command]
pub async fn remote_invoke(
    host_id: String,
    cmd: String,
    args: Option<Value>,
    approval: Option<String>,
    app: AppHandle,
) -> Result<Value, RemoteError> {
    tauri::async_runtime::spawn_blocking(move || {
        client::invoke(
            &app,
            &host_id,
            &cmd,
            args.unwrap_or(Value::Object(Default::default())),
            approval,
        )
    })
    .await
    .map_err(|error| RemoteError::new("internal", error.to_string()))?
}

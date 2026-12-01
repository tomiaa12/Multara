//! 网页访问：主机在独立端口上提供 HTTP(S) + WebSocket，局域网内浏览器打开即用。
//! 设备、权限、审计与 Multara 控制端共用 `remote_devices` / `server::CONNS` / `gateway`。

mod assets;
#[cfg(debug_assertions)]
mod dev_proxy;
mod http;
mod pair;
mod server;
mod session;
mod socket;
mod tls;

use std::{
    net::TcpListener,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock, PoisonError,
    },
    thread::{self, JoinHandle},
};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::{identity, network, pairing, server as host, store};
use crate::database::AppState;

const ENABLED_KEY: &str = "remoteWebEnabled";
const PORT_KEY: &str = "remoteWebPort";
const HTTPS_KEY: &str = "remoteWebHttps";
pub const DEFAULT_PORT: u16 = 43131;

pub struct WebCtx {
    pub app: AppHandle,
    pub https: bool,
    pub port: u16,
    pub fingerprint: String,
    pub stop: Arc<AtomicBool>,
}

impl WebCtx {
    pub fn transport(&self) -> &'static str {
        if self.https {
            host::TRANSPORT_HTTPS
        } else {
            host::TRANSPORT_HTTP
        }
    }

    /// 已放行网段上的本机地址，Host 头只认这些（外加 localhost）。
    pub fn allowed_addresses(&self) -> Vec<String> {
        self.app
            .state::<AppState>()
            .lock_db()
            .map(|db| allowed_addresses(&db))
            .unwrap_or_default()
    }
}

fn allowed_addresses(db: &rusqlite::Connection) -> Vec<String> {
    network::local_networks(db)
        .into_iter()
        .filter(|network| network.allowed)
        .map(|network| network.address)
        .collect()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebAddress {
    pub address: String,
    pub cidr: String,
    pub interface: String,
    pub url: String,
    pub qr_svg: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub https: bool,
    pub addresses: Vec<WebAddress>,
    /// 仅 HTTPS 时给出，供用户在浏览器证书详情里核对。
    pub fingerprint: Option<String>,
    pub fingerprint_short: Option<String>,
    pub error: Option<String>,
}

struct Listener {
    port: u16,
    https: bool,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

static LISTENER: OnceLock<Mutex<Option<Listener>>> = OnceLock::new();
static LAST_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn listener_slot() -> std::sync::MutexGuard<'static, Option<Listener>> {
    LISTENER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn last_error() -> std::sync::MutexGuard<'static, Option<String>> {
    LAST_ERROR
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

struct Settings {
    enabled: bool,
    port: u16,
    https: bool,
}

fn settings(db: &rusqlite::Connection) -> Settings {
    Settings {
        enabled: store::setting(db, ENABLED_KEY).as_deref() == Some("true"),
        port: store::setting(db, PORT_KEY)
            .and_then(|value| value.parse().ok())
            .filter(|port: &u16| *port > 0)
            .unwrap_or(DEFAULT_PORT),
        https: store::setting(db, HTTPS_KEY).as_deref() == Some("true"),
    }
}

fn load_settings(app: &AppHandle) -> Result<Settings, String> {
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    Ok(settings(&db))
}

fn save(app: &AppHandle, key: &str, value: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    store::set_setting(&db, key, value)
}

/// 启动时按设置决定是否监听。
pub fn start(app: &AppHandle) {
    if load_settings(app).is_ok_and(|settings| settings.enabled) {
        if let Err(error) = listen(app) {
            crate::diag::write(&format!("remote web failed to start: {error}"));
        }
    }
}

fn listen(app: &AppHandle) -> Result<(), String> {
    stop();
    let Settings { port, https, .. } = load_settings(app)?;
    let identity = identity::load_or_create(&host::app_data(app)?)?;
    let tls = if https {
        Some(tls::server_config(&identity)?)
    } else {
        None
    };
    let socket = TcpListener::bind(("0.0.0.0", port)).map_err(|error| {
        let message = tr!("无法监听端口 {port}：{error}", port = port, error = error);
        *last_error() = Some(message.clone());
        message
    })?;
    socket
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    *last_error() = None;
    let stop_flag = Arc::new(AtomicBool::new(false));
    let ctx = Arc::new(WebCtx {
        app: app.clone(),
        https,
        port,
        fingerprint: identity.fingerprint,
        stop: Arc::clone(&stop_flag),
    });
    let thread = thread::Builder::new()
        .name("multara-remote-web".into())
        .spawn(move || server::accept_loop(ctx, socket, tls))
        .map_err(|error| error.to_string())?;
    *listener_slot() = Some(Listener {
        port,
        https,
        stop: stop_flag,
        thread,
    });
    Ok(())
}

/// 停止监听并断开全部网页连接（已有 WebSocket 以 1001 关闭）。
pub fn stop() {
    let Some(listener) = listener_slot().take() else {
        return;
    };
    listener.stop.store(true, Ordering::SeqCst);
    let _ = listener.thread.join();
    host::conns()
        .values()
        .filter(|conn| conn.is_web())
        .for_each(|conn| conn.request_stop());
}

pub fn running() -> bool {
    listener_slot().is_some()
}

pub fn status(app: &AppHandle) -> Result<WebStatus, String> {
    let (settings, networks) = {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        (settings(&db), network::local_networks(&db))
    };
    let running = listener_slot()
        .as_ref()
        .map(|listener| (listener.port, listener.https));
    let (port, https) = running.unwrap_or((settings.port, settings.https));
    let fingerprint = if https {
        Some(identity::load_or_create(&host::app_data(app)?)?.fingerprint)
    } else {
        None
    };
    let pair_query = pairing::active_code()
        .map(|code| format!("?pair={code}"))
        .unwrap_or_default();
    let addresses = networks
        .into_iter()
        .filter(|network| network.allowed)
        .map(|network| {
            let url = format!(
                "{}://{}:{port}/{pair_query}",
                http::scheme(https),
                network.address
            );
            Ok(WebAddress {
                qr_svg: pairing::qr_svg(&url)?,
                url,
                address: network.address,
                cidr: network.cidr,
                interface: network.interface,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(WebStatus {
        enabled: settings.enabled,
        running: running.is_some(),
        port,
        https,
        addresses,
        fingerprint_short: fingerprint.as_deref().map(identity::short_fingerprint),
        fingerprint,
        error: last_error().clone(),
    })
}

pub fn set_enabled(app: &AppHandle, enabled: bool) -> Result<WebStatus, String> {
    save(app, ENABLED_KEY, if enabled { "true" } else { "false" })?;
    if enabled {
        listen(app)?;
    } else {
        stop();
        *last_error() = None;
        if !host::running() {
            pairing::cancel_code();
        }
    }
    status(app)
}

pub fn set_port(app: &AppHandle, port: u16) -> Result<WebStatus, String> {
    let host_port = {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        store::host_port(&db)
    };
    if port == 0 || port == host_port {
        return Err(tr!("端口无效"));
    }
    save(app, PORT_KEY, &port.to_string())?;
    restart_if_enabled(app)
}

pub fn set_https(app: &AppHandle, https: bool) -> Result<WebStatus, String> {
    save(app, HTTPS_KEY, if https { "true" } else { "false" })?;
    restart_if_enabled(app)
}

fn restart_if_enabled(app: &AppHandle) -> Result<WebStatus, String> {
    if load_settings(app)?.enabled {
        listen(app)?;
    }
    status(app)
}

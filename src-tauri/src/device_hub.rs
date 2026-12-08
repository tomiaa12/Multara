//! 跟 T3 一样用 expo-device-hub 出实时画面。
//! iOS 走 serve-sim，Android 走 serve-emu（scrcpy + ffmpeg），浏览器再走 WebRTC。
//! 本机代理加上 hub 的令牌，页面只访问 127.0.0.1。

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const HUB_VERSION: &str = "0.26.1";
const HUB_PACKAGE: &str = "expo-device-hub";

/// Windows 上 hub 拉起的模拟器会带一个控制台，关掉那个窗口模拟器也没了。
const WINDOWS_EMULATOR_PRELOAD: &str = r#"import childProcess from "node:child_process";
import { syncBuiltinESMExports } from "node:module";
import { basename } from "node:path";
const spawn = childProcess.spawn;
childProcess.spawn = function(command, ...args) {
  if (typeof command === "string" && basename(command).toLowerCase() === "emulator.exe") {
    const index = Array.isArray(args[0]) ? 1 : 0;
    args[index] = { ...args[index], detached: false, windowsHide: true };
  }
  return Reflect.apply(spawn, this, [command, ...args]);
};
syncBuiltinESMExports();
"#;

struct RunningHub {
    child: Child,
    token: String,
    hub: SocketAddr,
    proxy: SocketAddr,
}

struct HubState {
    running: Option<RunningHub>,
}

fn state() -> &'static Mutex<HubState> {
    static STATE: OnceLock<Mutex<HubState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(HubState { running: None }))
}

#[tauri::command]
pub async fn device_hub_base(host: Option<String>) -> Result<String, String> {
    let host = host.filter(|value| !value.is_empty());
    tauri::async_runtime::spawn_blocking(move || {
        let running = match host {
            Some(alias) => ensure_remote_hub(&alias)?,
            None => ensure_hub()?,
        };
        Ok(format!("http://{running}"))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn device_hub_forget(host: String) -> Result<(), String> {
    forget_remote_hub(&host);
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubHttp {
    pub status: u16,
    pub body: String,
}

/// 远程桌面的页面到不了主机上的 hub，信令从这条命令转过去。
#[tauri::command]
pub async fn device_hub_http(
    method: String,
    path: String,
    body: Option<String>,
) -> Result<HubHttp, String> {
    tauri::async_runtime::spawn_blocking(move || device_hub_http_blocking(method, path, body))
        .await
        .map_err(|error| error.to_string())?
}

fn device_hub_http_blocking(
    method: String,
    path: String,
    body: Option<String>,
) -> Result<HubHttp, String> {
    if !path.starts_with("/vendor/") || path.contains("://") {
        return Err("device.unknown".into());
    }
    let proxy = ensure_hub()?;
    let payload = body.unwrap_or_default();
    let content_type = if payload.is_empty() {
        None
    } else {
        Some("application/json")
    };
    http_via(&proxy, &method, &path, content_type, payload.as_bytes())
}

fn http_via(
    proxy: &SocketAddr,
    method: &str,
    path: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> Result<HubHttp, String> {
    let mut stream = TcpStream::connect_timeout(proxy, Duration::from_secs(5))
        .map_err(|error| error.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(20))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(20))).ok();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {proxy}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(content_type) = content_type {
        head.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .map_err(|error| error.to_string())?;
    stream.write_all(body).map_err(|error| error.to_string())?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|error| error.to_string())?;
    let text = String::from_utf8_lossy(&raw);
    let (status_line, rest) = text.split_once("\r\n").unwrap_or((text.as_ref(), ""));
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(502);
    let body = rest
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("")
        .to_string();
    Ok(HubHttp { status, body })
}

pub fn write_proxy<W: Write>(
    client: &mut W,
    method: &str,
    path_and_query: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> std::io::Result<()> {
    let (upstream, token) = {
        let guard = state().lock().unwrap_or_else(|error| error.into_inner());
        let Some(running) = guard.running.as_ref() else {
            return write_status(client, 503, "hub down");
        };
        (running.hub, running.token.clone())
    };
    forward(
        client,
        &upstream,
        &token,
        method,
        path_and_query,
        content_type,
        body,
    )
}

fn remote_hubs() -> &'static Mutex<HashMap<String, RunningHub>> {
    static REMOTE: OnceLock<Mutex<HashMap<String, RunningHub>>> = OnceLock::new();
    REMOTE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn forget_remote_hub(alias: &str) {
    let Some(mut running) = remote_hubs()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(alias)
    else {
        return;
    };
    let _ = running.child.kill();
}

fn ensure_remote_hub(alias: &str) -> Result<SocketAddr, String> {
    let target = crate::device::ssh_target(alias)?;
    let mut guard = remote_hubs().lock().map_err(|error| error.to_string())?;
    if let Some(running) = guard.get_mut(alias) {
        if running.child.try_wait().ok().flatten().is_none() {
            return Ok(running.proxy);
        }
    }
    guard.remove(alias);
    let running = start_remote_hub(&target)?;
    let proxy = running.proxy;
    guard.insert(alias.to_string(), running);
    Ok(proxy)
}

fn start_remote_hub(target: &str) -> Result<RunningHub, String> {
    let forward_listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let port = forward_listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    drop(forward_listener);
    let script = format!(
        r#"set -e
export PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
command -v node >/dev/null 2>&1 || {{ echo device.noNode >&2; exit 1; }}
command -v npm >/dev/null 2>&1 || {{ echo device.noNode >&2; exit 1; }}
PREFIX="$HOME/.multara/device-hub/{HUB_VERSION}"
ENTRY="$PREFIX/node_modules/expo-device-hub/dist/server/cli.mjs"
if [ ! -f "$ENTRY" ]; then
  mkdir -p "$PREFIX"
  npm install --prefix "$PREFIX" --no-fund --no-audit "{HUB_PACKAGE}@{HUB_VERSION}"
fi
mkdir -p "$HOME/.multara/device-hub-state"
export EXPO_DEVICE_HUB_STATE_DIR="$HOME/.multara/device-hub-state"
exec node "$ENTRY" --port {port} --host 127.0.0.1 --require-token --hide-sidebar --hide-boot-device
"#
    );
    let mut child = Command::new("ssh")
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=12",
            "-o",
            "ExitOnForwardFailure=yes",
            "-L",
            &format!("127.0.0.1:{port}:127.0.0.1:{port}"),
            target,
            "bash",
            "-lc",
            &script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::channel();
    let log = std::sync::Arc::new(Mutex::new(String::new()));
    if let Some(stdout) = stdout {
        watch_output(stdout, tx.clone(), log.clone());
    }
    if let Some(stderr) = stderr {
        watch_output(stderr, tx, log.clone());
    }
    let started = Instant::now();
    let token = loop {
        if started.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            return Err(format!(
                "device.hubStart\n{}",
                tail(&log.lock().unwrap_or_else(|e| e.into_inner()))
            ));
        }
        if child.try_wait().ok().flatten().is_some() {
            return Err(format!(
                "device.hubStart\n{}",
                tail(&log.lock().unwrap_or_else(|e| e.into_inner()))
            ));
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(token) => break token,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(format!(
                    "device.hubStart\n{}",
                    tail(&log.lock().unwrap_or_else(|e| e.into_inner()))
                ));
            }
        }
    };
    let hub = SocketAddr::from(([127, 0, 0, 1], port));
    wait_ready(hub, &token, &mut child, &log)?;
    let proxy_listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let proxy = proxy_listener
        .local_addr()
        .map_err(|error| error.to_string())?;
    let token_for_proxy = token.clone();
    std::thread::spawn(move || serve_proxy(proxy_listener, hub, token_for_proxy));
    Ok(RunningHub {
        child,
        token,
        hub,
        proxy,
    })
}

fn ensure_hub() -> Result<SocketAddr, String> {
    let mut guard = state().lock().map_err(|error| error.to_string())?;
    if let Some(running) = guard.running.as_mut() {
        if running.child.try_wait().ok().flatten().is_none() {
            return Ok(running.proxy);
        }
    }
    guard.running = None;
    let running = start_hub()?;
    let proxy = running.proxy;
    guard.running = Some(running);
    Ok(proxy)
}

fn start_hub() -> Result<RunningHub, String> {
    let node = find_node().ok_or_else(|| "device.noNode".to_string())?;
    let entry = install_hub(&node)?;
    let hub_listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let hub_port = hub_listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    drop(hub_listener);
    let proxy_listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let proxy = proxy_listener
        .local_addr()
        .map_err(|error| error.to_string())?;
    let state_dir = support_dir().join("device-hub-state");
    std::fs::create_dir_all(&state_dir).map_err(|error| error.to_string())?;

    let mut command = crate::process::command(&node);
    if cfg!(windows) {
        let preload = format!(
            "data:text/javascript,{}",
            urlencoding_minimal(WINDOWS_EMULATOR_PRELOAD)
        );
        command.arg("--import").arg(preload);
    }
    command.arg(&entry);
    command.args([
        "--port",
        &hub_port.to_string(),
        "--host",
        "127.0.0.1",
        "--require-token",
        "--hide-sidebar",
        "--hide-boot-device",
    ]);
    if !cfg!(target_os = "macos") {
        command.args(["--platform", "android"]);
    }
    command
        .env("EXPO_DEVICE_HUB_STATE_DIR", &state_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_sdk_env(&mut command);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::channel();
    let log = std::sync::Arc::new(Mutex::new(String::new()));
    if let Some(stdout) = stdout {
        watch_output(stdout, tx.clone(), log.clone());
    }
    if let Some(stderr) = stderr {
        watch_output(stderr, tx, log.clone());
    }
    let started = Instant::now();
    let token = loop {
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            return Err(format!(
                "device.hubStart\n{}",
                tail(&log.lock().unwrap_or_else(|e| e.into_inner()))
            ));
        }
        if child.try_wait().ok().flatten().is_some() {
            return Err(format!(
                "device.hubStart\n{}",
                tail(&log.lock().unwrap_or_else(|e| e.into_inner()))
            ));
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(token) => break token,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(format!(
                    "device.hubStart\n{}",
                    tail(&log.lock().unwrap_or_else(|e| e.into_inner()))
                ));
            }
        }
    };
    let hub = SocketAddr::from(([127, 0, 0, 1], hub_port));
    wait_ready(hub, &token, &mut child, &log)?;
    let token_for_proxy = token.clone();
    std::thread::spawn(move || serve_proxy(proxy_listener, hub, token_for_proxy));
    Ok(RunningHub {
        child,
        token,
        hub,
        proxy,
    })
}

fn serve_proxy(listener: TcpListener, hub: SocketAddr, token: String) {
    for client in listener.incoming() {
        let Ok(client) = client else { continue };
        let token = token.clone();
        std::thread::spawn(move || {
            let _ = serve_one(client, hub, &token);
        });
    }
}

fn tunnel_websocket(
    mut client: TcpStream,
    hub: SocketAddr,
    token: &str,
    target: &str,
    headers: &str,
) -> std::io::Result<()> {
    let mut upstream = TcpStream::connect_timeout(&hub, Duration::from_secs(5))?;
    let request = format!(
        "GET {target} HTTP/1.1\r\nHost: {hub}\r\nAuthorization: Bearer {token}\r\n{headers}\r\n"
    );
    upstream.write_all(request.as_bytes())?;
    upstream.flush()?;
    client.set_read_timeout(None)?;
    client.set_write_timeout(None)?;
    upstream.set_read_timeout(None)?;
    upstream.set_write_timeout(None)?;
    let mut from_hub = upstream.try_clone()?;
    let mut to_client = client.try_clone()?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut from_hub, &mut to_client);
    });
    let _ = std::io::copy(&mut client, &mut upstream);
    Ok(())
}

fn serve_one(client: TcpStream, hub: SocketAddr, token: &str) -> std::io::Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(client.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    if method == "OPTIONS" {
        drop(reader);
        let mut writer = client;
        return write!(
            writer,
            "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: content-type\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }
    let mut content_type = None;
    let mut length = 0usize;
    let mut upgrade = false;
    let mut socket_headers = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("upgrade:")
            || lower.starts_with("connection:")
            || lower.starts_with("sec-websocket-")
        {
            if lower.starts_with("upgrade:") && lower.contains("websocket") {
                upgrade = true;
            }
            socket_headers.push_str(&line);
        } else if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        } else if let Some(value) = line.trim_end().strip_prefix("Content-Type:") {
            content_type = Some(value.trim().to_string());
        } else if let Some(value) = line.trim_end().strip_prefix("content-type:") {
            content_type = Some(value.trim().to_string());
        }
    }
    if upgrade {
        drop(reader);
        return tunnel_websocket(client, hub, token, &target, &socket_headers);
    }
    let mut body = vec![0; length.min(1024 * 1024)];
    reader.read_exact(&mut body)?;
    drop(reader);
    let mut writer = client;
    writer.set_read_timeout(None)?;
    writer.set_write_timeout(None)?;
    forward(
        &mut writer,
        &hub,
        token,
        &method,
        &target,
        content_type.as_deref(),
        &body,
    )
}

fn forward<W: Write>(
    client: &mut W,
    hub: &SocketAddr,
    token: &str,
    method: &str,
    path_and_query: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> std::io::Result<()> {
    let mut upstream = TcpStream::connect_timeout(hub, Duration::from_secs(5))?;
    upstream.set_read_timeout(None)?;
    upstream.set_write_timeout(None)?;
    let path = if path_and_query.starts_with('/') {
        path_and_query
    } else {
        "/"
    };
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {hub}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(content_type) = content_type {
        if !content_type.is_empty() {
            head.push_str("Content-Type: ");
            head.push_str(content_type);
            head.push_str("\r\n");
        }
    }
    head.push_str("\r\n");
    upstream.write_all(head.as_bytes())?;
    upstream.write_all(body)?;
    upstream.flush()?;
    let mut reader = std::io::BufReader::new(upstream);
    let mut status = String::new();
    reader.read_line(&mut status)?;
    client.write_all(status.as_bytes())?;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            client.write_all(b"Access-Control-Allow-Origin: *\r\n\r\n")?;
            break;
        }
        client.write_all(line.as_bytes())?;
    }
    std::io::copy(&mut reader, client)?;
    client.flush()
}

fn write_status<W: Write>(client: &mut W, status: u16, text: &str) -> std::io::Result<()> {
    let body = text.as_bytes();
    write!(
        client,
        "HTTP/1.1 {status} ERROR\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    client.write_all(body)?;
    client.flush()
}

fn wait_ready(
    hub: SocketAddr,
    token: &str,
    child: &mut Child,
    log: &std::sync::Mutex<String>,
) -> Result<(), String> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(45) {
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
        if readyz(hub, token) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = child.kill();
    Err(format!(
        "device.hubStart\n{}",
        tail(&log.lock().unwrap_or_else(|error| error.into_inner()))
    ))
}

fn readyz(hub: SocketAddr, token: &str) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&hub, Duration::from_secs(1)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let request = format!(
        "GET /readyz HTTP/1.1\r\nHost: {hub}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0; 64];
    let Ok(n) = stream.read(&mut buf) else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..n]);
    head.contains(" 200 ")
}

fn watch_output(
    stream: impl Read + Send + 'static,
    token_tx: mpsc::Sender<String>,
    log: std::sync::Arc<Mutex<String>>,
) {
    std::thread::spawn(move || {
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if let Some(token) = token_in(&line) {
                let _ = token_tx.send(token.to_string());
            }
            if let Ok(mut log) = log.lock() {
                if log.len() > 6000 {
                    log.drain(..3000);
                }
                log.push_str(&line);
                log.push('\n');
            }
        }
    });
}

fn install_hub(node: &Path) -> Result<PathBuf, String> {
    let prefix = support_dir()
        .join("device-tools")
        .join(HUB_PACKAGE)
        .join(HUB_VERSION);
    let entry = prefix
        .join("node_modules")
        .join(HUB_PACKAGE)
        .join("dist/server/cli.mjs");
    let sentinel = prefix.join(".install-complete");
    if entry.is_file() && std::fs::read_to_string(&sentinel).ok().as_deref() == Some(HUB_VERSION) {
        return Ok(entry);
    }
    if prefix.exists() {
        let _ = std::fs::remove_dir_all(&prefix);
    }
    if let Some(parent) = prefix.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut command = if let Some(npm) = npm_cli(node) {
        let mut command = crate::process::command(node);
        command.arg(npm);
        command
    } else {
        crate::process::command(if cfg!(windows) { "npm.cmd" } else { "npm" })
    };
    command.args([
        "install",
        "--prefix",
        &prefix.to_string_lossy(),
        "--no-fund",
        "--no-audit",
        &format!("{HUB_PACKAGE}@{HUB_VERSION}"),
    ]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() || !entry.is_file() {
        let mut text = String::from_utf8_lossy(&output.stderr).to_string();
        text.push_str(&String::from_utf8_lossy(&output.stdout));
        return Err(format!("device.hubInstall\n{}", tail(&text)));
    }
    std::fs::write(&sentinel, HUB_VERSION).map_err(|error| error.to_string())?;
    Ok(entry)
}

fn apply_sdk_env(command: &mut Command) {
    let mut prefixes = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(root) = sdk_root() {
        command.env("ANDROID_SDK_ROOT", &root);
        command.env("ANDROID_HOME", &root);
        prefixes.push(root.join("platform-tools"));
        prefixes.push(root.join("emulator"));
        prefixes.push(root.join("cmdline-tools/latest/bin"));
    }
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    for dir in prefixes.into_iter().rev() {
        let mut next = dir.into_os_string();
        next.push(if cfg!(windows) { ";" } else { ":" });
        next.push(&path);
        path = next;
    }
    command.env("PATH", path);
}

fn sdk_root() -> Option<PathBuf> {
    for key in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if path.join("platform-tools").is_dir() {
                return Some(path);
            }
        }
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let home = PathBuf::from(home);
    [home.join("Library/Android/sdk"), home.join("Android/Sdk")]
        .into_iter()
        .find(|path| path.join("platform-tools").is_dir())
}

fn find_node() -> Option<PathBuf> {
    if let Some(path) = which_node() {
        return Some(path);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let home = PathBuf::from(home);
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        for entry in entries.flatten() {
            let node = entry.path().join("bin/node");
            if node.is_file() {
                found.push(node);
            }
        }
    }
    found.sort();
    found.pop().or_else(|| {
        let fnm = home.join(".local/share/fnm/aliases/default/bin/node");
        fnm.is_file().then_some(fnm)
    })
}

fn which_node() -> Option<PathBuf> {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    let extra = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(extra.into_iter().map(PathBuf::from))
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
        .or_else(|| {
            if !cfg!(windows) {
                return None;
            }
            let program = std::env::var_os("ProgramFiles")?;
            let node = PathBuf::from(program).join("nodejs/node.exe");
            node.is_file().then_some(node)
        })
}

fn npm_cli(node: &Path) -> Option<PathBuf> {
    let parent = node.parent()?;
    let beside = parent.join("node_modules/npm/bin/npm-cli.js");
    if beside.is_file() {
        return Some(beside);
    }
    let lib = parent.parent()?.join("lib/node_modules/npm/bin/npm-cli.js");
    lib.is_file().then_some(lib)
}

pub(crate) fn ax_settings_bin() -> Option<PathBuf> {
    let path = support_dir()
        .join("device-tools")
        .join(HUB_PACKAGE)
        .join(HUB_VERSION)
        .join("node_modules")
        .join(HUB_PACKAGE)
        .join("vendor/serve-sim/dist/simax/serve-sim-ax-settings");
    path.is_file().then_some(path)
}

fn support_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/com.multara.desktop")
    } else if cfg!(windows) {
        home.join("AppData/Roaming/com.multara.desktop")
    } else {
        home.join(".local/share/com.multara.desktop")
    }
}

fn token_in(line: &str) -> Option<&str> {
    let start = line.find("token=")? + "token=".len();
    let rest = &line[start..];
    let end = rest
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '~' | '-')))
        .unwrap_or(rest.len());
    let token = &rest[..end];
    (!token.is_empty()).then_some(token)
}

fn tail(text: &str) -> String {
    let lines: Vec<_> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(8);
    lines[start..].join("\n")
}

fn urlencoding_minimal(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::token_in;

    #[test]
    fn reads_the_hub_session_token() {
        assert_eq!(
            token_in("Device hub ready http://127.0.0.1:9741/?token=abc.DEF_01~"),
            Some("abc.DEF_01~")
        );
        assert_eq!(token_in("no session yet"), None);
    }
}

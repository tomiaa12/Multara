//! 每个扩展一个本机端口，页面只从扩展目录里取文件。
//! 远程网关把 `/ext/<id>/<token>/...` 转到这里，并且只放行声明了 remote 的入口。

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    sync::Mutex,
    time::Duration,
};

use serde_json::{json, Value};

use crate::ui_host::{self, HostRequest, HostResponse, HostedSite};

static SITES: Mutex<Option<HashMap<String, HostedSite>>> = Mutex::new(None);

fn sites() -> std::sync::MutexGuard<'static, Option<HashMap<String, HostedSite>>> {
    SITES.lock().unwrap_or_else(|poison| poison.into_inner())
}

pub fn stop(id: &str) {
    if let Some(map) = sites().as_mut() {
        if let Some(site) = map.remove(id) {
            site.stop();
        }
    }
}

pub fn stop_all() {
    if let Some(map) = sites().as_mut() {
        for (_, site) in map.drain() {
            site.stop();
        }
    }
}

struct Live {
    port: u16,
    token: String,
}

fn live(id: &str) -> Option<Live> {
    sites().as_ref().and_then(|map| {
        map.get(id).map(|site| Live {
            port: site.port,
            token: site.token.clone(),
        })
    })
}

pub fn ensure(db: &rusqlite::Connection, id: &str) -> Result<String, String> {
    let loaded = super::find(db, id)?;
    if !loaded.active() {
        return Err(tr!("扩展 {id} 未启用或清单有问题", id = id));
    }
    if let Some(site) = live(id) {
        return Ok(format!("http://127.0.0.1:{}/{}/", site.port, site.token));
    }
    let hosts = loaded
        .manifest
        .as_ref()
        .map(|manifest| manifest.net_hosts())
        .unwrap_or_default();
    let connect = hosts
        .iter()
        .map(|host| {
            if host.contains("://") {
                host.clone()
            } else {
                format!("https://{host}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self' {connect}; frame-ancestors {ancestors}; base-uri 'none'; form-action 'none'",
        ancestors = ui_host::frame_ancestors()
    );
    let root = loaded.dir();
    let ext_id = id.to_string();
    let site = ui_host::start(
        csp,
        None,
        std::sync::Arc::new(move |request| handle(&ext_id, &root, request)),
    )?;
    let url = site.url();
    sites()
        .get_or_insert_with(HashMap::new)
        .insert(id.to_string(), site);
    Ok(url)
}

fn handle(ext_id: &str, root: &Path, request: HostRequest) -> HostResponse {
    if let Some(endpoint) = request.path.strip_prefix("/__multara/") {
        return bridge(ext_id, endpoint, &request);
    }
    if request.method != "GET" && request.method != "HEAD" {
        return HostResponse::Status(405);
    }
    match ui_host::resolve_path(root, &request.path, "index.html") {
        Some(file) => HostResponse::File(file),
        None => HostResponse::Status(404),
    }
}

fn bridge(ext_id: &str, endpoint: &str, request: &HostRequest) -> HostResponse {
    if let Some(key) = endpoint.strip_prefix("storage/") {
        let Some(dir) = super::data_dir(ext_id).map(|dir| dir.join("storage")) else {
            return HostResponse::Status(500);
        };
        let _ = std::fs::create_dir_all(&dir);
        return crate::canvas_bridge::storage(&dir, key, request);
    }
    let Some(cap) = endpoint.strip_prefix("cap/") else {
        return HostResponse::Status(404);
    };
    if request.method != "POST" {
        return HostResponse::Status(405);
    }
    let args: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
    let Ok(db) = super::open_db() else {
        return HostResponse::Json(500, json!({ "ok": false, "error": "db" }));
    };
    let loaded = match super::find(&db, ext_id) {
        Ok(loaded) if loaded.active() => loaded,
        _ => return HostResponse::Json(404, json!({ "ok": false })),
    };
    match super::caps::invoke(&db, &loaded, cap, &args) {
        Ok(value) => HostResponse::Json(200, json!({ "ok": true, "result": value })),
        Err(error) => HostResponse::Json(403, json!({ "ok": false, "error": error })),
    }
}

/// 某个槽位上当前启用的视图。远程端要用 `remotePath`，不能直接打开 127.0.0.1。
pub fn views(db: &rusqlite::Connection, location: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for loaded in super::active(db) {
        let Some(manifest) = loaded.manifest.as_ref() else {
            continue;
        };
        for view in &manifest.contributes.views {
            if view.location != location || !loaded.item_enabled(&format!("view:{}", view.id)) {
                continue;
            }
            let url = ensure(db, &loaded.row.id)?;
            let site = live(&loaded.row.id);
            let entry = view.entry.trim_start_matches('/');
            out.push(json!({
                "extId": loaded.row.id,
                "viewId": view.id,
                "title": if view.title.is_empty() { view.id.clone() } else { view.title.clone() },
                "location": view.location,
                "remote": view.remote,
                "url": format!("{url}{entry}"),
                "entry": entry,
                "token": site.as_ref().map(|site| site.token.clone()),
                "remotePath": site.as_ref().map(|site| format!("/ext/{}/{}/{entry}", loaded.row.id, site.token)),
            }));
        }
    }
    Ok(out)
}

/// `/ext/<id>/<token>/...` → 本机扩展站点。token 不对，或入口没有 `remote: true`，返回 None。
pub fn remote_target(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("/ext/")?;
    let mut parts = rest.splitn(3, '/');
    let id = parts.next()?;
    let token = parts.next()?;
    let tail = parts.next().unwrap_or("");
    let site = live(id)?;
    if site.token != token {
        return None;
    }
    if !tail.is_empty() && !tail.starts_with("__multara/") && !remote_entry(id, tail) {
        return None;
    }
    if tail.starts_with("__multara/") && !any_remote(id) {
        return None;
    }
    let local = format!("/{tail}");
    Some((
        format!("127.0.0.1:{}", site.port),
        format!("/{token}{local}"),
    ))
}

fn remote_entry(id: &str, tail: &str) -> bool {
    let Ok(db) = super::open_db() else {
        return false;
    };
    let Ok(loaded) = super::find(&db, id) else {
        return false;
    };
    let Some(manifest) = loaded.manifest.as_ref() else {
        return false;
    };
    manifest
        .contributes
        .views
        .iter()
        .any(|view| view.remote && tail == view.entry.trim_start_matches('/'))
        || manifest
            .contributes
            .chat_renderers
            .iter()
            .any(|renderer| renderer.remote && tail == renderer.entry.trim_start_matches('/'))
        || tail.is_empty()
}

fn any_remote(id: &str) -> bool {
    let Ok(db) = super::open_db() else {
        return false;
    };
    let Ok(loaded) = super::find(&db, id) else {
        return false;
    };
    loaded.manifest.as_ref().is_some_and(|manifest| {
        manifest.contributes.views.iter().any(|view| view.remote)
            || manifest
                .contributes
                .chat_renderers
                .iter()
                .any(|item| item.remote)
    })
}

const MAX_PROXY_BYTES: usize = 2 * 1024 * 1024;

/// 把远程请求转到扩展站点，返回状态码、Content-Type 和正文。
pub fn proxy(method: &str, path: &str, body: &[u8]) -> Option<(u16, String, Vec<u8>)> {
    let (addr, upstream) = remote_target(path)?;
    let socket: std::net::SocketAddr = addr.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(3)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(8))).ok();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n",
        path = upstream,
        len = body.len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    if !body.is_empty() {
        stream.write_all(body).ok()?;
    }
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        if raw.len() > MAX_PROXY_BYTES {
            break;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
        }
    }
    let text_end = raw.windows(4).position(|window| window == b"\r\n\r\n")?;
    let header = String::from_utf8_lossy(&raw[..text_end]);
    let mut lines = header.lines();
    let status = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let mut content_type = "application/octet-stream".to_string();
    for line in lines {
        if let Some(value) = line.split_once(':') {
            if value.0.eq_ignore_ascii_case("content-type") {
                content_type = value.1.trim().to_string();
            }
        }
    }
    Some((status, content_type, raw[text_end + 4..].to_vec()))
}

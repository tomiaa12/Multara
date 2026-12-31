//! `multara browser` 对内置浏览器页面的直接操作。

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde_json::{json, Value};
use tauri::{AppHandle, LogicalSize, Manager};
use url::Url;
use uuid::Uuid;

use super::{browser_log, emit_navigated, eval_string, slots, validate_http_url, webview_label};
use crate::{ctl::RunCtx, surface_ctl, surface_ctl::SurfaceCtlError};

pub(super) const INIT_SCRIPT: &str = include_str!("automation_init.js");
const PAGE_SCRIPT: &str = include_str!("automation.js");
const MAX_UPLOAD: u64 = 20 * 1024 * 1024;
const MAX_SHOT_HEIGHT: f64 = 8000.0;

type Result<T> = std::result::Result<T, SurfaceCtlError>;

fn invalid(message: impl Into<String>) -> SurfaceCtlError {
    SurfaceCtlError::new("surface.invalid_args", message)
}

fn failed(message: impl Into<String>) -> SurfaceCtlError {
    SurfaceCtlError::new("browser.failed", message)
}

fn text(args: &Value, key: &str) -> Option<String> {
    match args.get(key)? {
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn required(args: &Value, key: &str, flag: &str) -> Result<String> {
    text(args, key).ok_or_else(|| invalid(format!("missing --{flag}")))
}

fn number(args: &Value, key: &str) -> Option<f64> {
    args.get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
}

fn flag(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn timeout(args: &Value, default_ms: u64) -> Duration {
    let ms = number(args, "timeoutMs").map_or(default_ms, |v| v.max(100.0) as u64);
    Duration::from_millis(ms.min(120_000))
}

fn last_tabs() -> std::sync::MutexGuard<'static, HashMap<String, String>> {
    static LAST: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

pub(super) fn apply_dialog_policy(webview: &tauri::Webview, label: &str) {
    let policy = slots().get(label).and_then(|slot| slot.dialog.clone());
    if let Some(policy) = policy {
        let _ = webview.eval(format!(
            "if (window.__multaraDialogs) window.__multaraDialogs.policy = {policy};"
        ));
    }
}

/// 智能体操作的标签里，新窗口链接留在当前标签打开。
pub(super) fn follow_new_window(app: &AppHandle, label: &str, url: &Url) -> bool {
    let driven = slots().get(label).is_some_and(|slot| slot.dialog.is_some());
    if !driven || !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(webview) = app.get_webview(label) else {
        return false;
    };
    browser_log(label, &format!("新窗口在当前标签打开 {url}"));
    let url = url.clone();
    thread::spawn(move || {
        let _ = webview.navigate(url);
    });
    true
}

struct Tab {
    id: String,
    label: String,
    webview: tauri::Webview,
}

fn ui(app: &AppHandle, ctx: &RunCtx, method: &str, args: Value) -> Result<Value> {
    let reply = surface_ctl::dispatch(app, ctx, method, &args)?;
    Ok(reply.get("value").cloned().unwrap_or(Value::Null))
}

fn list_tabs(app: &AppHandle, ctx: &RunCtx) -> Result<Vec<Value>> {
    let value = ui(app, ctx, "browser-tabs", json!({}))?;
    Ok(value
        .get("tabs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

fn tab_id(tab: &Value) -> String {
    tab.get("tabId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn pick_tab(ctx: &RunCtx, tabs: &[Value], wanted: Option<String>) -> Result<String> {
    if let Some(wanted) = wanted {
        return tabs
            .iter()
            .map(tab_id)
            .find(|id| *id == wanted)
            .ok_or_else(|| invalid(format!("tab {wanted} not found")));
    }
    let last = last_tabs().get(&ctx.session_id).cloned();
    let active = tabs
        .iter()
        .find(|tab| tab.get("active").and_then(Value::as_bool) == Some(true))
        .map(tab_id);
    let remembered = last.filter(|id| tabs.iter().any(|tab| tab_id(tab) == *id));
    active
        .or(remembered)
        .or_else(|| tabs.last().map(tab_id))
        .ok_or_else(|| {
            SurfaceCtlError::new(
                "surface.not_open",
                "no browser tab is open; run `multara browser open --url <url>` first",
            )
        })
}

fn wait_webview(app: &AppHandle, id: &str, limit: Duration) -> Option<Tab> {
    let label = webview_label(id).ok()?;
    let start = Instant::now();
    loop {
        if let Some(webview) = app.get_webview(&label) {
            return Some(Tab {
                id: id.to_string(),
                label,
                webview,
            });
        }
        if start.elapsed() >= limit {
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn drive(tab: &Tab) {
    let restore = {
        let mut map = slots();
        let slot = map.entry(tab.label.clone()).or_default();
        if slot.dialog.is_none() {
            slot.dialog = Some(json!({ "accept": true }));
        }
        if slot.visible {
            None
        } else {
            slot.viewport
                .or(slot.bounds.map(|(_, _, w, h)| (w, h)))
                .or(Some((1024.0, 768.0)))
        }
    };
    if let Some((w, h)) = restore {
        let _ = tab
            .webview
            .set_size(LogicalSize::new(w.max(1.0), h.max(1.0)));
    }
    apply_dialog_policy(&tab.webview, &tab.label);
}

fn target(app: &AppHandle, ctx: &RunCtx, args: &Value) -> Result<Tab> {
    let tabs = list_tabs(app, ctx)?;
    let id = pick_tab(ctx, &tabs, text(args, "tabId"))?;
    let tab = match wait_webview(app, &id, Duration::ZERO) {
        Some(tab) => tab,
        None => {
            ui(app, ctx, "browser-tab-select", json!({ "tabId": id }))?;
            wait_webview(app, &id, Duration::from_secs(5)).ok_or_else(|| {
                SurfaceCtlError::new("surface.not_open", "this browser tab has no page loaded")
            })?
        }
    };
    last_tabs().insert(ctx.session_id.clone(), id);
    drive(&tab);
    Ok(tab)
}

fn eval_json(tab: &Tab, script: &str) -> Result<Value> {
    let raw = eval_string(&tab.webview, script).map_err(failed)?;
    serde_json::from_str(&raw).map_err(|_| failed(format!("unexpected page result: {raw}")))
}

fn ensure_page(tab: &Tab) -> Result<()> {
    let policy = slots()
        .get(&tab.label)
        .and_then(|slot| slot.dialog.clone())
        .unwrap_or(Value::Null);
    let script = format!(
        "{INIT_SCRIPT}\n{PAGE_SCRIPT}\nif (window.__multaraDialogs) window.__multaraDialogs.policy = {policy};\n'ok'"
    );
    let start = Instant::now();
    loop {
        let ready = eval_string(&tab.webview, "window.__multaraBrowser ? '1' : '0'")
            .is_ok_and(|value| value == "1");
        let inject = if ready {
            format!("if (window.__multaraDialogs) window.__multaraDialogs.policy = {policy}; 'ok'")
        } else {
            script.clone()
        };
        if eval_string(&tab.webview, &inject).is_ok_and(|raw| raw == "ok") {
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(3) {
            return Err(failed("the page is not ready for automation"));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn run_job(tab: &Tab, starter: impl Fn(&str) -> String, limit: Duration) -> Result<Option<Value>> {
    let id = Uuid::new_v4().simple().to_string();
    let started = eval_string(&tab.webview, &starter(&id)).map_err(failed)?;
    if started != id {
        return Err(failed("could not run the script on this page"));
    }
    let poll = format!(
        "window.__multaraBrowser ? window.__multaraBrowser.poll('{id}') : '{{\"missing\":true}}'"
    );
    let start = Instant::now();
    let mut delay = 5;
    loop {
        let state = eval_json(tab, &poll)?;
        if state.get("missing").and_then(Value::as_bool) == Some(true) {
            return Ok(None);
        }
        if state.get("done").and_then(Value::as_bool) == Some(true) {
            if state.get("ok").and_then(Value::as_bool) == Some(true) {
                return Ok(Some(state.get("value").cloned().unwrap_or(Value::Null)));
            }
            let name = state.get("name").and_then(Value::as_str).unwrap_or("Error");
            let error = state
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("failed");
            return Err(failed(if name == "Error" {
                error.to_string()
            } else {
                format!("{name}: {error}")
            }));
        }
        if start.elapsed() >= limit {
            return Err(failed(format!("timed out after {}ms", limit.as_millis())));
        }
        thread::sleep(Duration::from_millis(delay));
        delay = (delay * 2).min(100);
    }
}

fn call_with(tab: &Tab, method: &str, args: &Value, limit: Duration) -> Result<Value> {
    ensure_page(tab)?;
    let result = run_job(
        tab,
        |id| format!("window.__multaraBrowser.call('{id}', '{method}', {args})"),
        limit,
    )?;
    match result {
        Some(value) => Ok(value),
        None if matches!(method, "click" | "pressKey" | "drag" | "type" | "fill") => {
            wait_loaded(tab, Duration::from_secs(10), false);
            Ok(json!({ "navigated": true }))
        }
        None => Err(failed("the page navigated while the command was running")),
    }
}

fn call(tab: &Tab, method: &str, args: &Value) -> Result<Value> {
    call_with(tab, method, args, timeout(args, 30_000))
}

fn page_info(tab: &Tab) -> Value {
    let script = "JSON.stringify({url: location.href, title: document.title, readyState: document.readyState})";
    let mut info = eval_json(tab, script).unwrap_or_else(|_| json!({}));
    if !info.is_object() {
        info = json!({});
    }
    info["tabId"] = json!(tab.id);
    info
}

fn loading(tab: &Tab) -> bool {
    slots().get(&tab.label).is_some_and(|slot| slot.loading)
}

fn wait_loaded(tab: &Tab, limit: Duration, expect_change: bool) -> bool {
    let start = Instant::now();
    if expect_change {
        thread::sleep(Duration::from_millis(150));
        while start.elapsed() < Duration::from_millis(1500) && !document_changed(tab) {
            thread::sleep(Duration::from_millis(50));
        }
        let _ = eval_string(&tab.webview, "delete window.__multaraStale; 'ok'");
    }
    loop {
        let ready = eval_string(
            &tab.webview,
            "document.readyState === 'complete' && location.href !== 'about:blank' ? '1' : '0'",
        )
        .is_ok_and(|value| value == "1");
        if ready && (!loading(tab) || start.elapsed() > Duration::from_secs(8)) {
            return true;
        }
        if start.elapsed() >= limit {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn settle(tab: &Tab, args: &Value) -> Value {
    let commit = text(args, "waitUntil").as_deref() == Some("commit");
    let loaded = if commit {
        let _ = tab.webview.eval("delete window.__multaraStale");
        false
    } else {
        wait_loaded(tab, timeout(args, 30_000), true)
    };
    apply_dialog_policy(&tab.webview, &tab.label);
    let mut info = page_info(tab);
    if !commit {
        info["loaded"] = json!(loaded);
    }
    info
}

fn open_tab(app: &AppHandle, ctx: &RunCtx, url: &str, existing: Option<&str>) -> Result<Tab> {
    let value = ui(
        app,
        ctx,
        "browser-tab-open",
        json!({ "url": url, "tabId": existing }),
    )?;
    let id = tab_id(&value);
    let tab = wait_webview(app, &id, Duration::from_secs(10))
        .ok_or_else(|| failed("the browser tab did not appear"))?;
    last_tabs().insert(ctx.session_id.clone(), id);
    drive(&tab);
    Ok(tab)
}

fn navigate(app: &AppHandle, tab: &Tab, url: Url) -> Result<()> {
    let href = url.to_string();
    mark_document(tab);
    emit_navigated(app, &tab.id, &tab.label, &href);
    tab.webview
        .navigate(url)
        .map_err(|error| failed(error.to_string()))
}

fn mark_document(tab: &Tab) {
    let _ = eval_string(&tab.webview, "window.__multaraStale = location.href; 'ok'");
}

fn document_changed(tab: &Tab) -> bool {
    eval_string(
        &tab.webview,
        "window.__multaraStale === location.href ? '0' : '1'",
    )
    .is_ok_and(|value| value == "1")
}

fn with_tab(tab: &Tab, value: Value) -> Value {
    match value {
        Value::Object(mut map) => {
            map.insert("tabId".into(), json!(tab.id));
            Value::Object(map)
        }
        other => json!({ "tabId": tab.id, "result": other }),
    }
}

fn eval_code(tab: &Tab, code: &str, limit: Duration, expression_first: bool) -> Result<Value> {
    ensure_page(tab)?;
    let body = format!("async () => {{\n{code}\n}}");
    let expression = format!("async () => (\n{code}\n)");
    let mut chosen = body.clone();
    if expression_first {
        let probe = format!("(function(){{ return typeof ({expression}); }})()");
        if eval_string(&tab.webview, &probe).is_ok_and(|v| v == "function") {
            chosen = expression;
        }
    }
    let probe = format!("typeof ({chosen})");
    if !eval_string(&tab.webview, &probe).is_ok_and(|v| v == "function") {
        return Err(invalid("the JavaScript code has a syntax error"));
    }
    run_job(
        tab,
        |id| format!("window.__multaraBrowser.start('{id}', {chosen})"),
        limit,
    )?
    .ok_or_else(|| failed("the page navigated while the script was running"))
}

fn wait_for(tab: &Tab, args: &Value) -> Result<Value> {
    let kind = text(args, "kind").unwrap_or_else(|| {
        ["selector", "ref", "url", "text"]
            .into_iter()
            .find(|key| text(args, key).is_some())
            .unwrap_or("network_idle")
            .replace('_', "-")
    });
    let kind = kind.replace('_', "-");
    let page_kind = match kind.as_str() {
        "selector" | "ref" | "url" | "text" => {
            required(args, &kind, &kind)?;
            kind.as_str()
        }
        "network-idle" => "network_idle",
        other => return Err(invalid(format!("unknown wait kind: {other}"))),
    };
    let mut probe = args.clone();
    probe["kind"] = json!(page_kind);
    let limit = timeout(args, 15_000);
    let start = Instant::now();
    loop {
        match call_with(tab, "check", &probe, Duration::from_secs(5)) {
            Ok(value) if value.get("ok").and_then(Value::as_bool) == Some(true) => {
                return Ok(json!({
                    "kind": kind,
                    "waitedMs": start.elapsed().as_millis() as u64,
                    "url": page_info(tab)["url"],
                }));
            }
            Err(error) if error.message.contains("is not a valid selector") => return Err(error),
            _ => {}
        }
        if start.elapsed() >= limit {
            return Err(failed(format!(
                "wait {kind} timed out after {}ms",
                limit.as_millis()
            )));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn mime_of(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xls" => "application/vnd.ms-excel",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "doc" => "application/msword",
        _ => "application/octet-stream",
    }
}

fn upload(tab: &Tab, args: &Value) -> Result<Value> {
    let mut paths: Vec<String> = args
        .get("files")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if let Some(path) = text(args, "path") {
        paths.push(path);
    }
    if paths.is_empty() {
        return Err(invalid("missing --path or --files"));
    }
    let mut total = 0;
    let mut files = Vec::new();
    for raw in paths {
        let path = PathBuf::from(&raw);
        if !path.is_absolute() {
            return Err(invalid(format!("upload path must be absolute: {raw}")));
        }
        let meta = std::fs::metadata(&path).map_err(|e| invalid(format!("{raw}: {e}")))?;
        if !meta.is_file() {
            return Err(invalid(format!("not a file: {raw}")));
        }
        total += meta.len();
        if total > MAX_UPLOAD {
            return Err(invalid("upload is larger than 20MB"));
        }
        let bytes = std::fs::read(&path).map_err(|e| failed(format!("{raw}: {e}")))?;
        files.push(json!({
            "name": path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
            "type": mime_of(&path),
            "base64": BASE64.encode(bytes),
        }));
    }
    let mut payload = args.clone();
    payload["files"] = Value::Array(files);
    call(tab, "upload", &payload)
}

fn set_viewport(tab: &Tab, args: &Value) -> Result<Value> {
    let reset = flag(args, "reset") == Some(true);
    let next = if reset {
        None
    } else {
        let w = number(args, "width").unwrap_or(390.0).clamp(100.0, 4000.0);
        let h = number(args, "height").unwrap_or(812.0).clamp(100.0, 4000.0);
        Some((w.round(), h.round()))
    };
    let size = {
        let mut map = slots();
        let slot = map.entry(tab.label.clone()).or_default();
        slot.viewport = next;
        super::viewport_size(next, slot.bounds.map(|(_, _, w, h)| (w, h)), slot.visible)
    };
    if let Some((w, h)) = size {
        tab.webview
            .set_size(LogicalSize::new(w, h))
            .map_err(|e| failed(e.to_string()))?;
    }
    let start = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(100));
        let view = call(tab, "viewport", &json!({}))?;
        let matched =
            size.is_none_or(|(w, _)| number(&view, "width").is_some_and(|v| (v - w).abs() < 2.0));
        if matched || start.elapsed() > Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(200));
            return Ok(json!({ "viewport": view, "reset": reset }));
        }
    }
}

fn capture(tab: &Tab) -> Result<Vec<u8>> {
    tauri::async_runtime::block_on(super::snapshot_webview_png(&tab.webview)).map_err(failed)
}

fn full_page(tab: &Tab) -> Result<(Vec<u8>, bool)> {
    let view = call(tab, "shotPrepare", &json!({}))?;
    let height = number(&view, "height").unwrap_or(0.0);
    let doc = number(&view, "documentHeight").unwrap_or(0.0);
    let result = (|| {
        if height < 1.0 || doc <= height + 1.0 {
            return Ok((capture(tab)?, false));
        }
        let total = doc.min(MAX_SHOT_HEIGHT);
        let mut y = 0.0;
        let mut first = true;
        while y < total {
            let at = call(tab, "shotScroll", &json!({ "y": y, "hideFixed": !first }))?;
            let actual = number(&at, "y").unwrap_or(y);
            thread::sleep(Duration::from_millis(120));
            let png = capture(tab)?;
            call(
                tab,
                "shotTile",
                &json!({ "png": BASE64.encode(&png), "y": actual, "total": total }),
            )?;
            first = false;
            if actual + height >= total - 1.0 || actual + 1.0 < y {
                break;
            }
            y = actual + height;
        }
        let encoded = call(tab, "shotFinish", &json!({}))?;
        let bytes = BASE64
            .decode(encoded.as_str().unwrap_or(""))
            .map_err(|e| failed(e.to_string()))?;
        if bytes.is_empty() {
            return Err(failed("empty screenshot"));
        }
        Ok((bytes, true))
    })();
    let _ = call(tab, "shotRestore", &json!({}));
    if result.is_err() {
        let _ = call(tab, "shotFinish", &json!({}));
        return Ok((capture(tab)?, false));
    }
    result
}

fn screenshot(app: &AppHandle, tab: &Tab, args: &Value) -> Result<Value> {
    let hidden = slots().get(&tab.label).is_some_and(|slot| !slot.visible);
    if hidden {
        let _ = tab.webview.show();
        thread::sleep(Duration::from_millis(200));
    }
    let shot = if flag(args, "viewport") == Some(true) {
        capture(tab).map(|png| (png, false))
    } else {
        full_page(tab)
    };
    if hidden && slots().get(&tab.label).is_some_and(|slot| !slot.visible) {
        let _ = tab.webview.hide();
    }
    let (png, full) = shot?;
    let path = match text(args, "out") {
        Some(out) => {
            let path = PathBuf::from(out);
            if !path.is_absolute() {
                return Err(invalid("--out must be an absolute path"));
            }
            path
        }
        None => {
            let dir = app
                .path()
                .app_cache_dir()
                .unwrap_or_else(|_| std::env::temp_dir())
                .join("browser-shots");
            std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
            prune_shots(&dir);
            dir.join(format!("{}.png", Uuid::new_v4().simple()))
        }
    };
    std::fs::write(&path, &png).map_err(|e| failed(format!("{}: {e}", path.display())))?;
    let view = call(tab, "viewport", &json!({}))?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "mimeType": "image/png",
        "bytes": png.len(),
        "fullPage": full,
        "viewport": view,
        "url": page_info(tab)["url"],
    }))
}

fn prune_shots(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort();
    let excess = files.len().saturating_sub(30);
    for (_, path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

fn dialog(tab: &Tab, args: &Value) -> Result<Value> {
    let action = text(args, "action");
    let accept = match action.as_deref() {
        Some("accept") => Some(true),
        Some("dismiss") => Some(false),
        Some(other) => return Err(invalid(format!("unknown dialog action: {other}"))),
        None => flag(args, "accept"),
    };
    let prompt = args.get("promptText").and_then(Value::as_str);
    let peek = flag(args, "peek") == Some(true) || (accept.is_none() && prompt.is_none());
    if !peek {
        let policy = json!({ "accept": accept.unwrap_or(true), "promptText": prompt });
        slots().entry(tab.label.clone()).or_default().dialog = Some(policy);
    }
    call(tab, "dialogs", &json!({ "clear": !peek }))
}

fn tabs_command(app: &AppHandle, ctx: &RunCtx, args: &Value) -> Result<Value> {
    let action = text(args, "action").unwrap_or_else(|| "list".into());
    match action.as_str() {
        "list" => {
            let tabs: Vec<Value> = list_tabs(app, ctx)?
                .into_iter()
                .map(|mut entry| {
                    let id = tab_id(&entry);
                    if let Some(tab) = wait_webview(app, &id, Duration::ZERO) {
                        let info = page_info(&tab);
                        entry["url"] = info["url"].clone();
                        entry["title"] = info["title"].clone();
                    }
                    entry
                })
                .collect();
            Ok(json!({ "tabs": tabs }))
        }
        "new" => {
            let url = validate_http_url(&required(args, "url", "url")?).map_err(invalid)?;
            let tab = open_tab(app, ctx, url.as_str(), None)?;
            Ok(settle(&tab, args))
        }
        "select" => {
            let id = pick_tab(
                ctx,
                &list_tabs(app, ctx)?,
                Some(required(args, "tabId", "tab")?),
            )?;
            ui(app, ctx, "browser-tab-select", json!({ "tabId": id }))?;
            last_tabs().insert(ctx.session_id.clone(), id.clone());
            Ok(json!({ "tabId": id }))
        }
        "close" => {
            let id = pick_tab(ctx, &list_tabs(app, ctx)?, text(args, "tabId"))?;
            ui(app, ctx, "browser-tab-close", json!({ "tabId": id }))?;
            last_tabs().remove(&ctx.session_id);
            Ok(json!({ "closed": id }))
        }
        other => Err(invalid(format!("unknown tabs action: {other}"))),
    }
}

fn open(app: &AppHandle, ctx: &RunCtx, args: &Value) -> Result<Value> {
    let url = validate_http_url(&required(args, "url", "url")?).map_err(invalid)?;
    let tabs = list_tabs(app, ctx)?;
    let existing = if flag(args, "new") == Some(true) || tabs.is_empty() {
        None
    } else {
        Some(pick_tab(ctx, &tabs, text(args, "tabId"))?)
    };
    let live = existing
        .as_deref()
        .and_then(|id| wait_webview(app, id, Duration::ZERO));
    let tab = match live {
        Some(tab) => {
            ui(app, ctx, "browser-tab-select", json!({ "tabId": tab.id }))?;
            last_tabs().insert(ctx.session_id.clone(), tab.id.clone());
            drive(&tab);
            navigate(app, &tab, url)?;
            tab
        }
        None => open_tab(app, ctx, url.as_str(), existing.as_deref())?,
    };
    Ok(settle(&tab, args))
}

fn goto(app: &AppHandle, ctx: &RunCtx, args: &Value) -> Result<Value> {
    let url = validate_http_url(&required(args, "url", "url")?).map_err(invalid)?;
    let tabs = list_tabs(app, ctx)?;
    let id = pick_tab(ctx, &tabs, text(args, "tabId"))?;
    let tab = match wait_webview(app, &id, Duration::ZERO) {
        Some(tab) => {
            last_tabs().insert(ctx.session_id.clone(), id);
            drive(&tab);
            navigate(app, &tab, url)?;
            tab
        }
        None => open_tab(app, ctx, url.as_str(), Some(&id))?,
    };
    Ok(settle(&tab, args))
}

pub fn dispatch(app: &AppHandle, ctx: &RunCtx, method: &str, args: &Value) -> Result<Value> {
    if !args.is_object() {
        return Err(invalid("arguments must be an object"));
    }
    let value = match method {
        "open" => open(app, ctx, args)?,
        "goto" => goto(app, ctx, args)?,
        "tabs" => tabs_command(app, ctx, args)?,
        "list" => tabs_command(app, ctx, &json!({ "action": "list" }))?,
        "close" => {
            let mut args = args.clone();
            args["action"] = json!("close");
            tabs_command(app, ctx, &args)?
        }
        "info" => page_info(&target(app, ctx, args)?),
        "back" | "forward" | "reload" => {
            let tab = target(app, ctx, args)?;
            mark_document(&tab);
            let result = match method {
                "back" => tab.webview.eval("history.back()"),
                "forward" => tab.webview.eval("history.forward()"),
                _ => tab.webview.reload(),
            };
            result.map_err(|e| failed(e.to_string()))?;
            settle(&tab, args)
        }
        "snapshot" => page(app, ctx, args, "snapshot")?,
        "dom-snapshot" => page(app, ctx, args, "domSnapshot")?,
        "click" => page(app, ctx, args, "click")?,
        "hover" => page(app, ctx, args, "hover")?,
        "fill" => {
            if args.get("value").is_none() {
                return Err(invalid("missing --value"));
            }
            page(app, ctx, args, "fill")?
        }
        "fill-form" => page(app, ctx, args, "fillForm")?,
        "type" => {
            if args.get("text").is_none() {
                return Err(invalid("missing --text"));
            }
            page(app, ctx, args, "type")?
        }
        "press" => {
            required(args, "key", "key")?;
            page(app, ctx, args, "pressKey")?
        }
        "scroll" => page(app, ctx, args, "scroll")?,
        "drag" => page(app, ctx, args, "drag")?,
        "console" => page(app, ctx, args, "console")?,
        "network" => page(app, ctx, args, "network")?,
        "upload" => {
            let tab = target(app, ctx, args)?;
            with_tab(&tab, upload(&tab, args)?)
        }
        "wait" => {
            let tab = target(app, ctx, args)?;
            with_tab(&tab, wait_for(&tab, args)?)
        }
        "eval" => {
            let code = required(args, "code", "code")?;
            let tab = target(app, ctx, args)?;
            let result = eval_code(&tab, &code, timeout(args, 30_000), true)?;
            json!({ "tabId": tab.id, "result": result })
        }
        "automate" => {
            let code = required(args, "code", "code")?;
            let tab = target(app, ctx, args)?;
            call(&tab, "automation", &json!({}))?;
            let result = eval_code(&tab, &code, timeout(args, 120_000), false)?;
            json!({ "tabId": tab.id, "result": result })
        }
        "screenshot" => {
            let tab = target(app, ctx, args)?;
            with_tab(&tab, screenshot(app, &tab, args)?)
        }
        "viewport" => {
            let tab = target(app, ctx, args)?;
            with_tab(&tab, set_viewport(&tab, args)?)
        }
        "dialog" => {
            let tab = target(app, ctx, args)?;
            with_tab(&tab, dialog(&tab, args)?)
        }
        other => return Err(invalid(format!("unknown browser command: {other}"))),
    };
    Ok(json!({ "ok": true, "value": value }))
}

fn page(app: &AppHandle, ctx: &RunCtx, args: &Value, method: &str) -> Result<Value> {
    let tab = target(app, ctx, args)?;
    Ok(with_tab(&tab, call(&tab, method, args)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(session: &str) -> RunCtx {
        RunCtx {
            run_id: "r".into(),
            session_id: session.into(),
            agent_id: "a".into(),
        }
    }

    #[test]
    fn picks_requested_then_active_then_last_used_tab() {
        let ctx = ctx("browser-pick");
        let tabs = vec![
            json!({ "tabId": "a", "active": false }),
            json!({ "tabId": "b", "active": false }),
        ];
        assert_eq!(pick_tab(&ctx, &tabs, Some("a".into())).unwrap(), "a");
        assert!(pick_tab(&ctx, &tabs, Some("z".into())).is_err());
        assert_eq!(pick_tab(&ctx, &tabs, None).unwrap(), "b");
        last_tabs().insert(ctx.session_id.clone(), "a".into());
        assert_eq!(pick_tab(&ctx, &tabs, None).unwrap(), "a");
        let active = vec![
            json!({ "tabId": "a", "active": false }),
            json!({ "tabId": "b", "active": true }),
        ];
        assert_eq!(pick_tab(&ctx, &active, None).unwrap(), "b");
        assert!(pick_tab(&ctx, &[], None).is_err());
    }

    #[test]
    fn caps_timeouts() {
        assert_eq!(timeout(&json!({}), 1000), Duration::from_millis(1000));
        assert_eq!(
            timeout(&json!({ "timeoutMs": 999_999 }), 1000),
            Duration::from_secs(120)
        );
    }
}

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{
    ensure_hub, ensure_remote_hub, readyz, remote_hubs, start_remote_hub, state, support_dir,
    urlencoding_minimal,
};

static CLI: AtomicBool = AtomicBool::new(false);
static CLI_CACHE: Mutex<Option<HashMap<Option<String>, Endpoint>>> = Mutex::new(None);

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Endpoint {
    port: u16,
    token: String,
}

impl Endpoint {
    fn from_running(running: &super::RunningHub) -> Self {
        Self {
            port: running.hub.port(),
            token: running.token.clone(),
        }
    }

    fn addr(&self) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], self.port))
    }

    fn ready(&self) -> bool {
        self.port != 0
            && !self.token.is_empty()
            && !self.token.contains(['\r', '\n'])
            && readyz(self.addr(), &self.token)
    }
}

fn alive(running: &mut super::RunningHub) -> bool {
    running.child.try_wait().ok().flatten().is_none()
}

fn existing(target: Option<&str>) -> Result<Option<Endpoint>, String> {
    match target {
        None => {
            let mut guard = state().lock().map_err(|e| e.to_string())?;
            if let Some(running) = guard.running.as_mut() {
                if alive(running) {
                    return Ok(Some(Endpoint::from_running(running)));
                }
            }
            Ok(None)
        }
        Some(target) => {
            let aliases: Vec<String> = crate::device::load_hosts()
                .into_iter()
                .filter(|host| host.target == target)
                .map(|host| host.alias)
                .collect();
            let mut guard = remote_hubs().lock().map_err(|e| e.to_string())?;
            for (alias, running) in guard.iter_mut() {
                if (aliases.contains(alias) || alias == &format!("target:{target}"))
                    && alive(running)
                {
                    return Ok(Some(Endpoint::from_running(running)));
                }
            }
            Ok(None)
        }
    }
}

fn own(target: Option<&str>) -> Result<Endpoint, String> {
    if let Some(endpoint) = existing(target)? {
        return Ok(endpoint);
    }
    match target {
        None => {
            ensure_hub()?;
        }
        Some(target) => {
            let hosts = crate::device::load_hosts();
            if let Some(host) = hosts.iter().find(|host| host.target == target) {
                ensure_remote_hub(&host.alias)?;
            } else {
                let mut guard = remote_hubs().lock().map_err(|e| e.to_string())?;
                let running = start_remote_hub(target)?;
                guard.insert(format!("target:{target}"), running);
            }
        }
    }
    existing(target)?.ok_or_else(|| "The device hub stopped during startup.".to_string())
}

fn discover(target: Option<&str>) -> Option<Endpoint> {
    let dir = support_dir().join("device-hub-state");
    let prefix = if target.is_some() {
        "remote-"
    } else {
        "server-"
    };
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(prefix) && name.ends_with(".json")
        })
        .map(|entry| {
            let modified = entry.metadata().and_then(|m| m.modified()).ok();
            (modified, entry.path())
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if let Some(target) = target {
            if value["target"].as_str() != Some(target) {
                continue;
            }
        }
        if let Ok(endpoint) = serde_json::from_value::<Endpoint>(value) {
            if endpoint.ready() {
                return Some(endpoint);
            }
        }
    }
    None
}

pub(super) fn register_remote(target: &str, running: &super::RunningHub) {
    let dir = support_dir().join("device-hub-state");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let endpoint = Endpoint::from_running(running);
    let value = json!({
        "port": endpoint.port,
        "token": endpoint.token,
        "target": target,
    });
    let Ok(mut file) = tempfile::NamedTempFile::new_in(&dir) else {
        return;
    };
    if file.write_all(value.to_string().as_bytes()).is_ok() {
        let _ = file.persist(dir.join(format!("remote-{}.json", endpoint.port)));
    }
}

pub(super) fn unregister_remote(running: &super::RunningHub) {
    let _ = std::fs::remove_file(
        support_dir()
            .join("device-hub-state")
            .join(format!("remote-{}.json", running.hub.port())),
    );
}

pub(crate) fn dispatch(method: &str, args: &Value) -> Value {
    if method != "hub" {
        return json!({ "ok": false, "code": "canvas.unknown_method" });
    }
    let target = args["target"].as_str().filter(|value| !value.is_empty());
    if let Some(target) = target {
        if !crate::device::load_hosts()
            .iter()
            .any(|host| host.target == target)
        {
            return json!({ "ok": false, "message": "device.sshMissing" });
        }
    }
    match own(target) {
        Ok(endpoint) => json!({ "ok": true, "hub": endpoint }),
        Err(error) => json!({ "ok": false, "message": error }),
    }
}

fn endpoint(target: Option<&str>) -> Result<Endpoint, String> {
    if !CLI.load(Ordering::SeqCst) {
        return own(target);
    }
    let key = target.map(str::to_string);
    if let Some(cached) = CLI_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|cache| cache.get(&key))
        .cloned()
    {
        return Ok(cached);
    }

    let mut found = existing(target)?;
    if found.is_none() {
        if let Ok(ctl) = std::env::var("MULTARA_CTL") {
            if !ctl.is_empty() {
                if let Ok(response) = crate::canvas_cli::post(
                    &ctl,
                    "device.hub",
                    &json!({ "target": target }),
                    Duration::from_secs(240),
                ) {
                    if response["ok"] == true {
                        found = serde_json::from_value::<Endpoint>(response["hub"].clone()).ok();
                    } else if response["code"] != "canvas.unknown_method"
                        && response["code"] != "canvas.forbidden"
                    {
                        return Err(response["message"]
                            .as_str()
                            .unwrap_or("The device hub could not start.")
                            .to_string());
                    }
                }
            }
        }
    }
    if found.is_none() {
        found = discover(target);
    }
    let found = match found {
        Some(found) => found,
        None => own(target)?,
    };
    CLI_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(key, found.clone());
    Ok(found)
}

pub(crate) struct CliGuard;

impl CliGuard {
    pub(crate) fn new() -> Self {
        CLI.store(true, Ordering::SeqCst);
        Self
    }
}

impl Drop for CliGuard {
    fn drop(&mut self) {
        *CLI_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        CLI.store(false, Ordering::SeqCst);
    }
}

/// CLI 自己启动的 hub 只在本次命令期间使用；桌面应用启动的 hub 由后续命令复用。
pub(crate) fn finish_cli() {
    if let Some(mut running) = state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .running
        .take()
    {
        let _ = running.child.kill();
        let _ = running.child.wait();
    }
    let mut remote = remote_hubs().lock().unwrap_or_else(|e| e.into_inner());
    for (_, mut running) in remote.drain() {
        unregister_remote(&running);
        let _ = running.child.kill();
        let _ = running.child.wait();
    }
}

fn connect(addr: SocketAddr) -> Result<TcpStream, String> {
    let stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(45)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(20)))
        .map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

struct Head {
    status: u16,
    length: Option<usize>,
    chunked: bool,
}

fn read_head(reader: &mut impl BufRead) -> Result<Head, String> {
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| e.to_string())?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| "The device hub returned an invalid HTTP response.".to_string())?;
    let mut head = Head {
        status,
        length: None,
        chunked: false,
    };
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("The device hub closed the connection.".into());
        }
        if line == "\r\n" || line == "\n" {
            return Ok(head);
        }
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                head.length = Some(value.parse().map_err(|_| "Invalid HTTP content length.")?);
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                head.chunked = value.to_ascii_lowercase().contains("chunked");
            }
        }
    }
}

const MAX_RESPONSE: usize = 32 * 1024 * 1024;

fn request(endpoint: &Endpoint, path: &str, body: Option<&Value>) -> Result<String, String> {
    let mut stream = connect(endpoint.addr())?;
    let method = if body.is_some() { "POST" } else { "GET" };
    let payload = body.map(Value::to_string).unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
        endpoint.addr(),
        endpoint.token,
        payload.len()
    )
    .map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    let head = read_head(&mut reader)?;
    let mut data = Vec::new();
    if head.chunked {
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("The device hub returned an incomplete response.".into());
            }
            let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16)
                .map_err(|_| "Invalid chunked response from the device hub.")?;
            if size == 0 {
                break;
            }
            if size > MAX_RESPONSE.saturating_sub(data.len()) {
                return Err("The device hub response is too large.".into());
            }
            let start = data.len();
            data.resize(start + size, 0);
            reader
                .read_exact(&mut data[start..])
                .map_err(|e| e.to_string())?;
            let mut end = [0; 2];
            reader.read_exact(&mut end).map_err(|e| e.to_string())?;
        }
    } else if let Some(length) = head.length {
        if length > MAX_RESPONSE {
            return Err("The device hub response is too large.".into());
        }
        data.resize(length, 0);
        reader.read_exact(&mut data).map_err(|e| e.to_string())?;
    } else {
        reader
            .take(MAX_RESPONSE as u64)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
    }
    let text = String::from_utf8(data).map_err(|e| e.to_string())?;
    if !(200..300).contains(&head.status) {
        let detail: String = text.chars().take(300).collect();
        return Err(format!("HTTP {}: {}", head.status, detail.trim()));
    }
    Ok(text)
}

fn attach(endpoint: &Endpoint, udid: &str) -> Result<(), String> {
    request(
        endpoint,
        "/vendor/serve-sim/grid/api/start",
        Some(&json!({ "udid": udid })),
    )
    .map(|_| ())
}

fn tree_from(endpoint: &Endpoint, udid: &str) -> Result<String, String> {
    let path = format!("/vendor/serve-sim/helper/{}/ax", urlencoding_minimal(udid));
    let read = || -> Result<String, String> {
        let text = request(endpoint, &path, None)?;
        let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if value.is_array() || value.is_object() && value.get("frame").is_some() {
            Ok(text)
        } else {
            Err("The device hub returned no accessibility tree.".into())
        }
    };
    match read() {
        Ok(text) => Ok(text),
        Err(first) => {
            attach(endpoint, udid).map_err(|error| format!("{first}; {error}"))?;
            read()
        }
    }
}

pub(crate) fn tree(target: Option<&str>, udid: &str) -> Result<String, String> {
    let result = endpoint(target).and_then(|endpoint| tree_from(&endpoint, udid));
    result.map_err(explain)
}

struct Socket {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    config: Value,
}

impl Socket {
    fn open(endpoint: &Endpoint, udid: &str) -> Result<Self, String> {
        let mut stream = connect(endpoint.addr())?;
        let key = base64::engine::general_purpose::STANDARD.encode(uuid::Uuid::new_v4().as_bytes());
        write!(
            stream,
            "GET /vendor/serve-sim/helper/ws?device={} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            urlencoding_minimal(udid),
            endpoint.addr(),
            endpoint.token,
            key
        )
        .map_err(|e| e.to_string())?;
        let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
        let head = read_head(&mut reader)?;
        if head.status != 101 {
            return Err(format!(
                "The device hub refused the input connection (HTTP {}).",
                head.status
            ));
        }
        let mut socket = Self {
            reader,
            writer: stream,
            config: Value::Null,
        };
        socket.barrier()?;
        Ok(socket)
    }

    fn frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mask = uuid::Uuid::new_v4();
        let mask = &mask.as_bytes()[..4];
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | opcode);
        match payload.len() {
            n if n < 126 => frame.push(0x80 | n as u8),
            n if n <= u16::MAX as usize => {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                frame.push(0x80 | 127);
                frame.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        frame.extend_from_slice(mask);
        frame.extend(
            payload
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ mask[index % 4]),
        );
        self.writer.write_all(&frame).map_err(|e| e.to_string())
    }

    fn send(&mut self, tag: u8, payload: &Value) -> Result<(), String> {
        let mut data = vec![tag];
        data.extend_from_slice(payload.to_string().as_bytes());
        self.frame(2, &data)
    }

    fn receive(&mut self) -> Result<Vec<u8>, String> {
        let mut message = Vec::new();
        loop {
            let mut head = [0; 2];
            self.reader
                .read_exact(&mut head)
                .map_err(|e| e.to_string())?;
            let opcode = head[0] & 0x0f;
            let mut length = u64::from(head[1] & 0x7f);
            if length == 126 {
                let mut bytes = [0; 2];
                self.reader
                    .read_exact(&mut bytes)
                    .map_err(|e| e.to_string())?;
                length = u64::from(u16::from_be_bytes(bytes));
            } else if length == 127 {
                let mut bytes = [0; 8];
                self.reader
                    .read_exact(&mut bytes)
                    .map_err(|e| e.to_string())?;
                length = u64::from_be_bytes(bytes);
            }
            if length > MAX_RESPONSE.saturating_sub(message.len()) as u64 {
                return Err("The device hub sent an oversized input message.".into());
            }
            let mut mask = [0; 4];
            if head[1] & 0x80 != 0 {
                self.reader
                    .read_exact(&mut mask)
                    .map_err(|e| e.to_string())?;
            }
            let mut payload = vec![0; length as usize];
            self.reader
                .read_exact(&mut payload)
                .map_err(|e| e.to_string())?;
            if head[1] & 0x80 != 0 {
                for (index, byte) in payload.iter_mut().enumerate() {
                    *byte ^= mask[index % 4];
                }
            }
            match opcode {
                8 => {
                    let detail = if payload.len() > 2 {
                        String::from_utf8_lossy(&payload[2..]).to_string()
                    } else {
                        String::new()
                    };
                    return Err(format!(
                        "The simulator closed the input connection. {detail}"
                    ));
                }
                9 => self.frame(10, &payload)?,
                10 => {}
                0..=2 => {
                    message.extend(payload);
                    if head[0] & 0x80 != 0 {
                        return Ok(message);
                    }
                }
                _ => return Err("The device hub sent an invalid WebSocket frame.".into()),
            }
        }
    }

    fn wait(&mut self, tag: u8) -> Result<Vec<u8>, String> {
        let started = std::time::Instant::now();
        loop {
            if started.elapsed() > Duration::from_secs(60) {
                return Err("The simulator did not confirm the input.".into());
            }
            let message = self.receive()?;
            if message.first() == Some(&130) {
                self.config = serde_json::from_slice(&message[1..]).unwrap_or(Value::Null);
            }
            if message.first() == Some(&tag) {
                return Ok(message[1..].to_vec());
            }
        }
    }

    fn barrier(&mut self) -> Result<(), String> {
        self.frame(2, &[17])?;
        let result = self.wait(145)?;
        if result.first() == Some(&1) {
            Ok(())
        } else {
            Err("The simulator could not perform the input.".into())
        }
    }

    fn touch(&mut self, phase: &str, point: (f64, f64)) -> Result<(), String> {
        self.send(3, &json!({ "type": phase, "x": point.0, "y": point.1 }))
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = self.frame(8, &[]);
    }
}

fn screen_points(tree: &Value) -> Option<(f64, f64)> {
    if let Some(list) = tree.as_array() {
        return list.iter().find_map(screen_points);
    }
    let frame = tree.get("frame")?;
    let width = frame.get("width")?.as_f64()?;
    let height = frame.get("height")?.as_f64()?;
    (width > 0.0 && height > 0.0).then_some((width, height))
}

fn normalized(x: Option<u32>, y: Option<u32>, size: (f64, f64)) -> Result<(f64, f64), String> {
    let (Some(x), Some(y)) = (x, y) else {
        return Err("Missing or invalid coordinates. Use non-negative integer x and y.".into());
    };
    let (x, y) = (f64::from(x), f64::from(y));
    if x > size.0 || y > size.1 {
        return Err(format!(
            "Coordinates ({x}, {y}) are outside the iOS screen ({}x{} points). Use the centres from `multara device snapshot <id> -i`, not screenshot pixels.",
            size.0, size.1
        ));
    }
    Ok((x / size.0, y / size.1))
}

fn type_text(socket: &mut Socket, text: &str) -> Result<(), String> {
    if socket.config["keyboardUnavailable"] == true {
        return Err("The simulator keyboard is unavailable.".into());
    }
    // HID 按键取决于模拟器的键盘布局；粘贴可保证输入原始文字。
    socket.send(18, &json!({ "requestId": 1, "text": text }))?;
    loop {
        let response: Value =
            serde_json::from_slice(&socket.wait(146)?).map_err(|e| e.to_string())?;
        if response["requestId"] != 1 {
            continue;
        }
        if response["ok"] == true {
            return socket.barrier();
        }
        return Err(response["error"]
            .as_str()
            .unwrap_or("Could not paste text into the simulator.")
            .to_string());
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn input(
    target: Option<&str>,
    udid: &str,
    action: &str,
    x: Option<u32>,
    y: Option<u32>,
    x2: Option<u32>,
    y2: Option<u32>,
    text: Option<&str>,
) -> Result<(), String> {
    let result = (|| {
        if matches!(action, "tap" | "swipe" | "long-press") && (x.is_none() || y.is_none())
            || action == "swipe" && (x2.is_none() || y2.is_none())
        {
            return Err(
                "Missing or invalid coordinates. Use non-negative integer x and y.".to_string(),
            );
        }
        let endpoint = endpoint(target)?;
        let points = if matches!(action, "tap" | "swipe" | "long-press") {
            let raw = tree_from(&endpoint, udid)?;
            let tree: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let size = screen_points(&tree)
                .ok_or_else(|| "Could not determine the iOS screen size in points.".to_string())?;
            let start = normalized(x, y, size)?;
            let end = if action == "swipe" {
                normalized(x2, y2, size)?
            } else {
                start
            };
            Some((start, end))
        } else {
            None
        };
        let mut socket = match Socket::open(&endpoint, udid) {
            Ok(socket) => socket,
            Err(first) => {
                attach(&endpoint, udid).map_err(|error| format!("{first}; {error}"))?;
                Socket::open(&endpoint, udid)?
            }
        };
        match action {
            "tap" | "long-press" => {
                let (start, _) = points.unwrap();
                socket.touch("begin", start)?;
                std::thread::sleep(Duration::from_millis(if action == "tap" {
                    60
                } else {
                    800
                }));
                socket.touch("end", start)?;
            }
            "swipe" => {
                let (start, end) = points.unwrap();
                socket.touch("begin", start)?;
                for step in 1..=12 {
                    std::thread::sleep(Duration::from_millis(25));
                    let t = f64::from(step) / 12.0;
                    socket.touch(
                        "move",
                        (
                            start.0 + (end.0 - start.0) * t,
                            start.1 + (end.1 - start.1) * t,
                        ),
                    )?;
                }
                socket.touch("end", end)?;
            }
            "home" => socket.send(4, &json!({ "button": "home" }))?,
            "text" => return type_text(&mut socket, text.unwrap_or("")),
            _ => return Err("device.unknown".into()),
        }
        socket.barrier()
    })();
    result.map_err(explain)
}

fn explain(error: String) -> String {
    if error.starts_with("Coordinates (") || error.starts_with("Missing or invalid coordinates") {
        return error;
    }
    let detail = if error.starts_with("device.noNode") {
        "Node.js and npm are required to start Multara's device hub.".to_string()
    } else if let Some(rest) = error.strip_prefix("device.hubInstall") {
        format!("Multara could not install its device hub. {}", rest.trim())
    } else if let Some(rest) = error.strip_prefix("device.hubStart") {
        format!("Multara could not start its device hub. {}", rest.trim())
    } else {
        error
    };
    format!(
        "iOS device control failed: {detail} Check that the simulator is booted. Multara uses its built-in device hub; do not install idb or other simulator tools."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_ios_points_and_rejects_screenshot_pixels() {
        let tree = json!([{ "frame": { "width": 402, "height": 874 } }]);
        let size = screen_points(&tree).unwrap();
        assert_eq!(normalized(Some(201), Some(437), size).unwrap(), (0.5, 0.5));
        assert!(normalized(Some(1200), Some(437), size).is_err());
        assert!(normalized(None, Some(1), size).is_err());
    }

    #[test]
    #[ignore]
    fn live_ios_snapshot_and_input_connection() {
        let _guard = CliGuard::new();
        let udid = std::env::var("MULTARA_TEST_IOS_UDID").unwrap();
        let raw = tree(None, &udid).unwrap();
        let value: Value = serde_json::from_str(&raw).unwrap();
        assert!(screen_points(&value).is_some());
        let endpoint = endpoint(None).unwrap();
        let _socket = Socket::open(&endpoint, &udid).unwrap();
    }
}

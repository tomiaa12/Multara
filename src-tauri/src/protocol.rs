use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::process::{ChildStdin, ChildStdout};
use std::sync::{
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const PERMISSION_TIMEOUT: Duration = Duration::from_secs(300);
/// `initialize` / `session/new` 的应答期限；npx 首次拉包会慢，给足余量。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(120);
/// 读线程最多攒这么多行；等权限确认时智能体输出会在这里积压，满了就反压。
const LINE_QUEUE_CAPACITY: usize = 1024;
const INITIALIZE_REQUEST_ID: u64 = 1;
const SESSION_NEW_REQUEST_ID: u64 = 2;
const PROMPT_REQUEST_ID: u64 = 3;
const SET_MODE_REQUEST_ID: u64 = 4;
const SESSION_RESUME_REQUEST_ID: u64 = 5;
/// 错误事件的 `code`：会话建立或切换规划模式失败，执行器据此判定规划运行失败，不看文案。
pub const MODE_ERROR_CODE: &str = "acp_mode";

pub struct ByteSender(pub Sender<Vec<u8>>);

impl Write for ByteSender {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .send(buf.to_vec())
            .map_err(|_| io::Error::other("event channel closed"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct ByteReceiver(pub Receiver<Vec<u8>>, pub Vec<u8>);

impl Read for ByteReceiver {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.1.is_empty() {
            match self.0.recv() {
                Ok(bytes) => self.1 = bytes,
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.1.len());
        out[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

use crate::models::RunMode;
use serde_json::{json, Value};

pub type PermissionNotifier = Arc<dyn Fn(&str, Option<&Value>) + Send + Sync>;
/// 超时拒绝时把选项写回这条确认。用户点按钮的路径会自己记录，这里不重复调用。
pub type PermissionDecided = Arc<dyn Fn(&str, &str) + Send + Sync>;

#[derive(Clone)]
pub struct PermissionGate {
    pub prompt: bool,
    pub pending: Arc<Mutex<HashMap<String, Sender<String>>>>,
    /// 需要用户确认时通知外部（例如把卡片发到聊天渠道）。
    pub notify: Option<PermissionNotifier>,
    pub on_decided: Option<PermissionDecided>,
}

impl PermissionGate {
    pub fn decide(&self, request_id: &str, params: Option<&Value>) -> String {
        if !self.prompt {
            return permission_option(params);
        }
        if let Some(notify) = &self.notify {
            notify(request_id, params);
        }
        let (tx, rx) = mpsc::channel();
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(request_id.to_string(), tx);
        }
        match rx.recv_timeout(PERMISSION_TIMEOUT) {
            Ok(option_id) => option_id,
            Err(_) => {
                if let Ok(mut pending) = self.pending.lock() {
                    pending.remove(request_id);
                }
                let option_id = reject_option(params);
                if let Some(on_decided) = &self.on_decided {
                    on_decided(request_id, &option_id);
                }
                option_id
            }
        }
    }
}

/// Speaks ACP or the DSH stdio protocol and writes one normalized JSON event per line.
pub fn drive<R: Read + Send + 'static, W: Write, E: Write>(
    kind: &str,
    runtime_id: &str,
    mode: RunMode,
    stdout: R,
    stdin: &mut W,
    prompt: &str,
    cwd: &str,
    events: &mut E,
    gate: Option<PermissionGate>,
    mcp_servers: &[Value],
    resume_session: Option<&str>,
) {
    let (line_tx, lines) = mpsc::sync_channel::<String>(LINE_QUEUE_CAPACITY);
    thread::spawn(move || {
        for line in crate::process::BoundedLines(BufReader::new(stdout)) {
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });
    if kind == "dsh" {
        drive_dsh(
            &lines,
            stdin,
            prompt,
            cwd,
            events,
            mcp_servers,
            resume_session,
        );
    } else {
        drive_acp(
            &lines,
            stdin,
            runtime_id,
            mode,
            prompt,
            cwd,
            events,
            gate.as_ref(),
            mcp_servers,
            resume_session,
        );
    }
}

fn drive_acp<W: Write, E: Write>(
    lines: &Receiver<String>,
    stdin: &mut W,
    runtime_id: &str,
    mode: RunMode,
    prompt: &str,
    cwd: &str,
    events: &mut E,
    gate: Option<&PermissionGate>,
    mcp_servers: &[Value],
    resume_session: Option<&str>,
) {
    emit_phase(events, "connecting");
    if call(
        lines,
        stdin,
        INITIALIZE_REQUEST_ID,
        "initialize",
        json!({
            "protocolVersion": 1,
            "clientCapabilities": {},
            "clientInfo": { "name": "multara", "version": "0.1.0" }
        }),
        events,
        gate,
        true,
    )
    .is_none()
    {
        return;
    }
    let resume_session = resume_session.map(str::trim).filter(|id| !id.is_empty());
    let created = if let Some(session_id) = resume_session {
        // 续上的应答常常不带 sessionId，请求里的 id 就是这次会话。
        emit_phase(events, "resuming");
        call(
            lines,
            stdin,
            SESSION_RESUME_REQUEST_ID,
            "session/resume",
            json!({ "cwd": cwd, "mcpServers": mcp_servers, "sessionId": session_id }),
            events,
            gate,
            false,
        )
        .map(|value| with_session_id(value, session_id))
    } else {
        None
    };
    let Some(created) = created.or_else(|| {
        emit_phase(events, "creating");
        call(
            lines,
            stdin,
            SESSION_NEW_REQUEST_ID,
            "session/new",
            json!({ "cwd": cwd, "mcpServers": mcp_servers }),
            events,
            gate,
            true,
        )
    }) else {
        return;
    };
    let session_id = created
        .pointer("/sessionId")
        .or_else(|| created.pointer("/session/id"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !session_id.is_empty() {
        emit(events, json!({"type":"system","session_id": session_id}));
    }
    let available_modes = available_modes(&created);
    emit(
        events,
        json!({"type":"acp_modes","runtimeId":runtime_id,"input":available_modes}),
    );
    let plan_mode = crate::runtime::find_plan_mode(&available_modes);
    crate::runtime::cache_acp_plan_mode(runtime_id, plan_mode.as_deref());
    if mode == RunMode::Plan {
        let Some(mode_id) = plan_mode else {
            emit(
                events,
                json!({"type":"error","code":MODE_ERROR_CODE,"error":tr!("当前智能体不支持规划模式")}),
            );
            return;
        };
        if call(
            lines,
            stdin,
            SET_MODE_REQUEST_ID,
            "session/set_mode",
            json!({"sessionId":session_id,"modeId":mode_id}),
            events,
            gate,
            true,
        )
        .is_none()
        {
            return;
        }
        if !await_mode_update(lines, stdin, &mode_id, events, gate) {
            emit(
                events,
                json!({"type":"error","code":MODE_ERROR_CODE,"error":tr!("session/set_mode 失败：运行时未确认规划模式")}),
            );
            return;
        }
    }
    if write_rpc(
        stdin,
        Some(PROMPT_REQUEST_ID),
        "session/prompt",
        json!({
            "sessionId": session_id,
            "prompt": [{ "type": "text", "text": prompt }]
        }),
    )
    .is_err()
    {
        return;
    }
    emit_phase(events, "awaiting");
    for line in lines.iter() {
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        // 智能体发来的请求（如权限确认）也可能恰好用 id 3，只有不带 method 的才是本轮应答。
        if value.get("method").is_some() {
            let _ = handle_agent_message(&value, stdin, events, gate);
            continue;
        }
        if id_matches(&value, PROMPT_REQUEST_ID) {
            emit_rpc_error(&value, "session/prompt", events);
            break;
        }
    }
}

fn await_mode_update<W: Write, E: Write>(
    lines: &Receiver<String>,
    stdin: &mut W,
    expected_mode: &str,
    events: &mut E,
    gate: Option<&PermissionGate>,
) -> bool {
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    loop {
        let Ok(line) = lines.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        else {
            return false;
        };
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        let confirmed = value.get("method").and_then(Value::as_str) == Some("session/update")
            && value
                .pointer("/params/update/sessionUpdate")
                .and_then(Value::as_str)
                .is_some_and(|kind| {
                    kind.eq_ignore_ascii_case("current_mode_update")
                        || kind.eq_ignore_ascii_case("currentmodeupdate")
                })
            && value
                .pointer("/params/update/currentModeId")
                .or_else(|| value.pointer("/params/update/modeId"))
                .and_then(Value::as_str)
                == Some(expected_mode);
        if value.get("method").is_some() {
            let _ = handle_agent_message(&value, stdin, events, gate);
        }
        if confirmed {
            return true;
        }
    }
}

pub fn available_modes(created: &Value) -> Vec<Value> {
    if let Some(modes) = created
        .pointer("/modes/availableModes")
        .and_then(Value::as_array)
    {
        return modes.clone();
    }
    created
        .get("configOptions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|option| {
            option
                .get("category")
                .and_then(Value::as_str)
                .is_some_and(|category| category.eq_ignore_ascii_case("mode"))
        })
        .flat_map(|option| {
            option
                .get("options")
                .or_else(|| option.get("values"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .map(|option| {
            if option.get("id").is_some() {
                option
            } else {
                let id = option.get("value").cloned().unwrap_or(Value::Null);
                json!({"id":id,"name":option.get("name").cloned().unwrap_or(Value::Null)})
            }
        })
        .collect()
}

fn drive_dsh<W: Write, E: Write>(
    lines: &Receiver<String>,
    stdin: &mut W,
    prompt: &str,
    cwd: &str,
    events: &mut E,
    mcp_servers: &[Value],
    resume_session: Option<&str>,
) {
    let command = json!({
        "v": 1,
        "type": "execute",
        "request_id": "multara",
        "cwd": cwd,
        "prompt": prompt,
        "mcp_servers": mcp_servers,
        "resume_session_id": resume_session.unwrap_or("")
    });
    if writeln!(stdin, "{command}").is_err() {
        return;
    }
    let _ = stdin.flush();
    for line in lines.iter() {
        if let Ok(value) = serde_json::from_str::<Value>(line.trim()) {
            emit_dsh(&value, events);
            if value.get("type").and_then(Value::as_str) == Some("result") {
                break;
            }
        }
    }
}

fn emit_dsh<E: Write>(value: &Value, events: &mut E) {
    match value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "text" => emit(
            events,
            json!({"type":"text","text": value.get("content").and_then(Value::as_str).unwrap_or_default()}),
        ),
        "tool_call" => emit(
            events,
            json!({
            "type": "tool_use",
            "id": value.get("call_id").and_then(Value::as_str).unwrap_or_default(),
            "name": value.get("name").and_then(Value::as_str).unwrap_or("tool"),
            "input": value.get("arguments").cloned().unwrap_or(Value::Null)
            }),
        ),
        "tool_result" => emit(
            events,
            json!({
            "type": "tool_result",
            "call_id": value.get("call_id").and_then(Value::as_str).unwrap_or_default(),
            "output": value.get("output").and_then(Value::as_str).unwrap_or_default()
            }),
        ),
        "error" => emit(
            events,
            json!({
            "type": "error",
            "error": value.pointer("/error/message").and_then(Value::as_str).map(str::to_string).or_else(|| value.get("message").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| tr!("运行时返回错误"))
            }),
        ),
        _ => {}
    }
}

/// 运行阶段标记。executor 的 read_stream 拦下这一行转成 phase 事件，不进解析器。
pub(crate) fn emit_phase<E: Write>(events: &mut E, phase: &str) {
    emit(events, json!({"type": PHASE_EVENT_TYPE, "phase": phase}));
}

pub(crate) const PHASE_EVENT_TYPE: &str = "multara_phase";

/// 同上，写进事件通道。和协议事件走同一条通道，前端看到的先后顺序不会乱。
pub(crate) fn send_phase(events: &Sender<Vec<u8>>, phase: &str) {
    emit_phase(&mut EventWriter(events), phase);
}

fn emit<E: Write>(events: &mut E, value: Value) {
    if let Ok(line) = serde_json::to_string(&value) {
        let _ = writeln!(events, "{line}");
        let _ = events.flush();
    }
}

fn call<W: Write, E: Write>(
    lines: &Receiver<String>,
    stdin: &mut W,
    id: u64,
    method: &str,
    params: Value,
    events: &mut E,
    gate: Option<&PermissionGate>,
    report_error: bool,
) -> Option<Value> {
    if write_rpc(stdin, Some(id), method, params).is_err() {
        return None;
    }
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    loop {
        let line = match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                emit(
                    events,
                    json!({"type":"error","error": tr!("{method} 超时：运行时没有应答", method = method)}),
                );
                return None;
            }
            Err(RecvTimeoutError::Disconnected) => return None,
        };
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if value.get("method").is_some() {
            // session/load、session/resume 会把历史正文再播一遍，那不是这一轮的回答。
            if suppresses_replay(method) && is_replayed_transcript(&value) {
                continue;
            }
            let _ = handle_agent_message(&value, stdin, events, gate);
            continue;
        }
        if !id_matches(&value, id) {
            continue;
        }
        if report_error && emit_rpc_error(&value, method, events) {
            return None;
        }
        if !report_error && value.get("error").is_some() {
            return None;
        }
        return Some(value.get("result").cloned().unwrap_or(Value::Null));
    }
}

/// 应答的 id 可能被回显成数字或字符串。
fn id_matches(value: &Value, id: u64) -> bool {
    match value.get("id") {
        Some(Value::Number(number)) => number.as_u64() == Some(id),
        Some(Value::String(text)) => text.trim().parse::<u64>().ok() == Some(id),
        _ => false,
    }
}

/// 应答带 `error` 时发出一条错误事件，返回是否出错。
fn emit_rpc_error<E: Write>(value: &Value, method: &str, events: &mut E) -> bool {
    let Some(error) = value.get("error") else {
        return false;
    };
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| error.to_string());
    emit(
        events,
        json!({
            "type": "error",
            "code": method.starts_with("session/").then_some(MODE_ERROR_CODE),
            "error": tr!("{method} 失败：{message}", method = method, message = message)
        }),
    );
    true
}

fn handle_agent_message<W: Write, E: Write>(
    value: &Value,
    stdin: &mut W,
    events: &mut E,
    gate: Option<&PermissionGate>,
) -> bool {
    let Some(method) = value.get("method").and_then(Value::as_str) else {
        return false;
    };
    if method == "session/update" {
        emit_acp_update(value.get("params"), events);
        return value.get("id").is_none();
    }
    let Some(id) = value.get("id") else {
        return true;
    };
    let result = if method == "session/request_permission" {
        let params = value.get("params");
        let request_id = match id {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            other => other.to_string(),
        };
        let option_id = match gate {
            Some(gate) if gate.prompt => {
                emit(
                    events,
                    json!({
                        "type": "permission",
                        "id": request_id,
                        "tool": params
                            .and_then(|params| params.pointer("/toolCall/title").or_else(|| params.pointer("/toolCall/name")))
                            .and_then(Value::as_str)
                            .unwrap_or("tool"),
                        "input": params.and_then(|params| params.get("toolCall")).cloned().unwrap_or(Value::Null),
                        "options": params.and_then(|params| params.get("options")).cloned().unwrap_or(Value::Null)
                    }),
                );
                gate.decide(&request_id, params)
            }
            Some(gate) => gate.decide(&request_id, params),
            None => permission_option(params),
        };
        json!({ "outcome": { "outcome": "selected", "optionId": option_id } })
    } else {
        return write_rpc_error(stdin, id, -32601, &format!("method not found: {method}")).is_ok();
    };
    write_result(stdin, id, result).is_ok()
}

fn permission_option(params: Option<&Value>) -> String {
    let options = params
        .and_then(|params| params.get("options"))
        .and_then(Value::as_array);
    let options = options.map(Vec::as_slice).unwrap_or(&[]);
    for want in ["allow_session", "approve_for_session", "allow_always"] {
        if let Some(id) = options.iter().find_map(|option| {
            let id = option.get("optionId").and_then(Value::as_str)?;
            let kind = permission_kind(option);
            (id == want || kind == want).then_some(id)
        }) {
            return id.to_string();
        }
    }
    if let Some(id) = options.iter().find_map(|option| {
        (permission_kind(option) == "allow_once")
            .then(|| option.get("optionId").and_then(Value::as_str))
            .flatten()
    }) {
        return id.to_string();
    }
    reject_option(params)
}

fn permission_kind(option: &Value) -> String {
    option
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace('-', "_")
        .to_ascii_lowercase()
}

fn reject_option(params: Option<&Value>) -> String {
    params
        .and_then(|params| params.get("options"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find_map(|option| {
            (permission_kind(option) == "reject_once")
                .then(|| option.get("optionId").and_then(Value::as_str))
                .flatten()
        })
        .unwrap_or("reject_once")
        .to_string()
}

fn acp_call_id(update: &Value) -> String {
    update
        .get("toolCallId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn acp_replay_call(call_id: &str) -> bool {
    call_id.starts_with("replay-")
}

/// 热进程的标题是 `Edit \`path\`` 或 `Edit File`，快照和差异认的是工具名 `Edit`。
fn acp_tool_name(update: &Value) -> String {
    let kind = update.get("kind").and_then(Value::as_str).unwrap_or("");
    let from_kind = match kind {
        "edit" => Some("Edit"),
        "delete" => Some("Delete"),
        "execute" => Some("Shell"),
        "read" => Some("Read"),
        "search" => Some("Grep"),
        "fetch" => Some("WebFetch"),
        _ => None,
    };
    if let Some(name) = from_kind {
        return name.to_string();
    }
    let title = update
        .get("name")
        .or_else(|| update.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("tool");
    let head = title.split([' ', '`']).next().unwrap_or(title).trim();
    if head.is_empty() || head.contains('/') {
        "tool".to_string()
    } else {
        head.to_string()
    }
}

fn acp_tool_input(update: &Value) -> Value {
    let mut input = update
        .get("parameters")
        .or_else(|| update.get("rawInput"))
        .cloned()
        .unwrap_or(Value::Null);
    if !input.is_object() {
        input = json!({});
    }
    let Some(object) = input.as_object_mut() else {
        return input;
    };
    let has_path = ["path", "file_path", "filePath", "target_file"]
        .iter()
        .any(|key| {
            object
                .get(*key)
                .and_then(Value::as_str)
                .is_some_and(|value| !value.trim().is_empty())
        });
    if !has_path {
        if let Some(path) = acp_path_from_title(update).or_else(|| acp_path_from_locations(update))
        {
            object.insert("path".to_string(), Value::String(path));
        }
    }
    input
}

fn acp_path_from_title(update: &Value) -> Option<String> {
    let title = update
        .get("title")
        .or_else(|| update.get("name"))
        .and_then(Value::as_str)?;
    let start = title.find('`')?;
    let rest = &title[start + 1..];
    let end = rest.find('`')?;
    let path = rest[..end].trim();
    (!path.is_empty()).then(|| path.to_string())
}

fn acp_path_from_locations(update: &Value) -> Option<String> {
    update
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find_map(|location| {
            location
                .get("path")
                .or_else(|| location.get("uri"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(str::to_string)
        })
}

fn acp_content_text(update: &Value) -> String {
    update
        .get("output")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .or_else(|| {
            update
                .pointer("/content/0/content/text")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            update
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default()
}

const TOOL_RESULT_CHARS: usize = 32_000;
const DIFF_FIELD_KEYS: &[&str] = &["diffString", "diff_string", "diff", "patch", "content"];

pub(crate) fn looks_like_unified_diff(text: &str) -> bool {
    let trimmed = text.trim_start();
    if trimmed.starts_with("diff ")
        || trimmed.starts_with("--- ")
        || trimmed.starts_with("+++ ")
        || trimmed.starts_with("@@ ")
        || trimmed.contains("\n@@ ")
    {
        return true;
    }
    // Cursor 有时不带文件头，只给 `+` / `-` 行。
    let mut seen = 0;
    for line in trimmed.lines().take(8) {
        if line.is_empty() {
            continue;
        }
        seen += 1;
        let marked = line.starts_with('+')
            || line.starts_with('-')
            || line.starts_with(' ')
            || line.starts_with('\\')
            || line.starts_with("@@");
        if !marked {
            return false;
        }
    }
    seen > 0
        && trimmed.lines().any(|line| {
            (line.starts_with('+') && !line.starts_with("+++"))
                || (line.starts_with('-') && !line.starts_with("---"))
        })
}

/// 按完整行留下一段仍能解析的差异。改动不在开头时，从第一处增删和它的 hunk 头开始留。
pub(crate) fn clip_unified_diff(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let is_change = |line: &str| {
        let body = line.trim_end_matches(['\n', '\r']);
        (body.starts_with('+') && !body.starts_with("+++"))
            || (body.starts_with('-') && !body.starts_with("---"))
    };
    let is_file_header = |line: &str| {
        let body = line.trim_end_matches(['\n', '\r']);
        body.starts_with("diff ")
            || body.starts_with("index ")
            || body.starts_with("---")
            || body.starts_with("+++")
    };
    let start = lines.iter().position(|line| is_change(line)).unwrap_or(0);
    // 只留紧挨着改动的两三行上下文。整段前文会把预算吃掉，卡片又看不到增删。
    let mut hunk_at = None;
    let mut context_from = start;
    if start > 0 {
        let mut index = start;
        let mut context_budget = 2;
        while index > 0 {
            let body = lines[index - 1].trim_end_matches(['\n', '\r']);
            if body.starts_with("@@") {
                hunk_at = Some(index - 1);
                break;
            }
            if body.starts_with(' ') || body.is_empty() || body.starts_with('\\') {
                index -= 1;
                // 预算只留给紧挨改动的上下文，更前面的原文继续扫，只为找到 hunk 头。
                if context_budget > 0 {
                    context_from = index;
                    if body.starts_with(' ') {
                        context_budget -= 1;
                    }
                }
                continue;
            }
            break;
        }
    }
    let mut chosen: Vec<&str> = Vec::new();
    let header_end = hunk_at.unwrap_or(context_from);
    for line in lines.iter().take(header_end) {
        if is_file_header(line) {
            chosen.push(*line);
        }
    }
    if let Some(at) = hunk_at {
        chosen.push(lines[at]);
    }
    chosen.extend(lines.iter().skip(context_from).copied());

    let mut out = String::new();
    let mut used = 0usize;
    for line in chosen {
        let len = line.chars().count();
        if used + len > max_chars {
            let room = max_chars - used;
            if room > 0 {
                out.extend(line.chars().take(room));
            }
            break;
        }
        out.push_str(line);
        used += len;
    }
    if out.is_empty() {
        return text.chars().take(max_chars).collect();
    }
    out
}

fn shrink_diff_fields(value: &mut Value, max_chars: usize) {
    fn shrink(value: &mut Value, keys: &[&str], max_chars: usize) {
        let Some(object) = value.as_object_mut() else {
            return;
        };
        for key in keys {
            let Some(text) = object.get(*key).and_then(Value::as_str) else {
                continue;
            };
            if text.chars().count() <= max_chars {
                continue;
            }
            let next = if looks_like_unified_diff(text) {
                clip_unified_diff(text, max_chars)
            } else {
                let cut: String = text.chars().take(max_chars).collect();
                format!("{cut}\n…（内容已截断）")
            };
            object.insert((*key).to_string(), Value::String(next));
        }
    }
    shrink(value, DIFF_FIELD_KEYS, max_chars);
    if let Some(success) = value.get_mut("success") {
        shrink(success, DIFF_FIELD_KEYS, max_chars);
    }
}

fn first_diff_text(value: &Value) -> Option<&str> {
    let success = value.get("success").unwrap_or(value);
    DIFF_FIELD_KEYS.iter().find_map(|key| {
        success
            .get(*key)
            .and_then(Value::as_str)
            .filter(|text| looks_like_unified_diff(text))
            .or_else(|| {
                value
                    .get(*key)
                    .and_then(Value::as_str)
                    .filter(|text| looks_like_unified_diff(text))
            })
    })
}

/// 把结果收进输出预算，同时留下可解析的 `diffString`。直接切 JSON 会让前端画不出差异。
pub(crate) fn fit_diff_result(result: &Value, max_output_chars: usize) -> Value {
    if result.to_string().chars().count() <= max_output_chars {
        return result.clone();
    }
    let mut budget = max_output_chars.saturating_mul(3) / 4;
    if budget == 0 {
        budget = max_output_chars.max(1);
    }
    let mut owned = result.clone();
    shrink_diff_fields(&mut owned, budget);
    while owned.to_string().chars().count() > max_output_chars && budget > 256 {
        budget /= 2;
        owned = result.clone();
        shrink_diff_fields(&mut owned, budget);
    }
    if owned.to_string().chars().count() <= max_output_chars {
        return owned;
    }
    if let Some(diff) = first_diff_text(result) {
        let clipped = clip_unified_diff(diff, 4_000.min(max_output_chars));
        return json!({"success":{"diffString": clipped}});
    }
    owned
}

/// 差异在 `rawOutput` 里。过长时留下一段仍合法的 diff，而不是整段换成省略标记。
fn acp_tool_output(update: &Value) -> String {
    let content = acp_content_text(update);
    let Some(raw) = update.get("rawOutput").filter(|value| !value.is_null()) else {
        return content;
    };
    let value = match raw {
        Value::String(text) => {
            if text.chars().count() <= TOOL_RESULT_CHARS {
                return if text.is_empty() {
                    content
                } else {
                    text.clone()
                };
            }
            match serde_json::from_str::<Value>(text) {
                Ok(value) => value,
                Err(_) if looks_like_unified_diff(text) => {
                    return json!({
                        "success": { "diffString": clip_unified_diff(text, 24_000) }
                    })
                    .to_string();
                }
                Err(_) => return content,
            }
        }
        other => {
            if other.to_string().chars().count() <= TOOL_RESULT_CHARS {
                let rendered = other.to_string();
                return if rendered.is_empty() {
                    content
                } else {
                    rendered
                };
            }
            other.clone()
        }
    };
    let rendered = fit_diff_result(&value, TOOL_RESULT_CHARS).to_string();
    if rendered.is_empty() {
        content
    } else {
        rendered
    }
}

fn emit_acp_update<E: Write>(params: Option<&Value>, events: &mut E) {
    let Some(update) = params.and_then(|params| params.get("update")) else {
        return;
    };
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    match kind.as_str() {
        "agent_message_chunk" | "agentmessagechunk" => {
            let text = update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !text.is_empty() {
                emit(events, json!({"type":"text","text": text}));
            }
        }
        "agent_thought_chunk" | "agentthoughtchunk" => {
            let text = update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !text.is_empty() {
                emit(events, json!({"type":"thinking","thinking": text}));
            }
        }
        "tool_call" | "toolcall" => {
            let call_id = acp_call_id(update);
            // session/load 会把历史工具调用以 replay-* 再放一遍，参数里没有差异。
            // 历史正文在等 load/resume 应答时丢掉，不进这一轮。
            if acp_replay_call(&call_id) {
                return;
            }
            emit(
                events,
                json!({
                "type": "tool_use",
                "id": call_id,
                "name": acp_tool_name(update),
                "input": acp_tool_input(update),
                "status": update.get("status").and_then(Value::as_str).unwrap_or("pending")
                }),
            );
        }
        "tool_call_update" | "toolcallupdate" => {
            let call_id = acp_call_id(update);
            if acp_replay_call(&call_id) {
                return;
            }
            let status = update.get("status").and_then(Value::as_str).unwrap_or("");
            let output = acp_tool_output(update);
            let failed =
                status.eq_ignore_ascii_case("failed") || status.eq_ignore_ascii_case("error");
            let finished = failed || status.eq_ignore_ascii_case("completed");
            let input = acp_tool_input(update);
            let has_input = input.as_object().is_some_and(|object| !object.is_empty());
            let has_name = update.get("title").is_some() || update.get("name").is_some();
            // 完成前把路径并进同一次调用，快照才能赶上写入。空对象不能覆盖已经拿到的参数。
            if has_input || has_name {
                let mut event = json!({
                    "type": "tool_use",
                    "id": call_id,
                    "name": acp_tool_name(update),
                    "status": if status.is_empty() { "pending" } else { status }
                });
                if has_input {
                    event["input"] = input;
                }
                emit(events, event);
            } else if !status.is_empty() && !finished {
                emit(
                    events,
                    json!({
                    "type": "tool_use",
                    "id": call_id,
                    "status": status
                    }),
                );
            }
            // in_progress 带着中间输出时不能当成结果，否则会反复发出 ok 的 tool_result。
            if finished || (status.is_empty() && !output.is_empty()) {
                emit(
                    events,
                    json!({
                    "type": "tool_result",
                    "call_id": call_id,
                    "output": output,
                    "status": if failed { "error" } else { "ok" }
                    }),
                );
            }
        }
        "plan" => emit(
            events,
            json!({
            "type": "plan",
            "input": update.get("entries").cloned().unwrap_or(Value::Null)
            }),
        ),
        "available_commands_update" | "availablecommandsupdate" => emit(
            events,
            json!({
            "type": "commands",
            "input": update.get("availableCommands").or_else(|| update.get("available_commands")).cloned().unwrap_or(Value::Null)
            }),
        ),
        "current_mode_update" | "currentmodeupdate" => emit(
            events,
            json!({
            "type": "mode",
            "content": update.get("currentModeId").or_else(|| update.get("modeId")).and_then(Value::as_str).unwrap_or_default()
            }),
        ),
        _ => {}
    }
}

fn write_rpc<W: Write>(
    stdin: &mut W,
    id: Option<u64>,
    method: &str,
    params: Value,
) -> std::io::Result<()> {
    let mut body = json!({ "jsonrpc": "2.0", "method": method, "params": params });
    if let Some(id) = id {
        body["id"] = json!(id);
    }
    writeln!(stdin, "{body}")?;
    stdin.flush()
}

fn write_result<W: Write>(stdin: &mut W, id: &Value, result: Value) -> std::io::Result<()> {
    let body = json!({ "jsonrpc": "2.0", "id": id, "result": result });
    writeln!(stdin, "{body}")?;
    stdin.flush()
}

fn write_rpc_error<W: Write>(
    stdin: &mut W,
    id: &Value,
    code: i32,
    message: &str,
) -> std::io::Result<()> {
    let body = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } });
    writeln!(stdin, "{body}")?;
    stdin.flush()
}

/// 常驻 CLI 握手等待完整剩余时间，收到其他通知也不能重置截止时间。
pub(crate) fn response_line(
    lines: &Receiver<String>,
    client: &str,
    method: &str,
    deadline: Instant,
) -> Result<String, String> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(format!("{client} {method} 超时"));
    }
    lines.recv_timeout(remaining).map_err(|error| match error {
        RecvTimeoutError::Timeout => format!("{client} {method} 超时"),
        RecvTimeoutError::Disconnected => format!("{client} {method} 应答前输出流已关闭"),
    })
}

/// Cursor `agent acp`：进程留着，下一句只再发一次 `session/prompt`。
pub struct AcpSession {
    stdin: Box<dyn Write + Send>,
    lines: Receiver<String>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
    session_id: Option<String>,
}

#[derive(Debug)]
pub enum AcpTurnEnd {
    Completed,
    Failed(String),
    Stopped,
    TimedOut,
}

struct EventWriter<'a>(&'a Sender<Vec<u8>>);

impl Write for EventWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .send(buf.to_vec())
            .map_err(|_| io::Error::other("event channel closed"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl AcpSession {
    pub fn attach(stdout: ChildStdout, stdin: ChildStdin) -> Self {
        let (tx, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in crate::process::BoundedLines(BufReader::new(stdout)) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            stdin: Box::new(stdin),
            lines,
            reader: Some(reader),
            next_id: 0,
            session_id: None,
        }
    }

    pub fn open(
        &mut self,
        runtime_id: &str,
        mode: RunMode,
        cwd: &str,
        mcp_servers: &[Value],
        resume_id: Option<&str>,
        gate: Option<&PermissionGate>,
        events: &Sender<Vec<u8>>,
    ) -> Result<(), String> {
        if self.session_id.is_some() {
            if let Some(id) = self.session_id.clone() {
                emit(
                    &mut EventWriter(events),
                    json!({"type":"system","session_id": id}),
                );
            }
            return Ok(());
        }
        emit_phase(&mut EventWriter(events), "connecting");
        let initialized = self.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": { "name": "multara", "version": "0.1.0" }
            }),
            HANDSHAKE_TIMEOUT,
            gate,
            events,
        )?;
        if let Some(method_id) = initialized
            .get("authMethods")
            .and_then(Value::as_array)
            .and_then(|methods| {
                methods.iter().find_map(|method| {
                    method
                        .get("id")
                        .or_else(|| method.get("methodId"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
            })
        {
            let _ = self.request(
                "authenticate",
                json!({ "methodId": method_id }),
                HANDSHAKE_TIMEOUT,
                gate,
                events,
            );
        }
        let resume_id = resume_id.map(str::trim).filter(|id| !id.is_empty());
        let mut handshake_error = None;
        let created = resume_id
            .and_then(|session_id| {
                emit_phase(&mut EventWriter(events), "resuming");
                match self.request(
                    "session/load",
                    json!({ "cwd": cwd, "mcpServers": mcp_servers, "sessionId": session_id }),
                    HANDSHAKE_TIMEOUT,
                    gate,
                    events,
                ) {
                    // Cursor 的 load 成功时只回 modes，不带 sessionId。
                    // 不能因此再 session/new，否则历史回放进了正文，会话却是新的。
                    Ok(value) => Some(with_session_id(value, session_id)),
                    Err(error) => {
                        handshake_error = Some(error);
                        None
                    }
                }
            })
            .or_else(|| {
                emit_phase(&mut EventWriter(events), "creating");
                match self.request(
                    "session/new",
                    json!({ "cwd": cwd, "mcpServers": mcp_servers }),
                    HANDSHAKE_TIMEOUT,
                    gate,
                    events,
                ) {
                    Ok(value) => Some(value),
                    Err(error) => {
                        handshake_error = Some(error);
                        None
                    }
                }
            });
        let Some(created) = created else {
            return Err(handshake_error.unwrap_or_else(|| "Cursor 没有建立会话".into()));
        };
        let session_id =
            session_id_of(&created).ok_or_else(|| "Cursor 没有返回会话".to_string())?;
        let mut events_writer = EventWriter(events);
        emit(
            &mut events_writer,
            json!({"type":"system","session_id": session_id}),
        );
        let modes = available_modes(&created);
        emit(
            &mut events_writer,
            json!({"type":"acp_modes","runtimeId": runtime_id, "input": modes}),
        );
        let plan_mode = crate::runtime::find_plan_mode(&modes);
        crate::runtime::cache_acp_plan_mode(runtime_id, plan_mode.as_deref());
        if mode == RunMode::Plan {
            let Some(mode_id) = plan_mode else {
                emit(
                    &mut events_writer,
                    json!({"type":"error","code":MODE_ERROR_CODE,"error":tr!("当前智能体不支持规划模式")}),
                );
                return Err(tr!("当前智能体不支持规划模式"));
            };
            self.request(
                "session/set_mode",
                json!({"sessionId": session_id, "modeId": mode_id}),
                HANDSHAKE_TIMEOUT,
                gate,
                events,
            )?;
        }
        self.session_id = Some(session_id);
        Ok(())
    }

    pub fn turn(
        &mut self,
        prompt: &str,
        gate: Option<&PermissionGate>,
        events: &Sender<Vec<u8>>,
        deadline: Option<Instant>,
        mut stop: impl FnMut() -> bool,
    ) -> AcpTurnEnd {
        let Some(session_id) = self.session_id.clone() else {
            return AcpTurnEnd::Failed("Cursor 会话还没建立".into());
        };
        let id = self.alloc_id();
        if write_rpc(
            &mut self.stdin,
            Some(id),
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": prompt }]
            }),
        )
        .is_err()
        {
            return AcpTurnEnd::Failed("没能把这一轮发给 Cursor".into());
        }
        loop {
            if stop() {
                let _ = write_rpc(
                    &mut self.stdin,
                    None,
                    "session/cancel",
                    json!({ "sessionId": session_id }),
                );
                return AcpTurnEnd::Stopped;
            }
            if deadline.is_some_and(|limit| Instant::now() >= limit) {
                return AcpTurnEnd::TimedOut;
            }
            let value = match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => serde_json::from_str::<Value>(line.trim()).ok(),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return AcpTurnEnd::Failed("Cursor 已退出".into());
                }
            };
            let Some(value) = value else { continue };
            if value.get("method").is_some() {
                let _ =
                    handle_agent_message(&value, &mut self.stdin, &mut EventWriter(events), gate);
                continue;
            }
            if !id_matches(&value, id) {
                continue;
            }
            if value.get("error").is_some() {
                return AcpTurnEnd::Failed(rpc_error_text(&value, "Cursor 这一轮失败"));
            }
            let reason = value
                .pointer("/result/stopReason")
                .and_then(Value::as_str)
                .unwrap_or("");
            if reason.eq_ignore_ascii_case("cancelled") || reason.eq_ignore_ascii_case("canceled") {
                return AcpTurnEnd::Stopped;
            }
            return AcpTurnEnd::Completed;
        }
    }

    pub fn shutdown(mut self) {
        drop(self.stdin);
        if let Some(reader) = self.reader.take() {
            // 脱离进程组的孙进程仍可能握着 stdout；最多等 5 秒，超时就丢下读线程，不让调用方卡死
            let deadline = Instant::now() + Duration::from_secs(5);
            while !reader.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            if reader.is_finished() {
                let _ = reader.join();
            }
        }
    }

    fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        gate: Option<&PermissionGate>,
        events: &Sender<Vec<u8>>,
    ) -> Result<Value, String> {
        let id = self.alloc_id();
        write_rpc(&mut self.stdin, Some(id), method, params).map_err(|error| error.to_string())?;
        let deadline = Instant::now() + timeout;
        loop {
            let line = response_line(&self.lines, "Cursor", method, deadline)?;
            let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if value.get("method").is_some() {
                if suppresses_replay(method) && is_replayed_transcript(&value) {
                    continue;
                }
                let _ =
                    handle_agent_message(&value, &mut self.stdin, &mut EventWriter(events), gate);
                continue;
            }
            if !id_matches(&value, id) {
                continue;
            }
            if value.get("error").is_some() {
                return Err(rpc_error_text(&value, &format!("Cursor {method} 失败")));
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
}

/// `session/load` 和 `session/resume` 在应答前会把上一轮的正文、思考再发一遍。
fn suppresses_replay(method: &str) -> bool {
    matches!(method, "session/load" | "session/resume")
}

fn is_replayed_transcript(value: &Value) -> bool {
    if value.get("method").and_then(Value::as_str) != Some("session/update") {
        return false;
    }
    let kind = value
        .pointer("/params/update/sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace('_', "")
        .to_ascii_lowercase();
    matches!(
        kind.as_str(),
        "agentmessagechunk" | "agentthoughtchunk" | "usermessagechunk"
    )
}

fn with_session_id(mut value: Value, session_id: &str) -> Value {
    if session_id_of(&value).is_some() {
        return value;
    }
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "sessionId".to_string(),
            Value::String(session_id.to_string()),
        );
        return value;
    }
    json!({ "sessionId": session_id })
}

fn session_id_of(value: &Value) -> Option<String> {
    value
        .pointer("/sessionId")
        .or_else(|| value.pointer("/session/id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

fn rpc_error_text(value: &Value, fallback: &str) -> String {
    value
        .pointer("/error/message")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{available_modes, drive, id_matches, reject_option, RunMode};
    use serde_json::json;
    use std::io::Cursor;

    fn run_acp(lines: &[&str]) -> String {
        let stdout = Cursor::new(lines.join("\n").into_bytes());
        let mut stdin = Vec::new();
        let mut events = Vec::new();
        drive(
            "acp",
            "kimi",
            RunMode::Auto,
            stdout,
            &mut stdin,
            "hi",
            "/tmp",
            &mut events,
            None,
            &[],
            None,
        );
        String::from_utf8(events).unwrap()
    }

    #[test]
    fn extracts_modes_only_from_protocol_response() {
        let response: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/plan_subagent/acp_kimi_modes_from_source.json"
        ))
        .unwrap();
        let created = response
            .get("session_new_result_expected")
            .unwrap_or(&response);
        let modes = available_modes(created);
        assert_eq!(
            crate::runtime::find_plan_mode(&modes).as_deref(),
            Some("plan")
        );
        assert!(available_modes(
            &json!({"configOptions":[{"category":"other","options":[{"id":"plan","name":"plan"}]}]})
        )
        .is_empty());
    }

    #[test]
    fn plan_mode_sets_acp_mode_before_prompt() {
        let stdout = Cursor::new(
            [
                r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
                r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1","modes":{"currentModeId":"agent","availableModes":[{"id":"plan","name":"Plan"}]}}}"#,
                r#"{"jsonrpc":"2.0","id":4,"result":{}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"current_mode_update","currentModeId":"plan"}}}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
            ]
            .join("\n")
            .into_bytes(),
        );
        let mut stdin = Vec::new();
        let mut events = Vec::new();
        drive(
            "acp",
            "kimi",
            RunMode::Plan,
            stdout,
            &mut stdin,
            "hi",
            "/tmp",
            &mut events,
            None,
            &[],
            None,
        );
        let requests = String::from_utf8(stdin).unwrap();
        let set_at = requests.find("session/set_mode").unwrap();
        let prompt_at = requests.find("session/prompt").unwrap();
        assert!(set_at < prompt_at);
        assert!(requests.contains(r#""modeId":"plan""#));
    }

    #[test]
    fn matches_numeric_and_string_ids() {
        assert!(id_matches(&json!({"id": 3}), 3));
        assert!(id_matches(&json!({"id": "3"}), 3));
        assert!(!id_matches(&json!({"id": "x3"}), 3));
        assert!(!id_matches(&json!({"method": "a"}), 3));
    }

    #[test]
    fn agent_request_with_id_three_does_not_end_the_turn() {
        let events = run_acp(&[
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":"2","result":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"session/request_permission","params":{"options":[{"optionId":"ok","kind":"allow_once"}],"toolCall":{"title":"Edit"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"still running"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"in_progress","content":[{"text":"partial"}]}}}"#,
            r#"{"jsonrpc":"2.0","id":"3","error":{"message":"prompt too long"}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"after end"}}}}"#,
        ]);
        assert!(events.contains("still running"));
        assert!(!events.contains("after end"));
        assert!(events.contains("session/prompt 失败：prompt too long"));
        assert!(!events.contains("tool_result"));
    }

    #[test]
    fn handshake_error_is_reported() {
        let events = run_acp(&[r#"{"jsonrpc":"2.0","id":1,"error":{"message":"unsupported"}}"#]);
        assert!(events.contains("initialize 失败：unsupported"));
    }

    #[test]
    fn completed_tool_update_becomes_result() {
        let events = run_acp(&[
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"failed","content":[{"text":"boom"}]}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
        ]);
        assert!(events.contains(r#""type":"tool_result""#));
        assert!(events.contains(r#""status":"error""#));
    }

    #[test]
    fn clip_unified_diff_keeps_the_change_after_a_long_preface() {
        let diff = format!(
            "--- a/manifest.json\n+++ b/manifest.json\n@@ -1,3 +1,3 @@\n{}\n-  \"name\": \"old\"\n+  \"name\": \"new\"\n }}\n",
            " \"keep\": true\n".repeat(4_000)
        );
        let clipped = super::clip_unified_diff(&diff, 800);
        assert!(clipped.chars().count() <= 800);
        assert!(clipped.contains("-  \"name\": \"old\""));
        assert!(clipped.contains("+  \"name\": \"new\""));
        assert!(clipped.contains("@@ -1,3 +1,3 @@"));
        assert!(!clipped.contains("diff 过长已省略"));
    }

    #[test]
    fn oversized_acp_diff_keeps_a_visible_prefix() {
        let diff = format!(
            "--- a/manifest.json\n+++ b/manifest.json\n@@ -1,3 +1,3 @@\n {{\n-  \"name\": \"old\"\n+  \"name\": \"new\"\n{}\n }}\n",
            " \"keep\": true\n".repeat(8_000)
        );
        let output = super::acp_tool_output(&json!({
            "rawOutput": {
                "success": {
                    "path": "manifest.json",
                    "diffString": diff,
                }
            }
        }));
        assert!(
            output.chars().count() <= 32_000,
            "len {}",
            output.chars().count()
        );
        let parsed: serde_json::Value = serde_json::from_str(&output).expect("valid json");
        let shown = parsed["success"]["diffString"].as_str().unwrap();
        assert!(shown.contains("-  \"name\": \"old\""));
        assert!(shown.contains("+  \"name\": \"new\""));
        assert!(!shown.contains("diff 过长已省略"));
    }

    #[test]
    fn acp_edit_title_keeps_path_and_raw_diff() {
        let events = run_acp(&[
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"replay-0-1","title":"Edit `src/old.ts`","kind":"edit","rawInput":{}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"call-1\nfc_2","title":"Edit File","kind":"edit","locations":[{"path":"src/a.ts"}]}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"call-1\nfc_2","status":"completed","rawOutput":{"success":{"diffString":"@@ -1 +1 @@\n-a\n+b"}}}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
        ]);
        assert!(!events.contains("replay-0-1"));
        assert!(!events.contains("src/old.ts"));
        assert!(events.contains(r#""name":"Edit""#));
        assert!(events.contains(r#""path":"src/a.ts""#));
        assert!(events.contains("diffString"));
        assert!(events.contains(r#""call_id":"call-1""#));
        assert!(!events.contains("fc_2"));
    }

    #[test]
    fn resume_replay_does_not_become_the_new_answer() {
        let stdout = Cursor::new(
            [
                r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"上次的回答"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","content":{"text":"上次在想"}}}}"#,
                r#"{"jsonrpc":"2.0","id":5,"result":{"modes":{"availableModes":[{"id":"agent","name":"Agent"}]}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"新的回答"}}}}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
            ]
            .join("\n")
            .into_bytes(),
        );
        let mut stdin = Vec::new();
        let mut events = Vec::new();
        drive(
            "acp",
            "kimi",
            RunMode::Auto,
            stdout,
            &mut stdin,
            "hi",
            "/tmp",
            &mut events,
            None,
            &[],
            Some("sess-keep"),
        );
        let requests = String::from_utf8(stdin).unwrap();
        let events = String::from_utf8(events).unwrap();
        assert!(requests.contains("session/resume"));
        assert!(!requests.contains("session/new"));
        assert!(requests.contains("sess-keep"));
        assert!(events.contains(r#""session_id":"sess-keep""#));
        assert!(events.contains("新的回答"));
        assert!(!events.contains("上次的回答"));
        assert!(!events.contains("上次在想"));
        assert_eq!(phases(&events), ["connecting", "resuming", "awaiting"]);
    }

    fn phases(events: &str) -> Vec<String> {
        events
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|value| value["type"] == super::PHASE_EVENT_TYPE)
            .filter_map(|value| value["phase"].as_str().map(str::to_string))
            .collect()
    }

    #[test]
    fn cold_acp_reports_phases_in_order() {
        let events = run_acp(&[
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
        ]);
        assert_eq!(phases(&events), ["connecting", "creating", "awaiting"]);
    }

    #[test]
    fn failed_handshake_stops_at_connecting() {
        let events = run_acp(&[r#"{"jsonrpc":"2.0","id":1,"error":{"message":"unsupported"}}"#]);
        assert_eq!(phases(&events), ["connecting"]);
    }

    #[test]
    fn load_replay_stays_out_of_the_turn_and_keeps_the_session() {
        use std::sync::{Arc, Mutex};

        struct Mem(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Mem {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let (line_tx, lines) = std::sync::mpsc::channel();
        let written = Arc::new(Mutex::new(Vec::new()));
        let mut session = super::AcpSession {
            stdin: Box::new(Mem(written.clone())),
            lines,
            reader: None,
            next_id: 0,
            session_id: None,
        };
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        line_tx
            .send(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#.to_string())
            .unwrap();
        line_tx
            .send(
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"上次的回答"}}}}"#
                    .to_string(),
            )
            .unwrap();
        line_tx
            .send(
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"replay-0-1","title":"Edit `src/old.ts`","kind":"edit","rawInput":{}}}}"#
                    .to_string(),
            )
            .unwrap();
        line_tx
            .send(
                r#"{"jsonrpc":"2.0","id":2,"result":{"modes":{"availableModes":[{"id":"agent","name":"Agent"}]}}}"#
                    .to_string(),
            )
            .unwrap();
        session
            .open(
                "cursor",
                RunMode::Auto,
                "/tmp",
                &[],
                Some("sess-keep"),
                None,
                &event_tx,
            )
            .unwrap();
        assert_eq!(session.session_id.as_deref(), Some("sess-keep"));
        let requests = String::from_utf8(written.lock().unwrap().clone()).unwrap();
        assert!(requests.contains("session/load"));
        assert!(!requests.contains("session/new"));
        line_tx
            .send(
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"新的回答"}}}}"#
                    .to_string(),
            )
            .unwrap();
        line_tx
            .send(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#.to_string())
            .unwrap();
        let end = session.turn("补上 worktree", None, &event_tx, None, || false);
        assert!(matches!(end, super::AcpTurnEnd::Completed));
        drop(event_tx);
        let mut events = String::new();
        while let Ok(chunk) = event_rx.recv() {
            events.push_str(&String::from_utf8_lossy(&chunk));
        }
        assert!(events.contains("新的回答"));
        assert!(events.contains(r#""session_id":"sess-keep""#));
        assert!(!events.contains("上次的回答"));
        assert!(!events.contains("src/old.ts"));
        // 握手阶段由 open 发；awaiting 由 executor 在 turn 前发，不在这里
        assert_eq!(phases(&events), ["connecting", "resuming"]);
    }

    #[test]
    fn fallback_after_timeout_rejects() {
        let params = json!({"options":[
            {"optionId":"yes","kind":"allow_once"},
            {"optionId":"no","kind":"reject_once"}
        ]});
        assert_eq!(reject_option(Some(&params)), "no");
        assert_eq!(reject_option(None), "reject_once");
    }

    fn permission_turn(lines: &[&str]) -> (String, String) {
        let stdout = Cursor::new(lines.join("\n").into_bytes());
        let mut stdin = Vec::new();
        let mut events = Vec::new();
        drive(
            "acp",
            "kimi",
            RunMode::Auto,
            stdout,
            &mut stdin,
            "hi",
            "/tmp",
            &mut events,
            None,
            &[],
            None,
        );
        (
            String::from_utf8(stdin).unwrap(),
            String::from_utf8(events).unwrap(),
        )
    }

    #[test]
    fn auto_approve_answers_without_a_confirmation_card() {
        let (stdin, events) = permission_turn(&[
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#,
            r#"{"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"always","kind":"allow_always"},{"optionId":"no","kind":"reject_once"}],"toolCall":{"title":"Figma MCP PRO-get_figma_data"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"继续"}}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
        ]);
        assert!(stdin.contains(r#""optionId":"always""#));
        assert!(!events.contains(r#""type":"permission""#));
        assert!(events.contains("继续"));
    }

    #[test]
    fn prompt_keeps_the_card_until_the_clicked_option() {
        use std::time::{Duration, Instant};

        let pending = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        let gate = super::PermissionGate {
            prompt: true,
            pending: pending.clone(),
            notify: None,
            on_decided: None,
        };
        let stdout = Cursor::new(
            [
                r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
                r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#,
                r#"{"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"always","kind":"allow_always"},{"optionId":"no","kind":"reject_once"}],"toolCall":{"title":"Figma"}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"等确认之后"}}}}"#,
                r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#,
            ]
            .join("\n")
            .into_bytes(),
        );
        let watcher = {
            let pending = pending.clone();
            std::thread::spawn(move || {
                let start = Instant::now();
                loop {
                    if let Some(sender) = pending
                        .lock()
                        .ok()
                        .and_then(|slots| slots.get("perm-1").cloned())
                    {
                        sender.send("once".to_string()).unwrap();
                        return;
                    }
                    if start.elapsed() > Duration::from_secs(2) {
                        panic!("确认请求没有登记");
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            })
        };
        let mut stdin = Vec::new();
        let mut events = Vec::new();
        drive(
            "acp",
            "kimi",
            RunMode::Auto,
            stdout,
            &mut stdin,
            "hi",
            "/tmp",
            &mut events,
            Some(gate),
            &[],
            None,
        );
        watcher.join().unwrap();
        let stdin = String::from_utf8(stdin).unwrap();
        let events = String::from_utf8(events).unwrap();
        assert!(events.contains(r#""type":"permission""#));
        assert!(stdin.contains(r#""optionId":"once""#));
        assert!(!stdin.contains(r#""optionId":"always""#));
        assert!(events.contains("等确认之后"));
    }
}

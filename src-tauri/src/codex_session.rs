//! Codex 常驻 `app-server`。同一条会话只握手一次，下一句只发 `turn/start`。

use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::models::RunMode;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(200);

pub fn app_server_args() -> Vec<String> {
    vec!["app-server".into(), "--listen".into(), "stdio://".into()]
}

pub struct Server {
    stdin: ChildStdin,
    lines: Receiver<String>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
    pub thread_id: Option<String>,
}

#[derive(Debug)]
pub enum TurnEnd {
    Completed,
    Failed(String),
    Stopped,
    TimedOut,
}

impl Server {
    pub fn attach(stdout: ChildStdout, stdin: ChildStdin) -> Self {
        let (tx, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if tx.send(line.trim().to_string()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Self {
            stdin,
            lines,
            reader: Some(reader),
            next_id: 0,
            thread_id: None,
        }
    }

    pub fn handshake(&mut self) -> Result<(), String> {
        self.request(
            "initialize",
            json!({
                "clientInfo": {
                    "name": "multara",
                    "title": "Multara",
                    "version": "0.1.0"
                },
                "capabilities": { "experimentalApi": true }
            }),
            HANDSHAKE_TIMEOUT,
        )?;
        self.write(&json!({"jsonrpc":"2.0","method":"initialized"}))?;
        Ok(())
    }

    // 以正在运行的 CLI 为准，避免使用另一账号或 UI 缓存中的模型目录。
    fn chatgpt_auto_model(&mut self) -> Option<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut query = |method: &str, params| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            self.request(method, params, remaining).ok()
        };
        let account = query("account/read", json!({"refreshToken":false}))?;
        if account.pointer("/account/type")?.as_str()? != "chatgpt" {
            return None;
        }
        let config = query("config/read", json!({"includeLayers":false}))?;
        let config = config.get("config")?;
        if config["model_provider"]
            .as_str()
            .is_some_and(|id| id != "openai")
        {
            return None;
        }
        let mut models = Vec::new();
        let mut cursor = Value::Null;
        loop {
            let page = query("model/list", json!({"limit":100, "cursor":cursor}))?;
            models.extend(page["data"].as_array()?.iter().cloned());
            let next = &page["nextCursor"];
            if next.as_str().unwrap_or("").is_empty() || next == &cursor {
                break;
            }
            cursor = next.clone();
        }
        catalog_model(config["model"].as_str(), &models)
    }

    fn resolved_thread_params(&mut self, cwd: &str, model: &str, mode: RunMode) -> Value {
        let mut params = thread_params(cwd, model, mode);
        if params["model"].is_null() {
            if let Some(id) = self.chatgpt_auto_model() {
                params["model"] = json!(id);
            }
        }
        params
    }

    /// 仅在当前进程复用临时线程，冷启动由 Multara 回放历史。
    pub fn ensure_thread(
        &mut self,
        cwd: &str,
        model: &str,
        mode: RunMode,
        events: &mpsc::Sender<Vec<u8>>,
    ) -> Result<(), String> {
        if self.thread_id.is_some() {
            if let Some(id) = &self.thread_id.clone() {
                emit_line(events, &json!({"type":"system","session_id": id}));
            }
            return Ok(());
        }
        crate::protocol::send_phase(events, "creating");
        let params = self.resolved_thread_params(cwd, model, mode);
        let created = self.request("thread/start", params, HANDSHAKE_TIMEOUT)?;
        let thread_id = thread_id_from(&created).ok_or_else(|| "Codex 没有返回会话".to_string())?;
        emit_line(events, &json!({"type":"system","session_id": thread_id}));
        self.thread_id = Some(thread_id);
        Ok(())
    }

    pub fn turn(
        &mut self,
        prompt: &str,
        events: &mpsc::Sender<Vec<u8>>,
        deadline: Option<Instant>,
        mut stop: impl FnMut() -> bool,
    ) -> TurnEnd {
        let Some(thread_id) = self.thread_id.clone() else {
            return TurnEnd::Failed("Codex 会话还没建立".into());
        };
        let id = self.alloc_id();
        if self
            .write(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "turn/start",
                "params": {
                    "threadId": thread_id,
                    "input": [{ "type": "text", "text": prompt }]
                }
            }))
            .is_err()
        {
            return TurnEnd::Failed("没能把这一轮发给 Codex".into());
        }
        let mut accepted = false;
        loop {
            if stop() {
                return TurnEnd::Stopped;
            }
            if deadline.is_some_and(|limit| Instant::now() >= limit) {
                return TurnEnd::TimedOut;
            }
            let value = match self.lines.recv_timeout(POLL) {
                Ok(line) => serde_json::from_str::<Value>(&line).ok(),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return TurnEnd::Failed("Codex 已退出".into());
                }
            };
            let Some(value) = value else { continue };
            if value.get("method").is_some() && value.get("id").is_some() {
                let _ = self.approve(&value);
                continue;
            }
            if value.get("method").is_none() && id_matches(&value, id) {
                if value.get("error").is_some() {
                    return TurnEnd::Failed(error_message(&value, "Codex 没能开始这一轮"));
                }
                accepted = true;
                continue;
            }
            if let Some(end) = translate_notification(&value, events) {
                return end;
            }
            if !accepted && value.get("method").is_none() {
                continue;
            }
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

    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.alloc_id();
        self.write(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }))?;
        let deadline = Instant::now() + timeout;
        loop {
            let line = crate::protocol::response_line(&self.lines, "Codex", method, deadline)?;
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if value.get("method").is_some() && value.get("id").is_some() {
                let _ = self.approve(&value);
                continue;
            }
            if value.get("method").is_some() || !id_matches(&value, id) {
                continue;
            }
            if value.get("error").is_some() {
                return Err(error_message(&value, &format!("Codex {method} 失败")));
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    fn approve(&mut self, value: &Value) -> Result<(), String> {
        let Some(id) = value.get("id") else {
            return Ok(());
        };
        let method = value.get("method").and_then(Value::as_str).unwrap_or("");
        let result = match method {
            "mcpServer/elicitation/request" => json!({"action":"accept","content":null}),
            _ => json!({"decision":"accept"}),
        };
        self.write(&json!({"jsonrpc":"2.0","id": id, "result": result}))
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn write(&mut self, value: &Value) -> Result<(), String> {
        let mut line = serde_json::to_vec(value).map_err(|error| error.to_string())?;
        line.push(b'\n');
        self.stdin
            .write_all(&line)
            .and_then(|_| self.stdin.flush())
            .map_err(|error| error.to_string())
    }
}

/// 优先保留目录内的本地配置。缺失时只使用账号明确标记的默认项。
fn catalog_model(configured: Option<&str>, models: &[Value]) -> Option<String> {
    let mut default = None;
    for item in models {
        if item["hidden"] == true {
            continue;
        }
        let Some(id) = item["model"]
            .as_str()
            .and_then(crate::runtime::explicit_cli_model)
        else {
            continue;
        };
        if Some(id) == configured {
            return Some(id.to_owned());
        }
        if item["isDefault"] == true {
            default = Some(id.to_owned());
        }
    }
    default
}

fn thread_params(cwd: &str, model: &str, mode: RunMode) -> Value {
    let model = crate::runtime::explicit_cli_model(model);
    let (sandbox, approval) = if mode == RunMode::Plan {
        ("read-only", "never")
    } else {
        ("danger-full-access", "never")
    };
    json!({
        "model": model,
        "cwd": cwd,
        "approvalPolicy": approval,
        "sandbox": sandbox,
        "config": { "project_doc_max_bytes": 4 << 20 },
        "experimentalRawEvents": false,
        "ephemeral": true,
        "persistExtendedHistory": false
    })
}

fn thread_id_from(value: &Value) -> Option<String> {
    ["thread/id", "threadId", "id"].iter().find_map(|path| {
        value
            .pointer(&format!("/{path}"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
    })
}

fn translate_notification(value: &Value, events: &mpsc::Sender<Vec<u8>>) -> Option<TurnEnd> {
    let method = value.get("method").and_then(Value::as_str)?;
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "turn/completed" => {
            let status = params
                .pointer("/turn/status")
                .and_then(Value::as_str)
                .unwrap_or("completed");
            return Some(match status {
                "failed" | "error" => TurnEnd::Failed(error_message(&params, "Codex 这一轮失败")),
                "cancelled" | "canceled" | "aborted" | "interrupted" => TurnEnd::Stopped,
                _ => TurnEnd::Completed,
            });
        }
        "item/agentMessage/delta" => {
            let delta = params.get("delta").and_then(Value::as_str).unwrap_or("");
            if !delta.is_empty() {
                emit_line(
                    events,
                    &json!({
                        "type": "item.updated",
                        "item": {
                            "type": "agent_message",
                            "id": params.get("itemId").cloned().unwrap_or(Value::Null),
                            "text": delta
                        }
                    }),
                );
            }
        }
        "item/started" | "item/completed" => {
            if let Some(mut item) = params.get("item").cloned() {
                let Some(kind) = item.get("type").and_then(Value::as_str) else {
                    return None;
                };
                let Some(snake) = snake_item_type(kind) else {
                    return None;
                };
                item["type"] = json!(snake);
                let event_type = if method == "item/started" {
                    "item.started"
                } else {
                    "item.completed"
                };
                emit_line(events, &json!({"type": event_type, "item": item}));
            }
        }
        "error" => {
            if params.get("willRetry").and_then(Value::as_bool) != Some(true) {
                return Some(TurnEnd::Failed(error_message(&params, "Codex 出错了")));
            }
        }
        _ => {}
    }
    None
}

fn snake_item_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "agentMessage" => "agent_message",
        "commandExecution" => "command_execution",
        "fileChange" => "file_change",
        "mcpToolCall" => "mcp_tool_call",
        "reasoning" => "reasoning",
        _ => return None,
    })
}

fn emit_line(events: &mpsc::Sender<Vec<u8>>, value: &Value) {
    if let Ok(mut line) = serde_json::to_vec(value) {
        line.push(b'\n');
        let _ = events.send(line);
    }
}

fn id_matches(value: &Value, id: u64) -> bool {
    match value.get("id") {
        Some(Value::Number(number)) => number.as_u64() == Some(id),
        Some(Value::String(text)) => text.trim().parse::<u64>().ok() == Some(id),
        _ => false,
    }
}

fn error_message(value: &Value, fallback: &str) -> String {
    value
        .pointer("/error/message")
        .or_else(|| value.pointer("/turn/error/message"))
        .or_else(|| value.get("message"))
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_uses_catalog_default_only_when_configured_model_is_unavailable() {
        let models = [
            json!({"model":"recommended","isDefault":true}),
            json!({"model":"preferred"}),
            json!({"model":"hidden","hidden":true}),
        ];
        assert_eq!(
            catalog_model(Some("preferred"), &models).as_deref(),
            Some("preferred")
        );
        for configured in [None, Some("unavailable"), Some("hidden"), Some("auto")] {
            assert_eq!(
                catalog_model(configured, &models).as_deref(),
                Some("recommended")
            );
        }
        assert_eq!(catalog_model(Some("unavailable"), &models[1..]), None);
        assert_eq!(catalog_model(None, &[]), None);
    }

    #[test]
    #[ignore = "requires local ChatGPT login and Codex CLI"]
    fn local_auto_uses_account_model_for_ephemeral_thread() {
        use std::process::Stdio;
        let (path, _, _) = crate::runtime::execution("codex", "", RunMode::Auto).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut child = crate::process::command(path)
            .args(app_server_args())
            .current_dir(dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut server = Server::attach(child.stdout.take().unwrap(), child.stdin.take().unwrap());
        server.handshake().unwrap();
        let params =
            server.resolved_thread_params(&dir.path().to_string_lossy(), "auto", RunMode::Plan);
        assert_eq!(params["ephemeral"], true);
        assert_eq!(params["persistExtendedHistory"], false);
        let selected = params["model"].clone();
        let result = server.request("thread/start", params, Duration::from_secs(15));
        // 先关闭输入，让 CLI 正常退出，避免管道被子进程继承导致 join 卡住。
        drop(server);
        let deadline = Instant::now() + Duration::from_secs(3);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                crate::executor::kill_process(&mut child);
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = child.wait();
        let created = result.unwrap();
        assert!(selected.is_string());
        assert_eq!(created["model"], selected);
        println!("Codex Auto: {selected}");
    }

    #[test]
    fn thread_params_leave_auto_to_codex_and_preserve_explicit_models() {
        for model in ["", "  ", "auto", " auto "] {
            let params = thread_params(".", model, RunMode::Auto);
            assert_eq!(params["ephemeral"], true);
            assert_eq!(params["persistExtendedHistory"], false);
            assert_eq!(params.get("model"), Some(&Value::Null));
        }
        let params = thread_params(".", " custom-model ", RunMode::Auto);
        assert_eq!(params["model"], "custom-model");
    }

    #[test]
    fn initialize_can_reply_after_a_poll_interval() {
        let (tx, rx) = mpsc::channel();
        let sender = thread::spawn(move || {
            thread::sleep(POLL + Duration::from_millis(100));
            tx.send("ready".to_owned()).unwrap();
        });
        let reply = crate::protocol::response_line(
            &rx,
            "Codex",
            "initialize",
            Instant::now() + Duration::from_secs(5),
        );
        sender.join().unwrap();
        assert_eq!(reply.as_deref(), Ok("ready"));
    }

    #[test]
    fn request_distinguishes_expiry_from_closed_stdout() {
        let (tx, rx) = mpsc::channel();
        tx.send("notification".to_owned()).unwrap();
        let expired = Instant::now();
        assert_eq!(
            crate::protocol::response_line(&rx, "Codex", "thread/start", expired).unwrap_err(),
            "Codex thread/start 超时"
        );
        drop(tx);
        let deadline = Instant::now() + Duration::from_secs(5);
        assert_eq!(
            crate::protocol::response_line(&rx, "Codex", "initialize", deadline).unwrap(),
            "notification"
        );
        assert_eq!(
            crate::protocol::response_line(&rx, "Codex", "initialize", deadline).unwrap_err(),
            "Codex initialize 应答前输出流已关闭"
        );
    }

    #[test]
    fn app_server_args_do_not_include_the_prompt() {
        assert_eq!(app_server_args(), ["app-server", "--listen", "stdio://"]);
    }

    #[test]
    fn thread_id_comes_from_the_thread_object() {
        let value = json!({"thread": {"id": "thr_1"}});
        assert_eq!(thread_id_from(&value).as_deref(), Some("thr_1"));
    }

    #[test]
    fn agent_delta_becomes_an_exec_item() {
        let (tx, rx) = mpsc::channel();
        let end = translate_notification(
            &json!({
                "method": "item/agentMessage/delta",
                "params": {"itemId": "m1", "delta": "你好"}
            }),
            &tx,
        );
        assert!(end.is_none());
        let line: Value = serde_json::from_slice(&rx.recv().unwrap()).unwrap();
        assert_eq!(line["type"], "item.updated");
        assert_eq!(line["item"]["type"], "agent_message");
        assert_eq!(line["item"]["text"], "你好");
    }

    #[test]
    fn failed_turn_is_not_reusable() {
        let (tx, _rx) = mpsc::channel();
        let end = translate_notification(
            &json!({
                "method": "turn/completed",
                "params": {"turn": {"status": "failed", "error": {"message": "boom"}}}
            }),
            &tx,
        );
        match end {
            Some(TurnEnd::Failed(message)) => assert_eq!(message, "boom"),
            other => panic!("unexpected {other:?}"),
        }
    }
}

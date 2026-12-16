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
    vec![
        "app-server".into(),
        "--listen".into(),
        "stdio://".into(),
    ]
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

    /// 进程刚拉起时恢复上次的 thread；已经在这个进程里就什么都不做。
    pub fn ensure_thread(
        &mut self,
        resume_id: Option<&str>,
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
        let params = thread_params(cwd, model, mode);
        let resumed = resume_id.and_then(|id| {
            let mut resume = params.clone();
            resume["threadId"] = json!(id);
            resume["excludeTurns"] = json!(true);
            self.request("thread/resume", resume, HANDSHAKE_TIMEOUT)
                .ok()
                .filter(|created| thread_id_from(created).is_some())
        });
        let created = if let Some(created) = resumed {
            created
        } else {
            self.request("thread/start", params, HANDSHAKE_TIMEOUT)?
        };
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
            let _ = reader.join();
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
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!("Codex {method} 超时"));
            }
            let line = self
                .lines
                .recv_timeout(remaining.min(POLL))
                .map_err(|_| format!("Codex {method} 没有应答"))?;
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

fn thread_params(cwd: &str, model: &str, mode: RunMode) -> Value {
    let (sandbox, approval) = if mode == RunMode::Plan {
        ("read-only", "never")
    } else {
        ("danger-full-access", "never")
    };
    json!({
        "model": if model.is_empty() { Value::Null } else { json!(model) },
        "cwd": cwd,
        "approvalPolicy": approval,
        "sandbox": sandbox,
        "config": { "project_doc_max_bytes": 4 << 20 },
        "experimentalRawEvents": false,
        "persistExtendedHistory": true
    })
}

fn thread_id_from(value: &Value) -> Option<String> {
    ["thread/id", "threadId", "id"]
        .iter()
        .find_map(|path| {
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
    fn app_server_args_do_not_include_the_prompt() {
        assert_eq!(
            app_server_args(),
            ["app-server", "--listen", "stdio://"]
        );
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

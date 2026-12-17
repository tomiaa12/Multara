use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeModel {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeModels {
    /// 该运行时会不会收到 `--model`；为 false 时填了模型也会被忽略
    pub supported: bool,
    /// cli：从 CLI 实时查询；preset：CLI 不能列举，用官方别名；manual：只能手填
    pub source: &'static str,
    pub models: Vec<RuntimeModel>,
    pub error: Option<String>,
}

/// CLI 查询较慢（cursor 约 3 秒），结果按运行时缓存一段时间
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
/// 没登录或查询失败也短暂记住，免得每次挂载选择器都再起一次 CLI。
const FAILURE_CACHE_TTL: Duration = Duration::from_secs(30);
const LIST_TIMEOUT: Duration = Duration::from_secs(20);

fn cache() -> &'static Mutex<HashMap<String, (Instant, RuntimeModels)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, RuntimeModels)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `since` 为 `Some` 时只要这之后写入的结果（刷新时等到的别人刚查完的那份）。
fn cached(runtime_id: &str, since: Option<Instant>) -> Option<RuntimeModels> {
    let cache = cache().lock().unwrap_or_else(PoisonError::into_inner);
    let (at, models) = cache.get(runtime_id)?;
    let ttl = if models.models.is_empty() {
        FAILURE_CACHE_TTL
    } else {
        CACHE_TTL
    };
    let fresh = at.elapsed() < ttl && since.map_or(true, |since| *at >= since);
    fresh.then(|| models.clone())
}

/// 同步执行器和模型选择器支持的 CLI，避免界面允许选择但启动时丢弃。
pub(crate) fn supports_model(id: &str) -> bool {
    matches!(
        id,
        "cursor"
            | "claude"
            | "codebuddy"
            | "codex"
            | "copilot"
            | "opencode"
            | "codearts"
            | "deveco"
            | "gemini"
            | "qwen"
            | "pi"
            | "omp"
    )
}

pub fn list(runtime_id: &str, refresh: bool) -> RuntimeModels {
    let supported = supports_model(runtime_id);
    let manual = |error| RuntimeModels {
        supported,
        source: "manual",
        models: vec![],
        error,
    };
    if !supported {
        return manual(None);
    }

    // 仅串行化同一 CLI 的请求。切换运行时不必等慢查询结束。
    type Locks = Mutex<HashMap<String, std::sync::Arc<Mutex<()>>>>;
    static LOCKS: OnceLock<Locks> = OnceLock::new();
    let requested = Instant::now();
    let lock = LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(runtime_id.to_owned())
        .or_default()
        .clone();
    let _listing = lock.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hit) = cached(runtime_id, refresh.then_some(requested)) {
        return hit;
    }
    let result = match query_models(runtime_id) {
        Ok(models) if !models.is_empty() => RuntimeModels {
            supported,
            source: "cli",
            models,
            error: None,
        },
        Ok(_) => manual(Some(tr!("未获取到可用模型"))),
        Err(error) => manual(Some(error)),
    };
    cache()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(runtime_id.into(), (Instant::now(), result.clone()));
    result
}

use serde_json::{json, Value};
use std::{
    io::{BufReader, Write},
    path::Path,
    process::Stdio,
    sync::mpsc,
    thread,
};

fn query_models(id: &str) -> Result<Vec<RuntimeModel>, String> {
    let (path, _, _) = crate::runtime::execution(id, "", crate::models::RunMode::Auto)?;
    let mut models = match id {
        "cursor" => parse_cursor_models(&run_with_timeout(&path, &["--list-models"])?),
        "opencode" => parse_lines(&run_with_timeout(&path, &["models"])?, false),
        "pi" => parse_lines(&run_with_timeout(&path, &["--list-models"])?, true),
        "omp" => parse_lines(&run_with_timeout(&path, &["models"])?, true),
        "codex" => query_protocol(&path, id, &["app-server", "--listen", "stdio://"])?,
        "claude" => query_protocol(
            &path,
            id,
            &[
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--strict-mcp-config",
                "--no-session-persistence",
            ],
        )?,
        "gemini" | "qwen" | "copilot" => query_protocol(&path, id, &["--acp"])?,
        _ => {
            // 不向未知版本发送可能被解释成聊天内容的子命令。
            let help = run_with_timeout(&path, &["--help"])?;
            let flag = |name: &str| {
                help.split_whitespace()
                    .any(|s| s.trim_end_matches(',') == name)
            };
            if flag("--list-models") {
                let text = run_with_timeout(&path, &["--list-models"])?;
                let parsed = parse_cursor_models(&text);
                if parsed.is_empty() {
                    parse_lines(&text, false)
                } else {
                    parsed
                }
            } else if flag("--acp") {
                query_protocol(&path, id, &["--acp"])?
            } else {
                vec![]
            }
        }
    };
    let mut seen = std::collections::HashSet::new();
    models.retain(|m| {
        !m.id.is_empty()
            && !m.id.starts_with('-')
            && !m.id.contains(char::is_whitespace)
            && seen.insert(m.id.clone())
    });
    Ok(models)
}

fn parse_lines(text: &str, table: bool) -> Vec<RuntimeModel> {
    let mut rows = false;
    strip_ansi(text)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let first = fields.next()?;
            let id = if table {
                if first.eq_ignore_ascii_case("provider") {
                    rows = true;
                    return None;
                }
                if rows && !first.contains('/') {
                    let name = fields.next()?;
                    if fields.next().is_none()
                        || !first.starts_with(char::is_alphanumeric)
                        || !name.starts_with(char::is_alphanumeric)
                    {
                        return None;
                    }
                    format!("{first}/{name}")
                } else {
                    first.to_owned()
                }
            } else {
                if fields.next().is_some() {
                    return None;
                }
                first.to_owned()
            };
            let (provider, name) = id.split_once('/')?;
            if provider.is_empty() || name.is_empty() || id.contains("://") {
                return None;
            }
            Some(RuntimeModel {
                label: id.clone(),
                id,
            })
        })
        .collect()
}

fn parse_models(data: &Value) -> Vec<RuntimeModel> {
    data.as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            if item["hidden"] == true {
                return None;
            }
            let id = ["model", "modelId", "value", "id"]
                .iter()
                .find_map(|key| item[*key].as_str())
                .or_else(|| item.as_str())?
                .trim();
            if id.is_empty() || id == "default" {
                return None;
            }
            let label = ["displayName", "name", "label"]
                .iter()
                .find_map(|key| item[*key].as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(id);
            Some(RuntimeModel {
                id: id.into(),
                label: label.into(),
            })
        })
        .collect()
}

fn acp_models(result: &Value) -> Vec<RuntimeModel> {
    let mut models = parse_models(&result["models"]["availableModels"]);
    if let Some(options) = result["configOptions"].as_array() {
        for option in options {
            if option["category"] == "model" || option["id"] == "model" {
                models.extend(parse_models(&option["options"]));
                for group in option["options"].as_array().into_iter().flatten() {
                    models.extend(parse_models(&group["options"]));
                }
            }
        }
    }
    models
}

// 只处理列表应答，不走聊天的工具授权或消息发送逻辑。
struct Probe {
    input: std::process::ChildStdin,
    lines: mpsc::Receiver<String>,
    deadline: Instant,
}

impl Probe {
    fn send(&mut self, message: Value) -> Result<(), String> {
        writeln!(self.input, "{message}").map_err(|e| e.to_string())
    }

    fn request(&mut self, message: Value) -> Result<Value, String> {
        let id = message.get("id").cloned();
        self.send(message)?;
        loop {
            let line = crate::protocol::response_line(&self.lines, "CLI", "models", self.deadline)?;
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(id) = &id {
                if msg.get("method").is_some() || msg.get("id") != Some(id) {
                    continue;
                }
                return msg
                    .get("result")
                    .cloned()
                    .ok_or_else(|| tr!("查询模型列表失败"));
            }
            if msg["type"] == "control_response" && msg["response"]["request_id"] == "models" {
                return Ok(msg["response"]["response"].clone());
            }
        }
    }

    fn models(&mut self, id: &str, cwd: &Path) -> Result<Vec<RuntimeModel>, String> {
        if id == "claude" {
            let result = self.request(json!({"type":"control_request","request_id":"models","request":{"subtype":"initialize"}}))?;
            return Ok(parse_models(&result["models"]));
        }
        let codex = id == "codex";
        let client = json!({"name":"multara","version":env!("CARGO_PKG_VERSION")});
        let init = if codex {
            json!({"clientInfo":client})
        } else {
            json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":client})
        };
        self.request(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":init}))?;
        if !codex {
            let result = self.request(json!({"jsonrpc":"2.0","id":2,"method":"session/new",
                "params":{"cwd":cwd,"mcpServers":[]}}))?;
            return Ok(acp_models(&result));
        }
        self.send(json!({"jsonrpc":"2.0","method":"initialized"}))?;
        let mut models = vec![];
        let mut cursor = Value::Null;
        for request_id in 2..=21 {
            let page = self.request(
                json!({"jsonrpc":"2.0","id":request_id,"method":"model/list",
                "params":{"limit":100,"cursor":cursor}}),
            )?;
            models.extend(parse_models(&page["data"]));
            let next = &page["nextCursor"];
            if next.as_str().unwrap_or("").is_empty() || next == &cursor {
                break;
            }
            cursor = next.clone();
        }
        Ok(models)
    }
}

fn query_protocol(path: &Path, id: &str, args: &[&str]) -> Result<Vec<RuntimeModel>, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut command = crate::process::command(path);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .args(args)
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let (tx, lines) = mpsc::sync_channel(16);
    let stdout = child.stdout.take().unwrap();
    thread::spawn(move || {
        for line in crate::process::BoundedLines(BufReader::new(stdout)) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut probe = Probe {
        input: child.stdin.take().unwrap(),
        lines,
        deadline: Instant::now() + LIST_TIMEOUT,
    };
    let result = probe.models(id, dir.path());
    drop(probe);
    for _ in 0..25 {
        if let Ok(Some(_)) = child.try_wait() {
            return result;
        }
        thread::sleep(Duration::from_millis(20));
    }
    crate::executor::kill_process(&mut child);
    let _ = child.wait();
    result
}

fn run_with_timeout(path: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = crate::process::command(path);
    command.args(args).current_dir(std::env::temp_dir());
    let output = crate::runtime::output_with_timeout(&mut command, LIST_TIMEOUT)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| tr!("查询模型列表超时"))?;
    if !output.status.success() {
        return Err(tr!("查询模型列表失败"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            // CSI 序列：ESC [ ... 终止字节（@ 到 ~）
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            continue;
        }
        // 输出里夹带零宽字符（如 U+200B），去掉以免显示和比较出问题
        if matches!(ch, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}') {
            continue;
        }
        out.push(ch);
    }
    out
}

/// 解析 `cursor-agent --list-models`：每行 `id - 显示名`，首行是标题
fn parse_cursor_models(text: &str) -> Vec<RuntimeModel> {
    strip_ansi(text)
        .lines()
        .filter_map(|line| {
            let (id, label) = line.trim().split_once(" - ")?;
            let id = id.trim();
            if id.is_empty() || id.contains(char::is_whitespace) {
                return None;
            }
            let label = label
                .replace("(current, default)", "")
                .replace("(current)", "")
                .replace("(default)", "");
            let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(RuntimeModel {
                id: id.to_string(),
                label: if label.is_empty() {
                    id.to_string()
                } else {
                    label
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cursor_model_list() {
        let text = "Available models\n\nauto - Auto (current, default)\ngpt-5.2 - GPT-5.2\n\u{1b}[2mgrok-4.7-low-fast - Grok 4.7  Low Fast\u{200b}\u{200b}\u{1b}[0m\n";
        let models = parse_cursor_models(text);
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].id, "auto");
        assert_eq!(models[0].label, "Auto");
        assert_eq!(models[2].id, "grok-4.7-low-fast");
        assert_eq!(models[2].label, "Grok 4.7 Low Fast");
    }

    #[test]
    fn only_model_aware_runtimes_are_supported() {
        assert!(supports_model("claude"));
        assert!(supports_model("codex"));
        assert!(!list("unknown", false).supported);
    }

    #[test]
    fn parses_model_ids_separately_from_labels() {
        let models = parse_models(&json!([
            {"id":"row","model":"real","displayName":"Display"},
            {"value":"opus[1m]","displayName":"Opus"},
            {"model":"private","hidden":true}, {"value":"default"}, {}
        ]));
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "real");
        assert_eq!(models[0].label, "Display");
        assert_eq!(models[1].id, "opus[1m]");
    }

    #[test]
    fn reads_acp_model_options_only() {
        let models = acp_models(
            &json!({"models":{"availableModels":[{"modelId":"one","name":"First"}]},
            "configOptions":[{"category":"mode","options":[{"value":"agent"}]},
                {"category":"model","options":[{"group":"vendor","options":[{"value":"two","name":"Second"}]}]}]}),
        );
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].id, "two");
    }

    #[test]
    fn reads_provider_qualified_names() {
        assert_eq!(
            parse_lines("provider model context\nabc test 128K", true)[0].id,
            "abc/test"
        );
        assert_eq!(
            parse_lines("heading\nabc/test\nhttps://example.com", false).len(),
            1
        );
    }

    #[test]
    #[ignore = "requires locally installed CLIs"]
    fn local_model_list() {
        for id in ["codex", "claude"] {
            let result = list(id, true);
            println!("{id}: {} models", result.models.len());
            assert!(!result.models.is_empty(), "{id}: {:?}", result.error);
        }
    }
}

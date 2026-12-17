use std::{
    collections::{HashMap, HashSet},
    io::{BufReader, Read, Write},
    process::{Child, ChildStdin, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc, Arc, Condvar, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::process::Command;

use chrono::Utc;
use regex::Regex;
use rusqlite::params;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    builtin_agents, builtin_skills, cli, conversation,
    database::{ActiveRun, AppState},
    models::{RunEvent, RunMode, TimelineItem},
    resources, runtime, runtime_brief, session, snapshot,
    usage::{TokenUsage, UsageAccumulator},
};

/// `spawn_run` 退出时把监督标记清掉。panic 也会走 Drop，轮询线程据此收尸。
struct SupervisorGuard(Arc<AtomicBool>);

impl Drop for SupervisorGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Clone)]
struct QueuedRun {
    id: String,
    session_id: String,
    turn_id: Option<String>,
    agent_id: String,
    runtime_id: String,
    assignment: String,
    instructions: String,
    model: String,
    user_message_id: Option<String>,
    agent_name: String,
    system_key: Option<String>,
    mode: RunMode,
}

#[derive(Clone, Debug, PartialEq)]
struct NormalizedEvent {
    event_type: &'static str,
    call_id: Option<String>,
    tool: Option<String>,
    content: Option<String>,
    input: Option<Value>,
    output: Option<String>,
    replaces_final_text: bool,
    parent_call_id: Option<String>,
    status: Option<String>,
    /// MCP 工具的原始结果（见 `mcp_result_json`）
    output_json: Option<Value>,
}

fn session_lead(app: &AppHandle, run: &QueuedRun) -> bool {
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return false;
    };
    let parent_run: bool = db
        .query_row(
            "SELECT parent_run_id IS NOT NULL FROM agent_runs WHERE id=?1",
            [&run.id],
            |row| row.get(0),
        )
        .unwrap_or(true);
    runtime_brief::session_is_lead(&db, &run.session_id, &run.agent_id, parent_run).unwrap_or(false)
}

pub fn dispatch(app: AppHandle) {
    thread::spawn(move || dispatch_pending(app));
}

pub fn start_poller(app: AppHandle) {
    thread::spawn(move || loop {
        thread::sleep(Duration::from_secs(2));
        reap_orphaned_runs(&app);
        dispatch_pending(app.clone());
    });
}

/// 监督线程已经不在，但子进程还挂在 `active_runs` 里。此时不能再等它自己 `finish`。
fn reap_orphaned_runs(app: &AppHandle) {
    let orphans: Vec<(String, Arc<Mutex<Child>>)> = {
        let state = app.state::<AppState>();
        let Ok(active) = state.active_runs.lock() else {
            return;
        };
        active
            .iter()
            .filter(|(_, run)| !run.supervisor_alive.load(Ordering::SeqCst))
            .map(|(id, run)| (id.clone(), run.child.clone()))
            .collect()
    };
    for (id, child) in orphans {
        let exit = child
            .lock()
            .ok()
            .and_then(|mut process| match process.try_wait() {
                Ok(Some(status)) => status.code(),
                Ok(None) => {
                    kill_process(&mut process);
                    process.wait().ok().and_then(|status| status.code())
                }
                Err(_) => None,
            });
        if let Ok(mut active) = app.state::<AppState>().active_runs.lock() {
            active.remove(&id);
        }
        let Ok((_, run)) = load_run(app, &id) else {
            continue;
        };
        let detail = match exit {
            Some(code) => tr!("运行时已退出，退出码 {code}", code = code),
            None => tr!("运行时已退出"),
        };
        crate::diag::write(&format!("REAP orphan {id} {detail}"));
        finish(app, &run, "failed", "", Some(detail));
    }
}

pub fn generate_chat_title(
    app: &AppHandle,
    prompt: &str,
    source: &HelperSource,
) -> Result<String, String> {
    let clipped: String = prompt.chars().take(800).collect();
    let instruction = tr!(
        "下面是用户的提问，请生成对应的标题。\
         只输出标题本身，不要引号、句号、解释或 Markdown。\
         中文不超过 16 个字，英文不超过 6 个单词。\
         无法根据提问生成标题时，直接输出用户的提问。\n\n\
         用户的提问：\n{clipped}",
        clipped = clipped
    );
    // 对话回合已经占着运行时，再拉起一次 CLI 经常超过 8 秒。
    let title = generate_plain_line(
        app,
        &instruction,
        &tr!("对话标题"),
        Duration::from_secs(45),
        Some(source),
    )?;
    let title = title
        .trim_matches(|ch: char| {
            matches!(ch, '"' | '\'' | '“' | '”' | '‘' | '’' | '。' | '！' | '!')
        })
        .trim();
    if title.is_empty() || title_echoes_instruction(title) {
        return Err(tr!("运行时没有生成对话标题"));
    }
    Ok(title.chars().take(24).collect())
}

/// 模型把「生成标题」这句说明复述出来时，不当成标题。调用方会退回用户的提问。
fn title_echoes_instruction(title: &str) -> bool {
    let folded: String = title
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>()
        .replace('的', "")
        .replace("一个", "")
        .to_lowercase();
    let mentions_title = folded.contains("标题") || folded.contains("title");
    let mentions_generate = folded.contains("生成")
        || folded.contains("產生")
        || folded.contains("产生")
        || folded.contains("generate");
    mentions_title && mentions_generate && folded.chars().count() <= 24
}

#[cfg(test)]
mod title_echo_tests {
    use super::title_echoes_instruction;

    #[test]
    fn instruction_paraphrase_is_not_a_title() {
        assert!(title_echoes_instruction("生成简短对话标题"));
        assert!(title_echoes_instruction("请生成对应的标题"));
        assert!(title_echoes_instruction("Generate a short title"));
        assert!(!title_echoes_instruction("在"));
        assert!(!title_echoes_instruction("开通后状态页误展示"));
    }
}

/// 分支名 / Commit 生成：智能体或自定义 Chat Completions。
pub struct HelperSource {
    pub mode: String,
    pub agent_id: String,
    pub api_url: String,
    pub api_model: String,
    pub api_key: String,
}

pub fn generate_commit_message(
    app: &AppHandle,
    diff: &str,
    extra_prompt: &str,
    source: &HelperSource,
    locale: &str,
) -> Result<String, String> {
    let rules = extra_prompt.trim();
    let using_default = rules.is_empty();
    let rules_text = if using_default {
        crate::app_locale::default_commit_prompt(locale)
    } else {
        rules
    };
    let prompt = format!(
        "{rules_text}\n\n{}{diff}",
        crate::app_locale::commit_diff_wrapper(locale),
    );
    let message = generate_plain_line(
        app,
        &prompt,
        &tr!("提交信息"),
        Duration::from_secs(60),
        Some(source),
    )?;
    let conventional = [
        "feat", "fix", "refactor", "docs", "test", "chore", "perf", "build", "ci", "style",
        "revert",
    ]
    .iter()
    .any(|prefix| {
        message.starts_with(&format!("{prefix}:")) || message.starts_with(&format!("{prefix}("))
    });
    // 默认规则要求 Conventional Commit；自定义提示词时不再强行加 chore:
    let message = if using_default && !conventional {
        format!("chore: {message}")
    } else {
        message.to_string()
    };
    Ok(message.chars().take(120).collect())
}

/// 用自定义提示词让运行时起一个分支名。空提示词不走这里，由前端按前缀本地拼接。
pub fn generate_branch_name(
    app: &AppHandle,
    requirement: &str,
    prefix: &str,
    prompt: &str,
    source: &HelperSource,
    locale: &str,
) -> Result<String, String> {
    let instruction = format!(
        "{prompt}{}",
        crate::app_locale::branch_name_wrapper(locale, prefix, requirement)
    );
    generate_plain_line(
        app,
        &instruction,
        &tr!("分支名"),
        Duration::from_secs(45),
        Some(source),
    )
}

fn generate_plain_line(
    app: &AppHandle,
    prompt: &str,
    label: &str,
    timeout: Duration,
    source: Option<&HelperSource>,
) -> Result<String, String> {
    let text = match source {
        Some(src) if src.mode.trim() == "api" => {
            generate_text_via_api(prompt, label, timeout, src)?
        }
        Some(src) => {
            let agent_id = src.agent_id.trim();
            generate_text(
                app,
                prompt,
                label,
                timeout,
                if agent_id.is_empty() {
                    None
                } else {
                    Some(agent_id)
                },
            )?
        }
        None => generate_text(app, prompt, label, timeout, None)?,
    };
    let line = text
        .trim_matches('`')
        .trim_matches('"')
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    if line.is_empty() {
        return Err(tr!("运行时没有生成{label}", label = label));
    }
    Ok(line)
}

fn chat_completions_url(raw: &str) -> String {
    let url = raw.trim().trim_end_matches('/');
    if url.ends_with("/chat/completions") {
        url.to_string()
    } else {
        format!("{url}/chat/completions")
    }
}

fn message_content_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    out.push_str(text);
                }
            }
            if out.is_empty() {
                None
            } else {
                Some(out)
            }
        }
        _ => None,
    }
}

pub(crate) fn generate_text_via_api(
    prompt: &str,
    label: &str,
    timeout: Duration,
    source: &HelperSource,
) -> Result<String, String> {
    let url = chat_completions_url(&source.api_url);
    if url.is_empty() || url == "/chat/completions" {
        return Err(tr!("请先填写 API URL"));
    }
    let model = source.api_model.trim();
    if model.is_empty() {
        return Err(tr!("请先填写模型"));
    }
    let api_key = source.api_key.trim();
    if api_key.is_empty() {
        return Err(tr!("请先填写 API Key"));
    }
    let body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": prompt }],
        "temperature": 0.2,
    })
    .to_string();
    let response = crate::http_client::request(
        "POST",
        &url,
        &[
            ("Content-Type".into(), "application/json".into()),
            ("Authorization".into(), format!("Bearer {api_key}")),
            ("Accept".into(), "application/json".into()),
        ],
        Some(&body),
        timeout.as_secs().max(1) as u32,
    )?;
    if !(200..300).contains(&response.status) {
        return Err(tr!(
            "生成{label}失败（HTTP {status}）：{detail}",
            label = label,
            status = response.status,
            detail = truncate_error(response.body.trim(), 1_000)
        ));
    }
    let parsed: Value = serde_json::from_str(&response.body)
        .map_err(|error| tr!("接口返回无法解析：{error}", error = error))?;
    let content = parsed
        .pointer("/choices/0/message/content")
        .and_then(message_content_text)
        .or_else(|| {
            parsed
                .pointer("/choices/0/text")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let content = content.trim();
    if content.is_empty() {
        return Err(tr!("接口没有生成{label}", label = label));
    }
    Ok(content.to_string())
}

/// 让运行时根据需求写一份 SKILL.md。
pub fn generate_skill_markdown(app: &AppHandle, requirement: &str) -> Result<String, String> {
    let prompt = tr!(
        "根据下面的需求写一个 Agent Skill 的完整 SKILL.md。要求：\n\
1. 以 YAML frontmatter 开头，包含 name（小写英文、数字和连字符）和 description（一句话说明做什么、什么时候用）。\n\
2. 正文用 Markdown 写清楚适用场景、具体步骤和注意事项，语言与需求一致。\n\
3. 只输出 SKILL.md 的内容，不要用代码块包裹，不要解释，不要调用工具。\n\n\
需求：{requirement}",
        requirement = requirement.trim()
    );
    let text = generate_text(app, &prompt, "Skill", Duration::from_secs(180), None)?;
    let text = text.trim();
    let text = text
        .strip_prefix("```markdown")
        .or_else(|| text.strip_prefix("```md"))
        .or_else(|| text.strip_prefix("```"))
        .map(|rest| rest.trim_end().trim_end_matches("```").trim())
        .unwrap_or(text);
    let start = text.find("---").unwrap_or(0);
    Ok(text[start..].trim().to_string())
}

pub(crate) fn generate_text(
    app: &AppHandle,
    prompt: &str,
    label: &str,
    timeout: Duration,
    preferred_agent_id: Option<&str>,
) -> Result<String, String> {
    let agents = {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        let mut statement = db
            .prepare(
                "SELECT id, runtime_id, instructions, model, name, system_key
                 FROM agents ORDER BY id",
            )
            .map_err(|error| error.to_string())?;
        let agents = statement
            .query_map([], |row| {
                Ok(QueuedRun {
                    id: "commit-message".to_string(),
                    session_id: "commit-message".to_string(),
                    turn_id: None,
                    agent_id: row.get(0)?,
                    runtime_id: row.get(1)?,
                    assignment: String::new(),
                    instructions: row.get(2)?,
                    model: row.get(3)?,
                    user_message_id: None,
                    agent_name: row.get(4)?,
                    system_key: row.get(5)?,
                    mode: RunMode::Auto,
                })
            })
            .map_err(|error| error.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|error| error.to_string())?;
        agents
    };
    let preferred = preferred_agent_id
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let mut selected = None;
    if let Some(id) = preferred {
        let mut agent = agents
            .into_iter()
            .find(|agent| agent.agent_id == id)
            .ok_or_else(|| tr!("找不到指定的智能体：{id}", id = id))?;
        agent.assignment = prompt.to_string();
        let execution = execution_for(app, &agent, prompt)
            .map_err(|_| tr!("指定的智能体暂时不可用：{id}", id = id))?;
        selected = Some((agent, execution));
    } else {
        for mut agent in agents {
            agent.assignment = prompt.to_string();
            if let Ok(execution) = execution_for(app, &agent, prompt) {
                selected = Some((agent, execution));
                break;
            }
        }
    }
    let (agent, (program, args, _)) =
        selected.ok_or_else(|| tr!("没有可用的智能体运行时来生成{label}", label = label))?;
    let provider = provider_for(app, &agent.runtime_id);
    let final_args = apply_options(
        replace_assignment(args, &prompt, &prompt),
        &provider,
        &agent.model,
        &[],
        None,
    );
    // 保留运行时的免确认参数。去掉之后 CLI 会弹出权限确认，提交信息就生成不出来。
    let prompt_via_stdin = runtime::prompt_via_stdin(&provider);
    let mut command = crate::process::command(program);
    crate::cli_history::configure(app, &provider, &mut command)?;
    command
        .args(final_args)
        .current_dir(std::env::temp_dir())
        .env("CI", "1")
        .stdin(if prompt_via_stdin {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|error| {
        tr!(
            "启动{label}生成器失败：{error}",
            label = label,
            error = error
        )
    })?;
    // 先起读线程再写 stdin：大提示词时子进程边读边写，先写后读会互相卡死。
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_reader = thread::spawn(move || read_capped(stdout));
    let stderr_reader = thread::spawn(move || read_capped(stderr));
    let stdin_writer = prompt_via_stdin.then(|| {
        let stdin = child.stdin.take();
        let payload = runtime::stdin_prompt(&provider, prompt).unwrap_or_default();
        thread::spawn(move || {
            stdin
                .ok_or_else(|| tr!("运行时标准输入不可用"))?
                .write_all(&payload)
                .map_err(|error| error.to_string())
        })
    });
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() > timeout {
            kill_process(&mut child);
            timed_out = true;
            break child.wait().map_err(|error| error.to_string())?;
        }
        thread::sleep(GENERATE_POLL_INTERVAL);
    };
    let deadline = Instant::now() + READER_JOIN_TIMEOUT;
    let drained = wait_until_finished(&stdout_reader, deadline)
        && wait_until_finished(&stderr_reader, deadline);
    // 进程组里残留的孙进程（握着管道、或单纯没退出）一并清掉。
    kill_process_group(child.id());
    if !drained {
        crate::diag::write(&format!(
            "GENERATE {label} readers stuck, process group killed"
        ));
    }
    let grace = Instant::now() + READER_KILL_GRACE;
    let stdout = finish_reader(stdout_reader, grace);
    let stderr = finish_reader(stderr_reader, grace);
    if timed_out {
        return Err(tr!("生成{label}超时", label = label));
    }
    let stdin_error = stdin_writer
        .filter(|writer| writer.is_finished())
        .and_then(|writer| writer.join().ok())
        .and_then(Result::err);
    if let Some(error) = stdin_error {
        return Err(tr!(
            "发送{label}提示失败：{error}",
            label = label,
            error = error
        ));
    }
    if !status.success() {
        let raw = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        let detail = if raw.is_empty() {
            "进程已退出，但没有输出".to_string()
        } else {
            truncate_error(raw, 1_000)
        };
        return Err(tr!(
            "生成{label}失败：{detail}",
            label = label,
            detail = detail
        ));
    }
    let mut message = String::new();
    for line in stdout.lines() {
        for event in normalize_runtime_line(&provider, line, false) {
            if event.event_type != "text" {
                continue;
            }
            if event.replaces_final_text {
                message.clear();
            }
            if let Some(content) = event.content {
                message.push_str(&content);
            }
        }
    }
    let message = message.trim();
    if message.is_empty() {
        return Err(tr!("运行时没有生成{label}", label = label));
    }
    Ok(message.to_string())
}

fn drive_output(
    stream: impl Read,
    provider: &str,
    progress: Option<tauri::ipc::Channel<TimelineItem>>,
) -> (String, String) {
    let mut text = String::new();
    let mut error = String::new();
    let mut seq = 0;
    for line in crate::process::BoundedLines(BufReader::new(stream)) {
        for event in normalize_runtime_line(provider, &line, false) {
            match event.event_type {
                "text" => {
                    if event.replaces_final_text {
                        text.clear();
                    }
                    if text.len() < crate::process::MAX_LINE_BYTES {
                        text.push_str(event.content.as_deref().unwrap_or_default());
                    }
                }
                "error" => {
                    error = event.content.unwrap_or_default();
                    continue;
                }
                "tool_use" | "tool_result" => {}
                _ => continue,
            }
            if let Some(channel) = &progress {
                seq += 1;
                let mut item = timeline_item(seq, event);
                item.output_json = None;
                item.output = item.output.map(|s| truncate_and_redact(&s, 4096));
                let _ = channel.send(item);
            }
        }
    }
    (text.trim().to_owned(), error)
}

/// 用和聊天相同的运行时启动一次测试。工作目录里写报告，子进程继承网页通道端口，因此能调用 `multara web` / `multara device`。
pub(crate) fn drive_agent(
    app: &AppHandle,
    prompt: &str,
    cwd: &std::path::Path,
    timeout: Duration,
    preferred_agent_id: Option<&str>,
    web_port: u16,
    progress: Option<tauri::ipc::Channel<TimelineItem>>,
) -> Result<String, String> {
    let label = "测试";
    let agents = {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        let mut statement = db
            .prepare(
                "SELECT id, runtime_id, instructions, model, name, system_key
                 FROM agents ORDER BY id",
            )
            .map_err(|error| error.to_string())?;
        let agents = statement
            .query_map([], |row| {
                Ok(QueuedRun {
                    id: "test-drive".to_string(),
                    session_id: "test-drive".to_string(),
                    turn_id: None,
                    agent_id: row.get(0)?,
                    runtime_id: row.get(1)?,
                    assignment: String::new(),
                    instructions: row.get(2)?,
                    model: row.get(3)?,
                    user_message_id: None,
                    agent_name: row.get(4)?,
                    system_key: row.get(5)?,
                    mode: RunMode::Auto,
                })
            })
            .map_err(|error| error.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|error| error.to_string())?;
        agents
    };
    let preferred = preferred_agent_id
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let mut selected = None;
    if let Some(id) = preferred {
        let mut agent = agents
            .into_iter()
            .find(|agent| agent.agent_id == id)
            .ok_or_else(|| tr!("找不到指定的智能体：{id}", id = id))?;
        agent.assignment = prompt.to_string();
        let execution = execution_for(app, &agent, prompt)
            .map_err(|_| tr!("指定的智能体暂时不可用：{id}", id = id))?;
        selected = Some((agent, execution));
    }
    let (agent, (program, args, _)) =
        selected.ok_or_else(|| tr!("没有可用的智能体运行时来生成{label}", label = label))?;
    let provider = provider_for(app, &agent.runtime_id);
    let final_args = apply_options(
        replace_assignment(args, &prompt, &prompt),
        &provider,
        &agent.model,
        &[],
        None,
    );
    let prompt_via_stdin = runtime::prompt_via_stdin(&provider);
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
    {
        let mut combined = dir.into_os_string();
        combined.push(if cfg!(windows) { ";" } else { ":" });
        combined.push(&path);
        path = combined;
    }
    let codex = agent.runtime_id == "codex";
    let mut command = crate::process::command(program);
    crate::cli_history::configure(app, &provider, &mut command)?;
    command
        .args(if codex {
            crate::codex_session::app_server_args()
        } else {
            final_args
        })
        .current_dir(cwd)
        .env("CI", "1")
        .env("PATH", path)
        .env("MULTARA_WEB_PORT", web_port.to_string())
        .stdin(if codex || prompt_via_stdin {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|error| {
        tr!(
            "启动{label}智能体失败：{error}",
            label = label,
            error = error
        )
    })?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take();
    let stderr_reader = thread::spawn(move || read_capped(stderr));
    if codex {
        use crate::codex_session::{Server, TurnEnd};
        let mut server = Server::attach(stdout, child.stdin.take().unwrap());
        let (tx, rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            drive_output(
                ChunkRead {
                    rx,
                    buf: Vec::new(),
                    pos: 0,
                },
                "codex",
                progress,
            )
        });
        let deadline = Instant::now() + timeout;
        let result = server
            .handshake()
            .and_then(|_| {
                server.ensure_thread(&cwd.to_string_lossy(), &agent.model, agent.mode, &tx)
            })
            .and_then(
                |_| match server.turn(prompt, &tx, Some(deadline), || false) {
                    TurnEnd::Completed => Ok(()),
                    TurnEnd::Failed(message) => Err(message),
                    TurnEnd::TimedOut => Err("测试超时".into()),
                    TurnEnd::Stopped => Err("测试已停止".into()),
                },
            );
        drop(tx);
        drop(server);
        if child.try_wait().ok().flatten().is_none() {
            kill_process(&mut child);
        }
        let _ = child.wait();
        let (text, _) = reader.join().unwrap_or_default();
        result.map_err(|e| format!("测试失败：{}", truncate_and_redact(&e, 1500)))?;
        return Ok(text);
    }
    let runtime = provider.clone();
    let stdout_reader = thread::spawn(move || drive_output(stdout, &runtime, progress));
    let stdin_writer = prompt_via_stdin.then(|| {
        let stdin = child.stdin.take();
        let payload = runtime::stdin_prompt(&provider, prompt).unwrap_or_default();
        thread::spawn(move || {
            stdin
                .ok_or_else(|| tr!("运行时标准输入不可用"))?
                .write_all(&payload)
                .map_err(|error| error.to_string())
        })
    });
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() > timeout {
            kill_process(&mut child);
            timed_out = true;
            break child.wait().map_err(|error| error.to_string())?;
        }
        thread::sleep(GENERATE_POLL_INTERVAL);
    };
    let deadline = Instant::now() + READER_JOIN_TIMEOUT;
    let drained = wait_until_finished(&stdout_reader, deadline)
        && wait_until_finished(&stderr_reader, deadline);
    kill_process_group(child.id());
    if !drained {
        crate::diag::write("DRIVE test readers stuck, process group killed");
    }
    let grace = Instant::now() + READER_KILL_GRACE;
    let (message, error) = finish_reader(stdout_reader, grace);
    let stderr = finish_reader(stderr_reader, grace);
    if timed_out {
        return Err(tr!("测试超时"));
    }
    let stdin_error = stdin_writer
        .filter(|writer| writer.is_finished())
        .and_then(|writer| writer.join().ok())
        .and_then(Result::err);
    if let Some(error) = stdin_error {
        return Err(tr!(
            "发送{label}提示失败：{error}",
            label = label,
            error = error
        ));
    }
    if !status.success() {
        let raw = [error.as_str(), stderr.as_str(), message.as_str()]
            .into_iter()
            .map(str::trim)
            .find(|s| !s.is_empty() && !is_codex_cli_noise(s))
            .unwrap_or_default();
        let detail = if raw.is_empty() {
            "进程已退出，但没有输出".to_string()
        } else {
            truncate_and_redact(raw, 1_000)
        };
        return Err(tr!("测试失败：{detail}", detail = detail));
    }
    Ok(message)
}

/// 读到 EOF，最多保留 `MAX_LINE_BYTES`，其余丢弃但继续排空管道；非法 UTF-8 按 lossy 转换。
fn read_capped<R: Read>(stream: Option<R>) -> String {
    let Some(mut stream) = stream else {
        return String::new();
    };
    let mut bytes = Vec::new();
    let _ = stream
        .by_ref()
        .take(crate::process::MAX_LINE_BYTES as u64)
        .read_to_end(&mut bytes);
    let _ = std::io::copy(&mut stream, &mut std::io::sink());
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn notify_run(
    app: &AppHandle,
    run_id: &str,
    session_id: &str,
    agent_id: &str,
    status: &'static str,
) {
    let _ = app.emit("run-event", run_event(run_id, session_id, agent_id, status));
}

pub fn emit_timeline_event(
    app: &AppHandle,
    run_id: &str,
    session_id: &str,
    agent_id: &str,
    item: TimelineItem,
) {
    let mut outgoing = run_event(run_id, session_id, agent_id, "completed");
    outgoing.timeline_item = Some(item);
    let _ = app.emit("run-event", outgoing);
}

fn permission_prompt(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return false;
    };
    let value: String = db
        .query_row(
            "SELECT value FROM app_settings WHERE key='permissionMode'",
            [],
            |row| row.get(0),
        )
        .unwrap_or_default();
    matches!(value.trim(), "prompt" | "ask")
}

type StdinSlot = Arc<Mutex<Option<ChildStdin>>>;

/// 只在 `active_runs` 锁里拿出 stdin 槽位，写入和判断都在锁外做，慢 stdin 不会卡住整个执行器。
/// 只取 `agent_id` 自己的运行：会话里同时跑着别的智能体时，追加消息不能写进它们的进程。
fn session_stdin_slots(
    app: &AppHandle,
    session_id: &str,
    agent_id: &str,
) -> Vec<(StdinSlot, String)> {
    let state = app.state::<AppState>();
    let Ok(active) = state.active_runs.lock() else {
        return Vec::new();
    };
    active
        .values()
        .filter(|run| run.session_id == session_id && run.agent_id == agent_id)
        .map(|run| (run.stdin.clone(), run.provider.clone()))
        .collect()
}

pub fn can_steer(app: &AppHandle, session_id: &str, agent_id: &str) -> bool {
    session_stdin_slots(app, session_id, agent_id)
        .iter()
        .any(|(slot, _)| match slot.try_lock() {
            Ok(stdin) => stdin.is_some(),
            // 别的线程正在往里写，说明 stdin 还开着。
            Err(std::sync::TryLockError::WouldBlock) => true,
            Err(std::sync::TryLockError::Poisoned(_)) => false,
        })
}

pub fn steer(
    app: &AppHandle,
    session_id: &str,
    agent_id: &str,
    text: &str,
) -> Result<bool, String> {
    let Some((slot, provider)) = session_stdin_slots(app, session_id, agent_id)
        .into_iter()
        .next()
    else {
        return Ok(false);
    };
    let mut stdin = slot.lock().map_err(|_| tr!("无法写入运行中的任务"))?;
    let Some(stdin) = stdin.as_mut() else {
        return Ok(false);
    };
    let payload = runtime::stdin_prompt(&provider, text).unwrap_or_else(|| {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(b'\n');
        bytes
    });
    stdin
        .write_all(&payload)
        .and_then(|_| stdin.flush())
        .map_err(|error| tr!("无法把后续消息发给运行中的智能体：{error}", error = error))?;
    Ok(true)
}

/// 兼容旧调用方：不知道 run_id 时跨所有运行按 request_id 找。
pub fn resolve_permission(
    app: &AppHandle,
    request_id: &str,
    option_id: &str,
) -> Result<bool, String> {
    resolve_run_permission(app, None, request_id, option_id)
}

/// ACP 的 request_id 是每个运行从小整数开始的，并发运行会撞号；有 run_id 时只在那个运行里找。
pub fn resolve_run_permission(
    app: &AppHandle,
    run_id: Option<&str>,
    request_id: &str,
    option_id: &str,
) -> Result<bool, String> {
    let permissions: Vec<_> = {
        let state = app.state::<AppState>();
        let active = state
            .active_runs
            .lock()
            .map_err(|_| tr!("无法访问运行中的任务"))?;
        active
            .iter()
            .filter(|(id, _)| run_id.is_none_or(|run_id| run_id == id.as_str()))
            .map(|(_, run)| run.permissions.clone())
            .collect()
    };
    let sender = permissions.iter().find_map(|pending| {
        pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.remove(request_id))
    });
    match sender {
        Some(sender) => {
            let _ = sender.send(option_id.to_string());
            record_permission_choice(app, run_id, request_id, option_id);
            Ok(true)
        }
        // 工具已经按策略放行、超时拒绝，或这一轮已经结束。点一下不再报错。
        None => {
            settle_permission_if_pending(app, run_id, request_id);
            Ok(false)
        }
    }
}

/// 把用户选的 option id 写回这条 permission 事件。刷新消息后卡片不再回到三个按钮。
fn record_permission_choice(
    app: &AppHandle,
    run_id: Option<&str>,
    request_id: &str,
    option_id: &str,
) {
    let saved = {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        if let Some(run_id) = run_id {
            db.execute(
                "UPDATE run_events SET status=?1
                 WHERE event_type='permission' AND call_id=?2 AND run_id=?3",
                params![option_id, request_id, run_id],
            )
        } else {
            db.execute(
                "UPDATE run_events SET status=?1
                 WHERE event_type='permission' AND call_id=?2",
                params![option_id, request_id],
            )
        }
    };
    if let Err(error) = saved {
        crate::diag::write(&format!(
            "permission choice {request_id} not saved: {error}"
        ));
        return;
    }
    republish_permission(app, run_id, request_id);
}

/// 没有人在等这次点击时，只收起仍显示按钮的卡片，不覆盖已经记下的允许或拒绝。
fn settle_permission_if_pending(app: &AppHandle, run_id: Option<&str>, request_id: &str) {
    let changed = {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        db.execute(
            "UPDATE run_events SET status='settled'
             WHERE event_type='permission' AND call_id=?1
               AND (?2 IS NULL OR run_id=?2)
               AND (status IS NULL OR status='' OR status='pending')",
            params![request_id, run_id],
        )
        .unwrap_or(0)
    };
    if changed > 0 {
        republish_permission(app, run_id, request_id);
    }
}

fn republish_permission(app: &AppHandle, run_id: Option<&str>, request_id: &str) {
    let rows = {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        let Ok(mut statement) = db.prepare(
            "SELECT e.run_id, e.session_id, r.agent_id, e.seq, e.call_id, e.tool, e.content,
                    e.input_json, e.output, e.created_at, e.parent_call_id, e.status, e.output_json
             FROM run_events e
             JOIN agent_runs r ON r.id = e.run_id
             WHERE e.event_type='permission' AND e.call_id=?1
               AND (?2 IS NULL OR e.run_id=?2)",
        ) else {
            return;
        };
        let Ok(mapped) = statement.query_map(params![request_id, run_id], |row| {
            let input_json: Option<String> = row.get(7)?;
            let output_json: Option<String> = row.get(12)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                TimelineItem {
                    seq: row.get::<_, i64>(3)?.max(0) as u32,
                    event_type: "permission",
                    call_id: row.get(4)?,
                    tool: row.get(5)?,
                    content: row.get(6)?,
                    input: input_json.and_then(|value| serde_json::from_str(&value).ok()),
                    output: row.get(8)?,
                    created_at: row.get(9)?,
                    replaces_final_text: false,
                    parent_call_id: row.get(10)?,
                    status: row.get(11)?,
                    output_json: output_json.and_then(|raw| serde_json::from_str(&raw).ok()),
                },
            ))
        }) else {
            return;
        };
        mapped.filter_map(Result::ok).collect::<Vec<_>>()
    };
    for (run_id, session_id, agent_id, item) in rows {
        let mut outgoing = run_event(&run_id, &session_id, &agent_id, "running");
        outgoing.timeline_item = Some(item);
        let _ = app.emit("run-event", outgoing);
    }
}

pub fn compact_session(app: &AppHandle, session_id: &str) -> Result<String, String> {
    let prompt = {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        crate::ops::chat::compact_history_text(&db, session_id)?
    };
    let summary = generate_text(
        app,
        &prompt,
        &tr!("对话摘要"),
        Duration::from_secs(90),
        None,
    )?;
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    let last = crate::ops::chat::last_message_id(&db, session_id)?;
    crate::ops::chat::save_compact_summary(&db, session_id, &summary, last.as_deref())?;
    Ok(summary)
}

pub fn stop(app: &AppHandle, run_id: &str) -> Result<(), String> {
    let (status, run) = load_run(app, run_id)?;
    if status != "queued" && status != "running" {
        return Err(tr!("任务已经结束"));
    }
    // 先标 stopped，让 spawn 收尾时带着已流式输出的正文 finish；不要在这里用空内容覆盖气泡。
    {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        let _ = db.execute(
            "UPDATE agent_runs SET status = 'stopped'
             WHERE id = ?1 AND status IN ('queued', 'running')",
            [&run.id],
        );
    }
    let child = {
        let state = app.state::<AppState>();
        state
            .active_runs
            .lock()
            .ok()
            .and_then(|mut active| active.remove(run_id))
    };
    if let Some(active) = &child {
        // steer 正卡在写 stdin 时拿不到锁：跳过中断消息直接杀进程，写入随之失败返回。
        if let Ok(mut stdin) = active.stdin.try_lock() {
            if let Some(stdin) = stdin.as_mut() {
                let _ = writeln!(
                    stdin,
                    r#"{{"type":"control_request","request":{{"subtype":"interrupt"}}}}"#
                );
                let _ = stdin.flush();
            }
            *stdin = None;
        }
        kill_child(&active.child);
    }
    if status == "queued" || child.is_none() {
        finish(app, &run, "stopped", "", None);
    }
    Ok(())
}

fn load_run(app: &AppHandle, run_id: &str) -> Result<(String, QueuedRun), String> {
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    db.query_row(
        "SELECT r.status, r.id, r.session_id, r.turn_id, r.agent_id, r.runtime_id, r.assignment,
                a.instructions, a.model, a.name, a.system_key,
                COALESCE(r.mode, 'auto')
         FROM agent_runs r
         JOIN agents a ON a.id = r.agent_id
         WHERE r.id = ?1",
        [run_id],
        |row| {
            Ok((
                row.get(0)?,
                QueuedRun {
                    id: row.get(1)?,
                    session_id: row.get(2)?,
                    turn_id: row.get(3)?,
                    agent_id: row.get(4)?,
                    runtime_id: row.get(5)?,
                    assignment: row.get(6)?,
                    instructions: row.get(7)?,
                    model: row.get(8)?,
                    user_message_id: None,
                    agent_name: row.get(9)?,
                    system_key: row.get(10)?,
                    mode: row.get::<_, String>(11)?.parse().unwrap_or(RunMode::Auto),
                },
            ))
        },
    )
    .map_err(|_| tr!("任务不存在"))
}

const STOP_CHECK_INTERVAL: Duration = Duration::from_millis(500);
/// supervisor 轮询子进程很密，但查库确认停止不用这么勤；`stop()` 自己会直接杀进程。
const SUPERVISOR_STOP_CHECK_INTERVAL: Duration = Duration::from_secs(1);
const SUPERVISOR_POLL_INTERVAL: Duration = Duration::from_millis(120);
const READER_JOIN_TIMEOUT: Duration = Duration::from_secs(5);
/// 杀掉进程组之后再给读线程一点时间把最后的输出落库。
const READER_KILL_GRACE: Duration = Duration::from_secs(1);
const READER_POLL_INTERVAL: Duration = Duration::from_millis(20);
const GENERATE_POLL_INTERVAL: Duration = Duration::from_millis(80);
/// 用量写库至少间隔这么久；结束时总会再写一次最终值。
const USAGE_PERSIST_INTERVAL: Duration = Duration::from_secs(2);
/// stderr 的 error 事件按时间窗口或行数合并成一条。
const STDERR_BATCH_INTERVAL: Duration = Duration::from_millis(200);
const STDERR_BATCH_MAX_LINES: usize = 50;
/// 失败详情只用 stderr 末尾一段（`truncate_error` 取最后 4000 字），缓冲留够余量即可。
const STDERR_TAIL_BYTES: usize = 64 * 1024;
const STDERR_LINE_CHARS: usize = 32_000;
/// 模型连续收到这么多次工具报错还不改正，基本是在死循环，直接停掉，避免事件无限增长。
const MAX_CONSECUTIVE_TOOL_ERRORS: usize = 25;

#[derive(Clone, Debug, PartialEq, Eq)]
enum ToolErrorActor {
    Root,
    SubAgent(String),
}

impl ToolErrorActor {
    fn label(&self) -> String {
        match self {
            Self::Root => tr!("根代理"),
            Self::SubAgent(parent_call_id) => {
                tr!(
                    "子代理（parent_call_id: {parent_call_id}）",
                    parent_call_id = parent_call_id
                )
            }
        }
    }

    fn parent_call_id(&self) -> Option<String> {
        match self {
            Self::Root => None,
            Self::SubAgent(parent_call_id) => Some(parent_call_id.clone()),
        }
    }
}

#[derive(Default)]
struct ToolErrorTracker {
    counts: HashMap<Option<String>, usize>,
}

impl ToolErrorTracker {
    fn record(&mut self, parent_call_id: Option<&str>, failed: bool) -> Option<ToolErrorActor> {
        let key = parent_call_id.map(str::to_string);
        if !failed {
            self.counts.remove(&key);
            return None;
        }

        let count = self.counts.entry(key.clone()).or_default();
        *count = count.saturating_add(1);
        if *count < MAX_CONSECUTIVE_TOOL_ERRORS {
            return None;
        }
        Some(match key {
            Some(parent_call_id) => ToolErrorActor::SubAgent(parent_call_id),
            None => ToolErrorActor::Root,
        })
    }
}

/// 上游把工具参数切碎后，CLI 会产出没有工具名、input 只有 `__unparsedToolInput` 的残片。
fn is_garbage_tool_use(event: &NormalizedEvent) -> bool {
    if event.event_type != "tool_use" || event.tool.as_deref().is_some_and(|t| !t.trim().is_empty())
    {
        return false;
    }
    match &event.input {
        Some(Value::Object(map)) => {
            !map.is_empty() && map.keys().all(|key| key == "__unparsedToolInput")
        }
        _ => false,
    }
}

fn is_tool_use_error(event: &NormalizedEvent) -> bool {
    event
        .output
        .as_deref()
        .or(event.content.as_deref())
        .is_some_and(|text| text.contains("<tool_use_error>"))
}

fn abort_tool_error_loop(
    app: &AppHandle,
    run_id: &str,
    session_id: &str,
    agent_id: &str,
    event_seq: &AtomicU32,
    actor: &ToolErrorActor,
) {
    let message = tr!(
        "{actor}工具调用连续失败 {count} 次，已自动停止。请检查模型或网关对工具参数的流式输出。",
        actor = actor.label(),
        count = MAX_CONSECUTIVE_TOOL_ERRORS
    );
    let seq = event_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let item = timeline_item(
        seq,
        NormalizedEvent {
            event_type: "error",
            call_id: None,
            tool: None,
            content: Some(message.clone()),
            input: None,
            output: None,
            replaces_final_text: false,
            parent_call_id: actor.parent_call_id(),
            status: None,
            output_json: None,
        },
    );
    persist_timeline_item(app, run_id, session_id, &item);
    let mut outgoing = run_event(run_id, session_id, agent_id, "running");
    outgoing.error = Some(message);
    outgoing.timeline_item = Some(item);
    let _ = app.emit("run-event", outgoing);
    let _ = stop(app, run_id);
}

fn is_stopped(app: &AppHandle, run_id: &str) -> bool {
    matches!(
        current_status(app, run_id).as_deref(),
        Some("stopped" | "failed")
    )
}

/// 子进程用 `process_group(0)` 起在独立进程组里，组 id 就是它的 pid。Windows 上没有进程组，什么都不做。
#[cfg_attr(not(unix), allow(unused_variables))]
fn kill_process_group(pid: u32) {
    #[cfg(unix)]
    {
        // procps 的 kill 会把 `-<pid>` 当成选项而不报错，要加 `--` 才会杀进程组；
        // 不认识 `--` 的实现（少数 BSD）退回原来的写法
        let group = format!("-{pid}");
        let killed = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !killed {
            let _ = Command::new("kill")
                .args(["-KILL", &group])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

pub(crate) fn kill_process(process: &mut Child) {
    let pid = process.id();
    kill_process_group(pid);
    #[cfg(windows)]
    {
        let _ = crate::process::command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = process.kill();
}

fn kill_child(child: &Arc<Mutex<Child>>) {
    if let Ok(mut process) = child.lock() {
        kill_process(&mut process);
        let _ = process.try_wait();
    }
}

/// 子进程退出后等读线程收尾。孙进程继承了管道时 EOF 永远不来，到截止时间就不再等。
fn wait_until_finished<T>(handle: &thread::JoinHandle<T>, deadline: Instant) -> bool {
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(READER_POLL_INTERVAL);
    }
    true
}

fn finish_reader<T: Default>(handle: thread::JoinHandle<T>, deadline: Instant) -> T {
    if wait_until_finished(&handle, deadline) {
        handle.join().unwrap_or_default()
    } else {
        T::default()
    }
}

fn forget_child(app: &AppHandle, run_id: &str) {
    if let Ok(mut active) = app.state::<AppState>().active_runs.lock() {
        active.remove(run_id);
    }
}

fn abort_stopped(app: &AppHandle, run: &QueuedRun, child: Option<&Arc<Mutex<Child>>>) -> bool {
    if !is_stopped(app, &run.id) {
        return false;
    }
    if let Some(process) = child {
        kill_child(process);
        forget_child(app, &run.id);
    }
    true
}

fn dispatch_pending(app: AppHandle) {
    let _span = crate::diag::span("dispatch_pending");
    loop {
        let next = {
            let state = app.state::<AppState>();
            let db = match state.lock_db() {
                Ok(db) => db,
                Err(_) => return,
            };
            let mut statement = match db.prepare(
                "SELECT r.id, r.session_id, r.turn_id, r.agent_id, r.runtime_id, r.assignment,
                        a.instructions, a.model, a.name, a.system_key,
                        COALESCE(r.mode, 'auto')
                 FROM agent_runs r
                 JOIN agents a ON a.id = r.agent_id
                 WHERE r.status = 'queued'
                   AND (SELECT COUNT(*) FROM agent_runs running
                        WHERE running.runtime_id = r.runtime_id AND running.status = 'running')
                       < COALESCE(
                         (SELECT max_concurrent FROM runtime_settings settings
                          WHERE settings.runtime_id = r.runtime_id),
                         6
                       )
                 ORDER BY r.created_at, r.id
                 LIMIT 1",
            ) {
                Ok(statement) => statement,
                Err(_) => return,
            };
            statement
                .query_row([], |row| {
                    Ok(QueuedRun {
                        id: row.get(0)?,
                        session_id: row.get(1)?,
                        turn_id: row.get(2)?,
                        agent_id: row.get(3)?,
                        runtime_id: row.get(4)?,
                        assignment: row.get(5)?,
                        instructions: row.get(6)?,
                        model: row.get(7)?,
                        user_message_id: None,
                        agent_name: row.get(8)?,
                        system_key: row.get(9)?,
                        mode: row.get::<_, String>(10)?.parse().unwrap_or(RunMode::Auto),
                    })
                })
                .ok()
        };
        let Some(run) = next else {
            return;
        };

        let runtime_limit = match execution_for(&app, &run, &run.assignment) {
            Ok((_, _, limit)) => limit,
            Err(error) => {
                fail_without_process(&app, &run, &error);
                continue;
            }
        };
        if !reserve_slot(&app, &run, runtime_limit) {
            return;
        }
        spawn_run(app.clone(), run);
    }
}

fn reserve_slot(app: &AppHandle, run: &QueuedRun, runtime_limit: u8) -> bool {
    let state = app.state::<AppState>();
    let db = match state.lock_db() {
        Ok(db) => db,
        Err(_) => return false,
    };
    let configured_limit: u8 = db
        .query_row(
            "SELECT max_concurrent FROM runtime_settings WHERE runtime_id = ?1",
            [&run.runtime_id],
            |row| row.get(0),
        )
        .unwrap_or(runtime_limit)
        .clamp(1, 6);
    let runtime_running: u8 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs WHERE runtime_id = ?1 AND status = 'running'",
            [&run.runtime_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if runtime_running >= configured_limit {
        return false;
    }
    db.execute(
        "UPDATE agent_runs SET status = 'running', started_at = ?1
         WHERE id = ?2 AND status = 'queued'",
        params![Utc::now().to_rfc3339(), run.id],
    )
    .is_ok_and(|affected| affected == 1)
}

fn spawn_run(app: AppHandle, mut run: QueuedRun) {
    thread::spawn(move || {
        crate::diag::write(&format!("RUN start {}", run.id));
        run.user_message_id = user_message_id_for_run(&app, &run.id, run.turn_id.as_deref());
        if abort_stopped(&app, &run, None) {
            return;
        }
        emit(&app, &run, "running", None, None, None);
        let (program, args, _) = match execution_for(&app, &run, &run.assignment) {
            Ok(execution) => execution,
            Err(error) => {
                finish(&app, &run, "failed", "", Some(error));
                return;
            }
        };
        let (cwd, workspace_context) = match workspace_context(&app, &run.session_id) {
            Ok(context) => context,
            Err(error) => {
                finish(&app, &run, "failed", "", Some(error));
                return;
            }
        };
        let launch_provider = provider_for(&app, &run.runtime_id);
        let (resource_context, mcp_config) =
            match resource_context(&app, &run.agent_id, &launch_provider, &run.assignment) {
                Ok(context) => context,
                Err(error) => {
                    finish(&app, &run, "failed", "", Some(error));
                    return;
                }
            };
        if abort_stopped(&app, &run, None) {
            return;
        }
        let (resume_id, history) = match conversation::prepare(
            &app,
            &run.session_id,
            &run.agent_id,
            &run.runtime_id,
            &launch_provider,
        ) {
            Ok(value) => value,
            Err(error) => {
                finish(&app, &run, "failed", "", Some(error));
                return;
            }
        };
        let prompt = {
            let locale = app
                .state::<AppState>()
                .lock_db()
                .ok()
                .map(|db| crate::app_locale::from_db(&db))
                .unwrap_or("zh-CN");
            let identity = if builtin_agents::is_miku_key(run.system_key.as_deref()) {
                builtin_agents::compose_miku_instructions(
                    &run.agent_name,
                    &run.instructions,
                    locale,
                )
            } else if run.instructions.trim().is_empty() {
                builtin_agents::generic_agent_identity(&run.agent_name, locale)
            } else {
                run.instructions.clone()
            };
            let skill_root = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir())
                .join("builtin-skills");
            let _ = builtin_skills::materialize(&skill_root, locale);
            let skill_root_text = skill_root.to_string_lossy().to_string();
            let genui_enabled = app
                .state::<AppState>()
                .lock_db()
                .ok()
                .is_some_and(|db| crate::commands::genui_enabled(&db));
            let skill_names = builtin_skills::names(genui_enabled);
            let lead = session_lead(&app, &run);
            let roster = app
                .state::<AppState>()
                .lock_db()
                .ok()
                .map(|db| {
                    let focus_squad_id = db
                        .query_row(
                            "SELECT target_type, target_id FROM chat_sessions WHERE id = ?1",
                            [&run.session_id],
                            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                        )
                        .ok()
                        .and_then(|(target_type, target_id)| {
                            (target_type == "squad").then_some(target_id)
                        });
                    // 对齐 Multica：非小队会话不拉全表进 prompt，只给 CLI 指引。
                    let (agents, squads) = if focus_squad_id.is_some() {
                        (
                            crate::ops::agent::list(&db).unwrap_or_default(),
                            crate::ops::squad::list(&db).unwrap_or_default(),
                        )
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    runtime_brief::build_roster(runtime_brief::RosterBuild {
                        locale,
                        agents: &agents,
                        squads: &squads,
                        focus_squad_id: focus_squad_id.as_deref(),
                    })
                })
                .unwrap_or_default();
            let memory_root = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir())
                .join("agent-memories");
            let memory_dir = crate::agent_memory::ensure(&memory_root, &run.agent_id)
                .map(|path| path.to_string_lossy().to_string())
                .unwrap_or_default();
            let memory_excerpt = if memory_dir.is_empty() {
                String::new()
            } else {
                crate::agent_memory::excerpt(std::path::Path::new(&memory_dir))
            };
            let brief = runtime_brief::build(runtime_brief::RuntimeBrief {
                agent_id: &run.agent_id,
                agent_name: &run.agent_name,
                identity_block: &identity,
                workspace: &workspace_context.0,
                skill_names: &skill_names,
                skill_root: &skill_root_text,
                user_skill_context: &resource_context,
                roster: &roster,
                has_project_workspace: workspace_context.2,
                genui_enabled,
                canvas_enabled: genui_enabled
                    && app
                        .state::<AppState>()
                        .lock_db()
                        .ok()
                        .is_some_and(|db| crate::ops::canvas::canvases_enabled(&db)),
                terminal_enabled: workspace_context.2,
                workflow_node: run.session_id.starts_with(crate::workflow::WF_NODE_PREFIX),
                locale,
                lead: Some(lead),
                memory_dir: &memory_dir,
                memory_excerpt: &memory_excerpt,
            });
            let assignment = {
                let extra = app
                    .state::<AppState>()
                    .lock_db()
                    .ok()
                    .and_then(|db| crate::channel::feishu_send::prompt_for_run(&db, &run.id).ok())
                    .filter(|text| !text.is_empty());
                match extra {
                    Some(extra) => format!("{}\n\n{extra}", run.assignment),
                    None => run.assignment.clone(),
                }
            };
            let prompt = conversation::build_prompt(
                &brief,
                &history,
                &assignment,
                resume_id.as_deref(),
                &launch_provider,
            );
            // 续接时简报被丢掉，负责人角色和分支合并方向要跟这一轮走。
            let prompt = if resume_id.is_some() && conversation::resumes_via_cli(&launch_provider) {
                let mut extra = runtime_brief::resume_role_reminder(locale, lead);
                if workspace_context.2 {
                    extra.push('\n');
                    extra.push_str(&runtime_brief::merge_directive(locale, &skill_root_text));
                }
                format!("{prompt}\n\n{extra}")
            } else {
                prompt
            };
            let scanned = if prompt.contains("[实体引用] skill")
                || prompt.contains("[实体引用] mcp")
            {
                resources::scan()
            } else {
                Vec::new()
            };
            let prompt = describe_references(&prompt, &scanned);
            // 续接会话时 build_prompt 丢掉开头的 brief，项目技能要跟着每一轮走。
            let project_skills = crate::project_skills::prompt_section(
                &crate::project_skills::discover(&workspace_context.1),
                locale,
            );
            let prompt = if project_skills.is_empty() {
                prompt
            } else {
                format!("{prompt}\n\n{project_skills}")
            };
            // 续接会话时 build_prompt 只回传本轮任务，规则要跟着每一轮走
            let auto_plan = run.mode == RunMode::Auto
                && runtime::capabilities(&run.runtime_id, &launch_provider).auto_plan;
            if auto_plan {
                format!(
                    "{prompt}\n\n{}\n\n{}",
                    crate::plan_prompts::auto_plan_rules(locale),
                    crate::plan_prompts::reply_rules(locale)
                )
            } else if run.mode == RunMode::Plan {
                format!("{prompt}\n\n{}", crate::plan_prompts::reply_rules(locale))
            } else {
                prompt
            }
        };
        let mcp_path = mcp_config
            .as_ref()
            .map(|file| file.path().to_string_lossy().to_string());
        let custom_launch = custom_runtime_launch(&app, &run.runtime_id).ok();
        let gateway = match custom_launch
            .as_ref()
            .filter(|launch| launch.kind == "gateway")
            .map(|launch| prepare_gateway(launch, &run.model))
            .transpose()
        {
            Ok(gateway) => gateway,
            Err(error) => {
                finish(&app, &run, "failed", "", Some(error));
                return;
            }
        };
        let launch_provider = custom_launch
            .as_ref()
            .map(|item| item.provider.as_str())
            .unwrap_or(run.runtime_id.as_str())
            .to_string();
        let mut launch_args = args;
        if let Some(gateway) = &gateway {
            let insertion = launch_args
                .iter()
                .position(|arg| arg == &run.assignment)
                .unwrap_or(launch_args.len());
            launch_args.splice(insertion..insertion, gateway.args.clone());
        }
        let cli_model = gateway
            .as_ref()
            .map(|gateway| gateway.cli_model.as_str())
            .unwrap_or(run.model.as_str());
        let mut final_args = conversation::apply_resume(
            apply_options(
                replace_assignment(launch_args, &run.assignment, &prompt),
                &launch_provider,
                cli_model,
                &workspace_context.1,
                mcp_path.as_deref(),
            ),
            &launch_provider,
            resume_id.as_deref(),
        );
        let mcp_launch = match crate::mcp_launch::prepare(
            &launch_provider,
            std::path::Path::new(&cwd),
            mcp_config.as_ref().map(|file| file.path()),
        ) {
            Ok(launch) => launch,
            Err(error) => {
                finish(&app, &run, "failed", "", Some(error));
                return;
            }
        };
        let deliver_pi_mcp = mcp_launch.args.iter().any(|arg| arg == "--extension");
        final_args.extend(mcp_launch.args.iter().cloned());
        if deliver_pi_mcp {
            final_args.retain(|arg| arg != "--no-mcp");
        }
        let protocol = runtime::protocol_driver(&launch_provider);
        let prompt_via_stdin = runtime::prompt_via_stdin(&launch_provider) || protocol.is_some();
        let stdin_payload = if protocol.is_some() {
            None
        } else {
            runtime::stdin_prompt_for_mode(&launch_provider, &prompt, run.mode)
        };
        let parser_id = if protocol.is_some() {
            "wire".to_string()
        } else {
            launch_provider.clone()
        };
        let delivery = if protocol.is_some() {
            "protocol"
        } else if prompt_via_stdin {
            "stdin"
        } else {
            "arg"
        };
        if let Ok(db) = app.state::<AppState>().lock_db() {
            if let Err(error) = crate::raw_session::record_invocation(
                &db,
                &run.id,
                &run.session_id,
                &run.runtime_id,
                &program.to_string_lossy(),
                &final_args,
                &cwd,
                delivery,
                resume_id.as_deref(),
                run.user_message_id.as_deref(),
                &prompt,
                &Utc::now().to_rfc3339(),
            ) {
                crate::diag::write(&format!("RAW invocation write failed {}: {error}", run.id));
            }
        }
        let warm_key =
            crate::warm_pool::session_key(&launch_provider, &run.session_id, &run.agent_id);
        // Codex 的提示词在每一轮都变。指纹用稳定的 app-server 参数，不把提示词算进去。
        let cursor_acp_args = runtime::cursor_acp_args(&final_args);
        let warm_launch_args = if launch_provider == "codex" {
            crate::codex_session::app_server_args()
        } else if launch_provider == "cursor" {
            vec!["acp".into()]
        } else {
            final_args.clone()
        };
        let warm_fingerprint =
            crate::warm_pool::eligible(&launch_provider, custom_launch.is_none()).then(|| {
                crate::warm_pool::fingerprint(&crate::warm_pool::FingerprintInput {
                    provider: &launch_provider,
                    program: &program.to_string_lossy(),
                    args: &warm_launch_args,
                    cwd: &cwd,
                    model: &run.model,
                    mode: run.mode.as_str(),
                    mcp_path: mcp_path.as_deref(),
                })
            });
        let mut warm_generation = None;
        if let Some(fingerprint) = &warm_fingerprint {
            match warm_claim(
                &warm_key,
                fingerprint,
                WarmTurn {
                    run: run.clone(),
                    prompt: if crate::cli_history::ephemeral(&launch_provider)
                        && !history.is_empty()
                    {
                        // A live process already has its own turns. Only replay other agents' messages.
                        let missed = app
                            .state::<AppState>()
                            .lock_db()
                            .ok()
                            .and_then(|db| {
                                conversation::missed_block(&db, &run.session_id, &run.agent_id).ok()
                            })
                            .unwrap_or_else(|| history.clone());
                        prompt.replacen(&history, &missed, 1)
                    } else {
                        prompt.clone()
                    },
                },
            ) {
                WarmClaim::HandedOff => return,
                WarmClaim::Shutdown => {
                    let message = if warm_pool_state().shutdown.load(Ordering::SeqCst) {
                        tr!("应用正在退出")
                    } else {
                        tr!("没能接上正在等待的运行时")
                    };
                    finish(&app, &run, "failed", "", Some(message));
                    return;
                }
                WarmClaim::Spawn(generation) => warm_generation = Some(generation),
            }
        }
        let mut warm_overlay = if warm_generation.is_some() {
            match crate::warm_pool::TaskOverlay::create() {
                Ok(overlay) => Some(overlay),
                Err(error) => {
                    if let Some(generation) = warm_generation {
                        release_warm_slot(&warm_key, generation);
                    }
                    crate::diag::write(&format!("WARM overlay failed {}: {error}", run.id));
                    None
                }
            }
        } else {
            None
        };
        let mut child = match {
            let mut command = crate::process::command(program);
            let codex_server = warm_overlay.is_some() && launch_provider == "codex";
            let cursor_server = warm_overlay.is_some() && launch_provider == "cursor";
            let launch_args: &[String] = if codex_server {
                &warm_launch_args
            } else if cursor_server {
                &cursor_acp_args
            } else {
                &final_args
            };
            command
                .args(launch_args)
                .current_dir(&cwd)
                .env("CI", "1")
                .env("MULTARA_SESSION_ID", &run.session_id)
                .env("MULTARA_AGENT_ID", &run.agent_id);
            if let Some(overlay) = &warm_overlay {
                if let Ok(previous) = std::env::var("BASH_ENV") {
                    if !previous.is_empty() {
                        command.env(crate::warm_pool::PREV_BASH_ENV, previous);
                    }
                }
                command.env(crate::warm_pool::TASK_ENV_FILE, overlay.json_path());
                command.env("BASH_ENV", overlay.shell_path());
                for key in crate::warm_pool::VOLATILE_KEYS {
                    command.env_remove(key);
                }
                let turn_env = collect_turn_env(&app, &run);
                if let Err(error) = overlay.write(&turn_env) {
                    crate::diag::write(&format!("WARM env write failed {}: {error}", run.id));
                }
            } else {
                for (key, value) in collect_turn_env(&app, &run) {
                    command.env(key, value);
                }
            }
            if let Ok(data_dir) = app.path().app_data_dir() {
                let bin_dir = cli::ensure_shim(&data_dir);
                command.env("PATH", cli::path_env(&bin_dir));
                command.env("MULTARA_APP_DATA", &data_dir);
                command.env("MULTARA_DB", data_dir.join("multara.sqlite3"));
                let shim_name = if cfg!(windows) {
                    "multara.exe"
                } else {
                    "multara"
                };
                command.env("MULTARA_CLI", bin_dir.join(shim_name));
                // Canvas：会话级定义写在这里；控制通道每个 run 一个 token，run 结束注销
                let canvas_dir = crate::ops::canvas::session_root(&data_dir, &run.session_id);
                let _ = std::fs::create_dir_all(&canvas_dir);
                command.env("MULTARA_CANVAS_DIR", &canvas_dir);
            }
            if let Some(launch) = &custom_launch {
                if launch.kind == "gateway" {
                    for key in runtime::managed_env_keys() {
                        command.env_remove(key);
                    }
                }
                for (key, value) in &launch.env {
                    command.env(key, value);
                }
            }
            if let Some(gateway) = &gateway {
                for (key, value) in &gateway.env {
                    command.env(key, value);
                }
            }
            for (key, value) in &mcp_launch.env {
                command.env(key, value);
            }
            if let Err(error) = crate::cli_history::configure(&app, &launch_provider, &mut command)
            {
                if let Some(generation) = warm_generation {
                    release_warm_slot(&warm_key, generation);
                }
                finish(&app, &run, "failed", "", Some(error));
                return;
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                command.process_group(0);
            }
            command
                .stdin(if prompt_via_stdin || codex_server {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
        } {
            Ok(child) => child,
            Err(error) => {
                if let Some(overlay) = warm_overlay.take() {
                    if let Some(generation) = warm_generation {
                        release_warm_slot(&warm_key, generation);
                    }
                    overlay.remove();
                }
                finish(
                    &app,
                    &run,
                    "failed",
                    "",
                    Some(tr!("启动运行时失败：{error}", error = error)),
                );
                return;
            }
        };
        if let Some(overlay) = warm_overlay.take() {
            let fingerprint = warm_fingerprint.unwrap_or_default();
            let generation = warm_generation.unwrap_or(0);
            crate::diag::write(&format!("WARM spawn {} {warm_key}", run.id));
            if launch_provider == "codex" {
                drive_codex_warm(
                    app,
                    run,
                    prompt,
                    cwd,
                    child,
                    fingerprint,
                    warm_key,
                    generation,
                    overlay,
                );
            } else if launch_provider == "cursor" {
                drive_cursor_warm(
                    app,
                    run,
                    prompt,
                    cwd,
                    child,
                    fingerprint,
                    warm_key,
                    generation,
                    overlay,
                    mcp_launch.protocol_servers.clone(),
                );
            } else {
                drive_warm(
                    app,
                    run,
                    prompt,
                    launch_provider,
                    child,
                    fingerprint,
                    warm_key,
                    generation,
                    overlay,
                );
            }
            return;
        }
        let permissions = Arc::new(Mutex::new(HashMap::<String, mpsc::Sender<String>>::new()));
        let stdin_slot = Arc::new(Mutex::new(None));
        let protocol_stdout = if let Some(kind) = protocol {
            let stdout = child.stdout.take();
            let stdin = child.stdin.take();
            let prompt = prompt.clone();
            let workdir = cwd.clone();
            let protocol_runtime_id = run.runtime_id.clone();
            let protocol_mode = run.mode;
            let protocol_mcp = mcp_launch.protocol_servers.clone();
            let protocol_resume = resume_id.clone();
            let (tx, rx) = mpsc::channel::<Vec<u8>>();
            let gate = crate::protocol::PermissionGate {
                prompt: permission_prompt(&app),
                pending: permissions.clone(),
                notify: {
                    let app = app.clone();
                    let session_id = run.session_id.clone();
                    let run_id = run.id.clone();
                    Some(Arc::new(move |request_id: &str, params: Option<&Value>| {
                        crate::channel::outbound::on_permission_request(
                            &app,
                            &session_id,
                            &run_id,
                            request_id,
                            params,
                        );
                    }))
                },
                on_decided: {
                    let app = app.clone();
                    let run_id = run.id.clone();
                    Some(Arc::new(move |request_id: &str, option_id: &str| {
                        record_permission_choice(&app, Some(&run_id), request_id, option_id);
                    }))
                },
            };
            thread::spawn(move || {
                let (Some(stdout), Some(mut stdin)) = (stdout, stdin) else {
                    return;
                };
                let mut writer = crate::protocol::ByteSender(tx);
                crate::protocol::drive(
                    kind,
                    &protocol_runtime_id,
                    protocol_mode,
                    stdout,
                    &mut stdin,
                    &prompt,
                    &workdir,
                    &mut writer,
                    Some(gate),
                    &protocol_mcp,
                    protocol_resume.as_deref(),
                );
            });
            Some(crate::protocol::ByteReceiver(rx, Vec::new()))
        } else {
            None
        };
        let mut stdin_writer = stdin_payload.map(|payload| {
            let keep_open = matches!(launch_provider.as_str(), "claude" | "codebuddy");
            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| tr!("运行时标准输入不可用"));
            if keep_open {
                if let (Ok(stdin), Ok(mut slot)) = (stdin, stdin_slot.lock()) {
                    *slot = Some(stdin);
                }
                let slot = stdin_slot.clone();
                thread::spawn(move || {
                    let mut slot = slot.lock().map_err(|_| tr!("运行时标准输入不可用"))?;
                    slot.as_mut()
                        .ok_or_else(|| tr!("运行时标准输入不可用"))?
                        .write_all(&payload)
                        .map_err(|error| tr!("发送任务到运行时失败：{error}", error = error))?;
                    Ok(None)
                })
            } else {
                thread::spawn(move || {
                    let mut stdin = stdin?;
                    stdin
                        .write_all(&payload)
                        .map_err(|error| tr!("发送任务到运行时失败：{error}", error = error))?;
                    Ok(None)
                })
            }
        });
        let stdout = protocol_stdout
            .map(|stream| Box::new(stream) as Box<dyn Read + Send>)
            .or_else(|| {
                child
                    .stdout
                    .take()
                    .map(|stream| Box::new(stream) as Box<dyn Read + Send>)
            });
        let stderr = child.stderr.take();
        let child = Arc::new(Mutex::new(child));
        let supervisor_alive = Arc::new(AtomicBool::new(true));
        let _supervisor_guard = SupervisorGuard(supervisor_alive.clone());
        if let Ok(mut active) = app.state::<AppState>().active_runs.lock() {
            active.insert(
                run.id.clone(),
                ActiveRun {
                    child: child.clone(),
                    supervisor_alive,
                    session_id: run.session_id.clone(),
                    agent_id: run.agent_id.clone(),
                    provider: launch_provider.clone(),
                    stdin: stdin_slot.clone(),
                    permissions: permissions.clone(),
                },
            );
        }
        let output = Arc::new(Mutex::new(String::new()));
        let stderr_output = Arc::new(Mutex::new(String::new()));
        let event_seq = Arc::new(AtomicU32::new(0));
        let usage = Arc::new(Mutex::new(UsageAccumulator::new(
            run.model.clone(),
            run.runtime_id.clone(),
        )));
        let stdout_reader = stdout.map(|stream| {
            read_stream(
                app.clone(),
                run.id.clone(),
                run.session_id.clone(),
                run.agent_id.clone(),
                run.runtime_id.clone(),
                parser_id.clone(),
                run.mode,
                stream,
                output.clone(),
                event_seq.clone(),
                run.user_message_id.clone(),
                usage.clone(),
                stdin_slot.clone(),
                None,
            )
        });
        let stderr_reader = stderr.map(|stream| {
            read_error_stream(
                app.clone(),
                run.id.clone(),
                run.session_id.clone(),
                run.agent_id.clone(),
                stream,
                stderr_output.clone(),
                event_seq,
            )
        });

        let timeout = run_timeout(&app);
        let started = Instant::now();
        let mut timed_out = false;
        // kill 只发一次，之后等 try_wait 回收，不要每个 tick 都 fork 一个 kill。
        let mut killed = false;
        let mut stdin_error: Option<String> = None;
        let mut last_stop_check = Instant::now();
        let pid = child.lock().map(|process| process.id()).ok();
        let status = loop {
            // stdin 写线程不在循环外 join：子进程不读大载荷时写会一直阻塞，超时和停止都得照常生效。
            if stdin_writer
                .as_ref()
                .is_some_and(thread::JoinHandle::is_finished)
            {
                stdin_error = stdin_writer
                    .take()
                    .and_then(|writer| settle_stdin_writer(writer, &stdin_slot));
            }
            let stop_due = !killed && last_stop_check.elapsed() >= SUPERVISOR_STOP_CHECK_INTERVAL;
            if stop_due {
                last_stop_check = Instant::now();
            }
            let timeout_due = !killed && timeout.is_some_and(|limit| started.elapsed() >= limit);
            timed_out |= timeout_due;
            // 用户点停止、超时或发送任务失败：杀进程，等 try_wait，带着已有正文 finish。
            if !killed
                && (stdin_error.is_some() || timeout_due || (stop_due && is_stopped(&app, &run.id)))
            {
                killed = true;
                kill_child(&child);
            }
            let result = child
                .lock()
                .ok()
                .and_then(|mut child| child.try_wait().ok())
                .flatten();
            if let Some(status) = result {
                break status;
            }
            thread::sleep(SUPERVISOR_POLL_INTERVAL);
        };
        let readers: Vec<_> = [stdout_reader, stderr_reader]
            .into_iter()
            .flatten()
            .collect();
        let deadline = Instant::now() + READER_JOIN_TIMEOUT;
        if !readers
            .iter()
            .all(|reader| wait_until_finished(reader, deadline))
        {
            crate::diag::write(&format!(
                "RUN readers stuck {}, killing process group",
                run.id
            ));
            kill_child(&child);
        }
        // 正常退出也清一遍进程组：CLI 退出后它起的 MCP 服务器、后台进程不该留下来。
        if let Some(pid) = pid {
            kill_process_group(pid);
        }
        let grace = Instant::now() + READER_KILL_GRACE;
        for reader in readers {
            finish_reader(reader, grace);
        }
        if let Ok(mut slot) = stdin_slot.lock() {
            *slot = None;
        }
        if let Ok(mut active) = app.state::<AppState>().active_runs.lock() {
            active.remove(&run.id);
        }
        let text = output.lock().map(|value| value.clone()).unwrap_or_default();
        let stderr_text = stderr_output
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default();
        let stopped = current_status(&app, &run.id).as_deref() == Some("stopped");
        let protocol_mode_failed =
            run.mode == RunMode::Plan && has_protocol_mode_error(&app, &run.id);
        if timed_out {
            let minutes = timeout.map(|limit| limit.as_secs() / 60).unwrap_or(0);
            finish(
                &app,
                &run,
                "failed",
                &text,
                Some(tr!(
                    "任务超过 {minutes} 分钟，已自动停止",
                    minutes = minutes
                )),
            );
        } else if stopped {
            finish(&app, &run, "stopped", &text, None);
        } else if let Some(error) = stdin_error {
            finish(&app, &run, "failed", &text, Some(error));
        } else if protocol_mode_failed {
            finish(
                &app,
                &run,
                "failed",
                &text,
                Some(tr!("当前智能体不支持规划模式")),
            );
        } else if status.success() {
            finish(&app, &run, "completed", &text, None);
        } else {
            let detail = stderr_text.trim();
            let error = if detail.is_empty() {
                tr!("运行时退出码：{code}", code = status.code().unwrap_or(-1))
            } else {
                tr!(
                    "运行时退出码：{code}\n{detail}",
                    code = status.code().unwrap_or(-1),
                    detail = truncate_error(detail, 4000)
                )
            };
            finish(&app, &run, "failed", &text, Some(error));
        }
    });
}

fn has_protocol_mode_error(app: &AppHandle, run_id: &str) -> bool {
    app.state::<AppState>()
        .lock_db()
        .ok()
        .and_then(|db| {
            db.query_row(
                "SELECT EXISTS(
                   SELECT 1 FROM run_events
                   WHERE run_id=?1 AND event_type='error'
                     AND (status=?2 OR content LIKE 'session/%失败：%' OR content='当前智能体不支持规划模式')
                 )",
                params![run_id, crate::protocol::MODE_ERROR_CODE],
                |row| row.get(0),
            )
            .ok()
        })
        .unwrap_or(false)
}

type StdinWriter = thread::JoinHandle<Result<Option<ChildStdin>, String>>;

/// 写线程结束后，需要保持打开的 stdin（Claude / CodeBuddy）交给槽位；返回发送失败的原因。
fn settle_stdin_writer(writer: StdinWriter, slot: &Mutex<Option<ChildStdin>>) -> Option<String> {
    match writer.join() {
        Ok(Ok(stdin)) => {
            if let (Some(stdin), Ok(mut slot)) = (stdin, slot.lock()) {
                *slot = Some(stdin);
            }
            None
        }
        Ok(Err(error)) => Some(error),
        Err(_) => Some(tr!("发送任务到运行时的线程异常退出")),
    }
}

#[cfg(test)]
fn runtime_stdin_payload(runtime_id: &str, prompt: &str) -> Vec<u8> {
    runtime::stdin_prompt(runtime_id, prompt).unwrap_or_else(|| prompt.as_bytes().to_vec())
}

/// Claude / CodeBuddy 一轮结束时的 `{"type":"result",...}`。
/// 冷启动关掉 stdin 进程才会退出；热进程只有出错才关。
fn is_stream_turn_result(parser_id: &str, value: &Value) -> bool {
    matches!(parser_id, "claude" | "codebuddy")
        && value.get("type").and_then(Value::as_str) == Some("result")
}

fn stream_result_is_error(value: &Value) -> bool {
    value.get("is_error").and_then(Value::as_bool) == Some(true)
        || matches!(
            value.get("subtype").and_then(Value::as_str),
            Some("error" | "error_during_execution")
        )
}

fn keep_warm_stdin(warm: bool, is_error: bool) -> bool {
    warm && !is_error
}

struct WarmTurn {
    run: QueuedRun,
    prompt: String,
}

enum WarmClaim {
    HandedOff,
    Spawn(u64),
    Shutdown,
}

enum WarmTurnEnd {
    Park,
    Release,
}

enum WarmParkMsg {
    Handoff {
        fingerprint: String,
        turn: WarmTurn,
        reply: mpsc::Sender<bool>,
    },
    Evict {
        reply: mpsc::Sender<()>,
    },
    Shutdown,
}

enum WarmSlot {
    Live {
        generation: u64,
    },
    Idle {
        generation: u64,
        tx: mpsc::Sender<WarmParkMsg>,
        fingerprint: String,
        at: Instant,
    },
}

struct WarmPoolState {
    slots: Mutex<HashMap<String, WarmSlot>>,
    cv: Condvar,
    shutdown: AtomicBool,
}

fn warm_pool_state() -> &'static WarmPoolState {
    static POOL: OnceLock<WarmPoolState> = OnceLock::new();
    POOL.get_or_init(|| WarmPoolState {
        slots: Mutex::new(HashMap::new()),
        cv: Condvar::new(),
        shutdown: AtomicBool::new(false),
    })
}

fn warm_slots() -> std::sync::MutexGuard<'static, HashMap<String, WarmSlot>> {
    warm_pool_state()
        .slots
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

pub fn shutdown_warm_pool() {
    let pool = warm_pool_state();
    pool.shutdown.store(true, Ordering::SeqCst);
    let drained: Vec<_> = {
        let mut slots = warm_slots();
        std::mem::take(&mut *slots).into_iter().collect()
    };
    for (_, slot) in drained {
        if let WarmSlot::Idle { tx, .. } = slot {
            let _ = tx.send(WarmParkMsg::Shutdown);
        }
    }
    pool.cv.notify_all();
}

fn release_warm_slot(key: &str, generation: u64) {
    let pool = warm_pool_state();
    let mut slots = warm_slots();
    let matches = match slots.get(key) {
        Some(WarmSlot::Live {
            generation: current,
        })
        | Some(WarmSlot::Idle {
            generation: current,
            ..
        }) => *current == generation,
        None => false,
    };
    if matches {
        slots.remove(key);
    }
    drop(slots);
    pool.cv.notify_all();
}

fn next_warm_generation() -> u64 {
    static GENERATION: AtomicU64 = AtomicU64::new(1);
    GENERATION.fetch_add(1, Ordering::SeqCst)
}

fn claim_spawn(key: &str) -> WarmClaim {
    let generation = next_warm_generation();
    warm_slots().insert(key.to_string(), WarmSlot::Live { generation });
    WarmClaim::Spawn(generation)
}

/// 池里没有进程就占坑并冷启动；有进程就等它空闲再把这一轮交过去。
fn warm_claim(key: &str, fingerprint: &str, turn: WarmTurn) -> WarmClaim {
    let pool = warm_pool_state();
    let mut slots = warm_slots();
    loop {
        if pool.shutdown.load(Ordering::SeqCst) {
            return WarmClaim::Shutdown;
        }
        let current = slots.get(key).map(|slot| match slot {
            WarmSlot::Live { .. } => None,
            WarmSlot::Idle {
                generation,
                fingerprint: parked,
                tx,
                ..
            } => Some((*generation, parked.clone(), tx.clone())),
        });
        match current {
            None => {
                let generation = next_warm_generation();
                slots.insert(key.to_string(), WarmSlot::Live { generation });
                return WarmClaim::Spawn(generation);
            }
            Some(None) => {
                slots = pool
                    .cv
                    .wait(slots)
                    .unwrap_or_else(|error| error.into_inner());
            }
            Some(Some((generation, parked, tx))) => {
                if parked != fingerprint {
                    drop(slots);
                    let (reply_tx, reply_rx) = mpsc::channel();
                    if tx.send(WarmParkMsg::Evict { reply: reply_tx }).is_err() {
                        return claim_spawn(key);
                    }
                    let _ = reply_rx.recv_timeout(Duration::from_secs(5));
                    slots = warm_slots();
                    continue;
                }
                slots.insert(key.to_string(), WarmSlot::Live { generation });
                drop(slots);
                let (reply_tx, reply_rx) = mpsc::channel();
                if tx
                    .send(WarmParkMsg::Handoff {
                        fingerprint: fingerprint.to_string(),
                        turn,
                        reply: reply_tx,
                    })
                    .is_err()
                {
                    return claim_spawn(key);
                }
                return match reply_rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(true) => {
                        crate::diag::write(&format!("WARM hit {key}"));
                        WarmClaim::HandedOff
                    }
                    Ok(false) => claim_spawn(key),
                    Err(_) => WarmClaim::Shutdown,
                };
            }
        }
    }
}

fn publish_warm_idle(
    key: &str,
    generation: u64,
    tx: &mpsc::Sender<WarmParkMsg>,
    fingerprint: &str,
) -> bool {
    let pool = warm_pool_state();
    let mut slots = warm_slots();
    if pool.shutdown.load(Ordering::SeqCst) {
        return false;
    }
    let still_ours = match slots.get(key) {
        Some(WarmSlot::Live {
            generation: current,
        })
        | Some(WarmSlot::Idle {
            generation: current,
            ..
        }) => *current == generation,
        None => false,
    };
    if !still_ours {
        return false;
    }
    let max = crate::warm_pool::max_idle();
    let mut idle: Vec<(Instant, String)> = slots
        .iter()
        .filter_map(|(slot_key, slot)| match slot {
            WarmSlot::Idle { at, .. } if slot_key != key => Some((*at, slot_key.clone())),
            _ => None,
        })
        .collect();
    idle.sort_by_key(|(at, _)| *at);
    while idle.len() >= max {
        let Some((_, old_key)) = idle.first().cloned() else {
            break;
        };
        idle.remove(0);
        if let Some(WarmSlot::Idle { tx, .. }) = slots.remove(&old_key) {
            let _ = tx.send(WarmParkMsg::Shutdown);
        }
    }
    slots.insert(
        key.to_string(),
        WarmSlot::Idle {
            generation,
            tx: tx.clone(),
            fingerprint: fingerprint.to_string(),
            at: Instant::now(),
        },
    );
    drop(slots);
    pool.cv.notify_all();
    crate::diag::write(&format!("WARM park {key}"));
    true
}

fn wait_warm_turn(
    key: &str,
    generation: u64,
    fingerprint: &str,
    tx: &mpsc::Sender<WarmParkMsg>,
    rx: &mpsc::Receiver<WarmParkMsg>,
    process_alive: &AtomicBool,
    child: &Arc<Mutex<Child>>,
) -> Option<WarmTurn> {
    if !publish_warm_idle(key, generation, tx, fingerprint) {
        return None;
    }
    let ttl = crate::warm_pool::idle_ttl();
    let parked = Instant::now();
    loop {
        if warm_pool_state().shutdown.load(Ordering::SeqCst)
            || !process_alive.load(Ordering::SeqCst)
        {
            release_warm_slot(key, generation);
            return None;
        }
        if process_exited(child) {
            release_warm_slot(key, generation);
            return None;
        }
        let remaining = ttl.saturating_sub(parked.elapsed());
        if remaining.is_zero() {
            crate::diag::write(&format!("WARM idle timeout {key}"));
            release_warm_slot(key, generation);
            return None;
        }
        match rx.recv_timeout(remaining.min(Duration::from_secs(1))) {
            Ok(WarmParkMsg::Handoff {
                fingerprint: next,
                turn,
                reply,
            }) => {
                if next != fingerprint {
                    let _ = reply.send(false);
                    release_warm_slot(key, generation);
                    return None;
                }
                let _ = reply.send(true);
                return Some(turn);
            }
            Ok(WarmParkMsg::Evict { reply }) => {
                release_warm_slot(key, generation);
                let _ = reply.send(());
                return None;
            }
            Ok(WarmParkMsg::Shutdown) => {
                release_warm_slot(key, generation);
                return None;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                release_warm_slot(key, generation);
                return None;
            }
        }
    }
}

fn collect_turn_env(app: &AppHandle, run: &QueuedRun) -> Vec<(String, String)> {
    let mut env = vec![("MULTARA_RUN_ID".into(), run.id.clone())];
    if let Ok(db) = app.state::<AppState>().lock_db() {
        if let Ok(task_id) = db.query_row(
            "SELECT id FROM tasks WHERE session_id = ?1 LIMIT 1",
            [&run.session_id],
            |row| row.get::<_, String>(0),
        ) {
            env.push(("MULTARA_TASK_ID".into(), task_id));
        }
        if let Ok(Some(node_run)) =
            crate::workflow::store::node_run_by_session(&db, &run.session_id)
        {
            env.push(("MULTARA_NODE_RUN_ID".into(), node_run.id));
        }
    }
    if let Some(ctl) = crate::ctl::register_run(&run.id, &run.session_id, &run.agent_id) {
        env.push(("MULTARA_CTL".into(), ctl));
    }
    env
}

#[derive(Clone)]
struct LineForward {
    generation: u64,
    tx: mpsc::Sender<Vec<u8>>,
}

fn pump_lines<R: Read + Send + 'static>(
    stream: R,
    slot: Arc<Mutex<Option<LineForward>>>,
    alive: Option<Arc<AtomicBool>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        for line in crate::process::BoundedLines(BufReader::new(stream)) {
            let mut bytes = line.into_bytes();
            bytes.push(b'\n');
            let current = slot.lock().ok().and_then(|guard| guard.clone());
            let Some(forward) = current else {
                continue;
            };
            if forward.tx.send(bytes).is_err() {
                if let Ok(mut guard) = slot.lock() {
                    if guard
                        .as_ref()
                        .is_some_and(|item| item.generation == forward.generation)
                    {
                        *guard = None;
                    }
                }
            }
        }
        if let Some(alive) = alive {
            alive.store(false, Ordering::SeqCst);
        }
    })
}

struct ChunkRead {
    rx: mpsc::Receiver<Vec<u8>>,
    buf: Vec<u8>,
    pos: usize,
}

impl Read for ChunkRead {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.buf.len() {
            match self.rx.recv() {
                Ok(chunk) => {
                    self.buf = chunk;
                    self.pos = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let count = (self.buf.len() - self.pos).min(out.len());
        out[..count].copy_from_slice(&self.buf[self.pos..self.pos + count]);
        self.pos += count;
        Ok(count)
    }
}

fn attach_forward(slot: &Mutex<Option<LineForward>>, generation: u64) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(LineForward { generation, tx });
    }
    rx
}

fn clear_forward(slot: &Mutex<Option<LineForward>>) {
    if let Ok(mut guard) = slot.lock() {
        *guard = None;
    }
}

fn process_exited(child: &Arc<Mutex<Child>>) -> bool {
    match child.lock() {
        Ok(mut process) => matches!(process.try_wait(), Ok(Some(_))),
        Err(_) => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn drive_warm(
    app: AppHandle,
    run: QueuedRun,
    prompt: String,
    provider: String,
    mut child: Child,
    fingerprint: String,
    key: String,
    generation: u64,
    overlay: crate::warm_pool::TaskOverlay,
) {
    let supervisor_alive = Arc::new(AtomicBool::new(true));
    let _supervisor_guard = SupervisorGuard(supervisor_alive.clone());
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdin_slot = Arc::new(Mutex::new(child.stdin.take()));
    let pid = child.id();
    let child = Arc::new(Mutex::new(child));
    let permissions = Arc::new(Mutex::new(HashMap::<String, mpsc::Sender<String>>::new()));
    let stdout_forward = Arc::new(Mutex::new(None));
    let stderr_forward = Arc::new(Mutex::new(None));
    let process_alive = Arc::new(AtomicBool::new(stdout.is_some()));
    let stdout_pump = stdout
        .map(|stream| pump_lines(stream, stdout_forward.clone(), Some(process_alive.clone())));
    let stderr_pump = stderr.map(|stream| pump_lines(stream, stderr_forward.clone(), None));
    let (park_tx, park_rx) = mpsc::channel();
    let mut next = Some((run, prompt, false));
    while let Some((run, prompt, follow_up)) = next.take() {
        let turn_env = collect_turn_env(&app, &run);
        if let Err(error) = overlay.write(&turn_env) {
            crate::diag::write(&format!("WARM env refresh failed {}: {error}", run.id));
        }
        match run_warm_turn(
            &app,
            &run,
            &prompt,
            &provider,
            follow_up,
            &child,
            &stdin_slot,
            &stdout_forward,
            &stderr_forward,
            &permissions,
            &supervisor_alive,
            &process_alive,
        ) {
            WarmTurnEnd::Park
                if process_alive.load(Ordering::SeqCst) && !process_exited(&child) =>
            {
                let _ = overlay.clear();
                match wait_warm_turn(
                    &key,
                    generation,
                    &fingerprint,
                    &park_tx,
                    &park_rx,
                    &process_alive,
                    &child,
                ) {
                    Some(turn) => next = Some((turn.run, turn.prompt, true)),
                    None => break,
                }
            }
            _ => break,
        }
    }
    let _ = overlay.clear();
    if let Ok(mut stdin) = stdin_slot.lock() {
        *stdin = None;
    }
    kill_child(&child);
    kill_process_group(pid);
    clear_forward(&stdout_forward);
    clear_forward(&stderr_forward);
    let grace = Instant::now() + READER_JOIN_TIMEOUT;
    if let Some(pump) = stdout_pump {
        finish_reader(pump, grace);
    }
    if let Some(pump) = stderr_pump {
        finish_reader(pump, grace);
    }
    overlay.remove();
    release_warm_slot(&key, generation);
}

fn drive_codex_warm(
    app: AppHandle,
    run: QueuedRun,
    prompt: String,
    cwd: String,
    mut child: Child,
    fingerprint: String,
    key: String,
    generation: u64,
    overlay: crate::warm_pool::TaskOverlay,
) {
    let supervisor_alive = Arc::new(AtomicBool::new(true));
    let _supervisor_guard = SupervisorGuard(supervisor_alive.clone());
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdin = child.stdin.take();
    let pid = child.id();
    let child = Arc::new(Mutex::new(child));
    let stderr_forward = Arc::new(Mutex::new(None));
    let process_alive = Arc::new(AtomicBool::new(true));
    let stderr_pump = stderr.map(|stream| pump_lines(stream, stderr_forward.clone(), None));
    let release = |overlay: crate::warm_pool::TaskOverlay| {
        let _ = overlay.clear();
        kill_child(&child);
        kill_process_group(pid);
        clear_forward(&stderr_forward);
        if let Some(pump) = stderr_pump {
            finish_reader(pump, Instant::now() + READER_JOIN_TIMEOUT);
        }
        overlay.remove();
        release_warm_slot(&key, generation);
    };
    let (Some(stdout), Some(stdin)) = (stdout, stdin) else {
        finish(&app, &run, "failed", "", Some(tr!("运行时标准输入不可用")));
        release(overlay);
        return;
    };
    let mut server = crate::codex_session::Server::attach(stdout, stdin);
    if let Err(error) = server.handshake() {
        finish(&app, &run, "failed", "", Some(error));
        server.shutdown();
        release(overlay);
        return;
    }
    let (park_tx, park_rx) = mpsc::channel();
    let mut next = Some((run, prompt));
    while let Some((run, prompt)) = next.take() {
        let turn_env = collect_turn_env(&app, &run);
        if let Err(error) = overlay.write(&turn_env) {
            crate::diag::write(&format!("WARM env refresh failed {}: {error}", run.id));
        }
        match run_codex_turn(
            &app,
            &run,
            &prompt,
            &cwd,
            &mut server,
            &child,
            &stderr_forward,
            &supervisor_alive,
            &process_alive,
        ) {
            WarmTurnEnd::Park
                if process_alive.load(Ordering::SeqCst) && !process_exited(&child) =>
            {
                let _ = overlay.clear();
                match wait_warm_turn(
                    &key,
                    generation,
                    &fingerprint,
                    &park_tx,
                    &park_rx,
                    &process_alive,
                    &child,
                ) {
                    Some(turn) => next = Some((turn.run, turn.prompt)),
                    None => break,
                }
            }
            _ => break,
        }
    }
    server.shutdown();
    release(overlay);
}

fn run_codex_turn(
    app: &AppHandle,
    run: &QueuedRun,
    prompt: &str,
    cwd: &str,
    server: &mut crate::codex_session::Server,
    child: &Arc<Mutex<Child>>,
    stderr_forward: &Arc<Mutex<Option<LineForward>>>,
    supervisor_alive: &Arc<AtomicBool>,
    process_alive: &Arc<AtomicBool>,
) -> WarmTurnEnd {
    if is_stopped(app, &run.id) {
        finish(app, run, "stopped", "", None);
        return WarmTurnEnd::Release;
    }
    if let Ok(mut active) = app.state::<AppState>().active_runs.lock() {
        active.insert(
            run.id.clone(),
            ActiveRun {
                child: child.clone(),
                supervisor_alive: supervisor_alive.clone(),
                session_id: run.session_id.clone(),
                agent_id: run.agent_id.clone(),
                provider: "codex".into(),
                stdin: Arc::new(Mutex::new(None)),
                permissions: Arc::new(Mutex::new(HashMap::new())),
            },
        );
    }
    let generation = Instant::now().elapsed().as_nanos() as u64;
    let stderr_rx = attach_forward(stderr_forward, generation);
    let output = Arc::new(Mutex::new(String::new()));
    let stderr_output = Arc::new(Mutex::new(String::new()));
    let event_seq = Arc::new(AtomicU32::new(0));
    let usage = Arc::new(Mutex::new(UsageAccumulator::new(
        run.model.clone(),
        run.runtime_id.clone(),
    )));
    let (event_tx, event_rx) = mpsc::channel();
    let stdout_reader = read_stream(
        app.clone(),
        run.id.clone(),
        run.session_id.clone(),
        run.agent_id.clone(),
        run.runtime_id.clone(),
        "codex".into(),
        run.mode,
        ChunkRead {
            rx: event_rx,
            buf: Vec::new(),
            pos: 0,
        },
        output.clone(),
        event_seq.clone(),
        run.user_message_id.clone(),
        usage,
        Arc::new(Mutex::new(None)),
        None,
    );
    let stderr_reader = read_error_stream(
        app.clone(),
        run.id.clone(),
        run.session_id.clone(),
        run.agent_id.clone(),
        ChunkRead {
            rx: stderr_rx,
            buf: Vec::new(),
            pos: 0,
        },
        stderr_output.clone(),
        event_seq,
    );
    let prepared = server.ensure_thread(cwd, &run.model, run.mode, &event_tx);
    let timeout = run_timeout(app);
    let outcome = match prepared {
        Ok(()) => {
            let deadline = timeout.map(|limit| Instant::now() + limit);
            server.turn(prompt, &event_tx, deadline, || is_stopped(app, &run.id))
        }
        Err(error) => crate::codex_session::TurnEnd::Failed(error),
    };
    drop(event_tx);
    clear_forward(stderr_forward);
    let grace = Instant::now() + READER_JOIN_TIMEOUT;
    finish_reader(stdout_reader, grace);
    finish_reader(stderr_reader, grace);
    let text = output.lock().map(|value| value.clone()).unwrap_or_default();
    forget_child(app, &run.id);
    if !process_exited(child) {
        process_alive.store(true, Ordering::SeqCst);
    } else {
        process_alive.store(false, Ordering::SeqCst);
    }
    match outcome {
        crate::codex_session::TurnEnd::Completed
            if process_alive.load(Ordering::SeqCst)
                && !warm_pool_state().shutdown.load(Ordering::SeqCst) =>
        {
            finish(app, run, "completed", &text, None);
            WarmTurnEnd::Park
        }
        crate::codex_session::TurnEnd::Stopped => {
            finish(app, run, "stopped", &text, None);
            WarmTurnEnd::Release
        }
        crate::codex_session::TurnEnd::TimedOut => {
            let minutes = timeout.map(|limit| limit.as_secs() / 60).unwrap_or(0);
            finish(
                app,
                run,
                "failed",
                &text,
                Some(tr!(
                    "任务超过 {minutes} 分钟，已自动停止",
                    minutes = minutes
                )),
            );
            WarmTurnEnd::Release
        }
        crate::codex_session::TurnEnd::Failed(error) => {
            finish(app, run, "failed", &text, Some(error));
            WarmTurnEnd::Release
        }
        crate::codex_session::TurnEnd::Completed => {
            finish(app, run, "failed", &text, Some(tr!("运行时已退出")));
            WarmTurnEnd::Release
        }
    }
}

fn drive_cursor_warm(
    app: AppHandle,
    run: QueuedRun,
    prompt: String,
    cwd: String,
    mut child: Child,
    fingerprint: String,
    key: String,
    generation: u64,
    overlay: crate::warm_pool::TaskOverlay,
    mcp_servers: Vec<Value>,
) {
    let supervisor_alive = Arc::new(AtomicBool::new(true));
    let _supervisor_guard = SupervisorGuard(supervisor_alive.clone());
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdin = child.stdin.take();
    let pid = child.id();
    let child = Arc::new(Mutex::new(child));
    let stderr_forward = Arc::new(Mutex::new(None));
    let process_alive = Arc::new(AtomicBool::new(true));
    let permissions = Arc::new(Mutex::new(HashMap::<String, mpsc::Sender<String>>::new()));
    let stderr_pump = stderr.map(|stream| pump_lines(stream, stderr_forward.clone(), None));
    let release = |overlay: crate::warm_pool::TaskOverlay| {
        let _ = overlay.clear();
        kill_child(&child);
        kill_process_group(pid);
        clear_forward(&stderr_forward);
        if let Some(pump) = stderr_pump {
            finish_reader(pump, Instant::now() + READER_JOIN_TIMEOUT);
        }
        overlay.remove();
        release_warm_slot(&key, generation);
    };
    let (Some(stdout), Some(stdin)) = (stdout, stdin) else {
        finish(&app, &run, "failed", "", Some(tr!("运行时标准输入不可用")));
        release(overlay);
        return;
    };
    let mut session = crate::protocol::AcpSession::attach(stdout, stdin);
    let (park_tx, park_rx) = mpsc::channel();
    let mut next = Some((run, prompt));
    while let Some((run, prompt)) = next.take() {
        let turn_env = collect_turn_env(&app, &run);
        if let Err(error) = overlay.write(&turn_env) {
            crate::diag::write(&format!("WARM env refresh failed {}: {error}", run.id));
        }
        match run_cursor_turn(
            &app,
            &run,
            &prompt,
            &cwd,
            &mcp_servers,
            &mut session,
            &child,
            &stderr_forward,
            &supervisor_alive,
            &process_alive,
            &permissions,
        ) {
            WarmTurnEnd::Park
                if process_alive.load(Ordering::SeqCst) && !process_exited(&child) =>
            {
                let _ = overlay.clear();
                match wait_warm_turn(
                    &key,
                    generation,
                    &fingerprint,
                    &park_tx,
                    &park_rx,
                    &process_alive,
                    &child,
                ) {
                    Some(turn) => next = Some((turn.run, turn.prompt)),
                    None => break,
                }
            }
            _ => break,
        }
    }
    session.shutdown();
    release(overlay);
}

fn run_cursor_turn(
    app: &AppHandle,
    run: &QueuedRun,
    prompt: &str,
    cwd: &str,
    mcp_servers: &[Value],
    session: &mut crate::protocol::AcpSession,
    child: &Arc<Mutex<Child>>,
    stderr_forward: &Arc<Mutex<Option<LineForward>>>,
    supervisor_alive: &Arc<AtomicBool>,
    process_alive: &Arc<AtomicBool>,
    permissions: &Arc<Mutex<HashMap<String, mpsc::Sender<String>>>>,
) -> WarmTurnEnd {
    if is_stopped(app, &run.id) {
        finish(app, run, "stopped", "", None);
        return WarmTurnEnd::Release;
    }
    if let Ok(mut active) = app.state::<AppState>().active_runs.lock() {
        active.insert(
            run.id.clone(),
            ActiveRun {
                child: child.clone(),
                supervisor_alive: supervisor_alive.clone(),
                session_id: run.session_id.clone(),
                agent_id: run.agent_id.clone(),
                provider: "cursor".into(),
                stdin: Arc::new(Mutex::new(None)),
                permissions: permissions.clone(),
            },
        );
    }
    let generation = Instant::now().elapsed().as_nanos() as u64;
    let stderr_rx = attach_forward(stderr_forward, generation);
    let output = Arc::new(Mutex::new(String::new()));
    let stderr_output = Arc::new(Mutex::new(String::new()));
    let event_seq = Arc::new(AtomicU32::new(0));
    let usage = Arc::new(Mutex::new(UsageAccumulator::new(
        run.model.clone(),
        run.runtime_id.clone(),
    )));
    let (event_tx, event_rx) = mpsc::channel();
    let stdout_reader = read_stream(
        app.clone(),
        run.id.clone(),
        run.session_id.clone(),
        run.agent_id.clone(),
        run.runtime_id.clone(),
        "wire".into(),
        run.mode,
        ChunkRead {
            rx: event_rx,
            buf: Vec::new(),
            pos: 0,
        },
        output.clone(),
        event_seq.clone(),
        run.user_message_id.clone(),
        usage,
        Arc::new(Mutex::new(None)),
        None,
    );
    let stderr_reader = read_error_stream(
        app.clone(),
        run.id.clone(),
        run.session_id.clone(),
        run.agent_id.clone(),
        ChunkRead {
            rx: stderr_rx,
            buf: Vec::new(),
            pos: 0,
        },
        stderr_output.clone(),
        event_seq,
    );
    let gate = crate::protocol::PermissionGate {
        prompt: permission_prompt(app),
        pending: permissions.clone(),
        notify: {
            let app = app.clone();
            let session_id = run.session_id.clone();
            let run_id = run.id.clone();
            Some(Arc::new(move |request_id: &str, params: Option<&Value>| {
                crate::channel::outbound::on_permission_request(
                    &app,
                    &session_id,
                    &run_id,
                    request_id,
                    params,
                );
            }))
        },
        on_decided: {
            let app = app.clone();
            let run_id = run.id.clone();
            Some(Arc::new(move |request_id: &str, option_id: &str| {
                record_permission_choice(&app, Some(&run_id), request_id, option_id);
            }))
        },
    };
    let resume_id = app.state::<AppState>().lock_db().ok().and_then(|db| {
        conversation::load_id(&db, &run.session_id, &run.agent_id, &run.runtime_id)
            .ok()
            .flatten()
    });
    let prepared = session.open(
        &run.runtime_id,
        run.mode,
        cwd,
        mcp_servers,
        resume_id.as_deref(),
        Some(&gate),
        &event_tx,
    );
    let timeout = run_timeout(app);
    let outcome = match prepared {
        Ok(()) => {
            let deadline = timeout.map(|limit| Instant::now() + limit);
            session.turn(prompt, Some(&gate), &event_tx, deadline, || {
                is_stopped(app, &run.id)
            })
        }
        Err(error) => crate::protocol::AcpTurnEnd::Failed(error),
    };
    drop(event_tx);
    clear_forward(stderr_forward);
    let grace = Instant::now() + READER_JOIN_TIMEOUT;
    finish_reader(stdout_reader, grace);
    finish_reader(stderr_reader, grace);
    let text = output.lock().map(|value| value.clone()).unwrap_or_default();
    forget_child(app, &run.id);
    process_alive.store(!process_exited(child), Ordering::SeqCst);
    if has_protocol_mode_error(app, &run.id) {
        finish(
            app,
            run,
            "failed",
            &text,
            Some(tr!("当前智能体不支持规划模式")),
        );
        return WarmTurnEnd::Release;
    }
    match outcome {
        crate::protocol::AcpTurnEnd::Completed
            if process_alive.load(Ordering::SeqCst)
                && !warm_pool_state().shutdown.load(Ordering::SeqCst) =>
        {
            finish(app, run, "completed", &text, None);
            WarmTurnEnd::Park
        }
        crate::protocol::AcpTurnEnd::Stopped => {
            finish(app, run, "stopped", &text, None);
            WarmTurnEnd::Release
        }
        crate::protocol::AcpTurnEnd::TimedOut => {
            let minutes = timeout.map(|limit| limit.as_secs() / 60).unwrap_or(0);
            finish(
                app,
                run,
                "failed",
                &text,
                Some(tr!(
                    "任务超过 {minutes} 分钟，已自动停止",
                    minutes = minutes
                )),
            );
            WarmTurnEnd::Release
        }
        crate::protocol::AcpTurnEnd::Failed(error) => {
            finish(app, run, "failed", &text, Some(error));
            WarmTurnEnd::Release
        }
        crate::protocol::AcpTurnEnd::Completed => {
            finish(app, run, "failed", &text, Some(tr!("运行时已退出")));
            WarmTurnEnd::Release
        }
    }
}

fn run_warm_turn(
    app: &AppHandle,
    run: &QueuedRun,
    prompt: &str,
    provider: &str,
    follow_up: bool,
    child: &Arc<Mutex<Child>>,
    stdin_slot: &StdinSlot,
    stdout_forward: &Arc<Mutex<Option<LineForward>>>,
    stderr_forward: &Arc<Mutex<Option<LineForward>>>,
    permissions: &Arc<Mutex<HashMap<String, mpsc::Sender<String>>>>,
    supervisor_alive: &Arc<AtomicBool>,
    process_alive: &Arc<AtomicBool>,
) -> WarmTurnEnd {
    if is_stopped(app, &run.id) {
        finish(app, run, "stopped", "", None);
        return WarmTurnEnd::Release;
    }
    let payload = if follow_up {
        runtime::stdin_follow_up(provider, prompt)
    } else {
        runtime::stdin_prompt_for_mode(provider, prompt, run.mode)
    };
    let Some(payload) = payload else {
        finish(app, run, "failed", "", Some(tr!("运行时标准输入不可用")));
        return WarmTurnEnd::Release;
    };
    if let Ok(mut active) = app.state::<AppState>().active_runs.lock() {
        active.insert(
            run.id.clone(),
            ActiveRun {
                child: child.clone(),
                supervisor_alive: supervisor_alive.clone(),
                session_id: run.session_id.clone(),
                agent_id: run.agent_id.clone(),
                provider: provider.to_string(),
                stdin: stdin_slot.clone(),
                permissions: permissions.clone(),
            },
        );
    }
    let generation = Instant::now().elapsed().as_nanos() as u64;
    let stdout_rx = attach_forward(stdout_forward, generation);
    let stderr_rx = attach_forward(stderr_forward, generation.wrapping_add(1));
    let output = Arc::new(Mutex::new(String::new()));
    let stderr_output = Arc::new(Mutex::new(String::new()));
    let event_seq = Arc::new(AtomicU32::new(0));
    let usage = Arc::new(Mutex::new(UsageAccumulator::new(
        run.model.clone(),
        run.runtime_id.clone(),
    )));
    let (done_tx, done_rx) = mpsc::channel();
    let stdout_reader = read_stream(
        app.clone(),
        run.id.clone(),
        run.session_id.clone(),
        run.agent_id.clone(),
        run.runtime_id.clone(),
        provider.to_string(),
        run.mode,
        ChunkRead {
            rx: stdout_rx,
            buf: Vec::new(),
            pos: 0,
        },
        output.clone(),
        event_seq.clone(),
        run.user_message_id.clone(),
        usage,
        stdin_slot.clone(),
        Some(done_tx),
    );
    let stderr_reader = read_error_stream(
        app.clone(),
        run.id.clone(),
        run.session_id.clone(),
        run.agent_id.clone(),
        ChunkRead {
            rx: stderr_rx,
            buf: Vec::new(),
            pos: 0,
        },
        stderr_output.clone(),
        event_seq,
    );
    let write_slot = stdin_slot.clone();
    let mut writer = Some(thread::spawn(move || -> Result<(), String> {
        let mut stdin = write_slot.lock().map_err(|_| tr!("运行时标准输入不可用"))?;
        let stdin = stdin.as_mut().ok_or_else(|| tr!("运行时标准输入不可用"))?;
        stdin
            .write_all(&payload)
            .and_then(|_| stdin.flush())
            .map_err(|error| tr!("发送任务到运行时失败：{error}", error = error))?;
        Ok(())
    }));
    let timeout = run_timeout(app);
    let started = Instant::now();
    let mut timed_out = false;
    let mut stdin_error = None;
    let mut result_error = None;
    let mut last_stop_check = Instant::now();
    loop {
        if stdin_error.is_none() && writer.as_ref().is_some_and(thread::JoinHandle::is_finished) {
            if let Some(handle) = writer.take() {
                match handle.join() {
                    Ok(Err(error)) => stdin_error = Some(error),
                    Err(_) => {
                        stdin_error = Some(tr!("发送任务到运行时的线程异常退出"));
                    }
                    Ok(Ok(())) => {}
                }
            }
        }
        if let Ok(is_error) = done_rx.try_recv() {
            result_error = Some(is_error);
            break;
        }
        let stop_due = last_stop_check.elapsed() >= SUPERVISOR_STOP_CHECK_INTERVAL;
        if stop_due {
            last_stop_check = Instant::now();
        }
        let timeout_due = timeout.is_some_and(|limit| started.elapsed() >= limit);
        timed_out |= timeout_due;
        let stopped = stop_due && is_stopped(app, &run.id);
        if stdin_error.is_some()
            || timeout_due
            || stopped
            || !process_alive.load(Ordering::SeqCst)
            || process_exited(child)
        {
            break;
        }
        thread::sleep(SUPERVISOR_POLL_INTERVAL);
    }
    clear_forward(stdout_forward);
    clear_forward(stderr_forward);
    let grace = Instant::now() + READER_JOIN_TIMEOUT;
    finish_reader(stdout_reader, grace);
    finish_reader(stderr_reader, grace);
    let parking = matches!(result_error, Some(false))
        && process_alive.load(Ordering::SeqCst)
        && !process_exited(child)
        && !timed_out
        && stdin_error.is_none()
        && !is_stopped(app, &run.id);
    if !parking {
        kill_child(child);
    }
    if let Some(handle) = writer.take() {
        match handle.join() {
            Ok(Err(error)) if stdin_error.is_none() => stdin_error = Some(error),
            _ => {}
        }
    }
    let text = output.lock().map(|value| value.clone()).unwrap_or_default();
    let stderr_text = stderr_output
        .lock()
        .map(|value| value.clone())
        .unwrap_or_default();
    forget_child(app, &run.id);
    let stopped = current_status(app, &run.id).as_deref() == Some("stopped");
    if timed_out {
        let minutes = timeout.map(|limit| limit.as_secs() / 60).unwrap_or(0);
        finish(
            app,
            run,
            "failed",
            &text,
            Some(tr!(
                "任务超过 {minutes} 分钟，已自动停止",
                minutes = minutes
            )),
        );
        return WarmTurnEnd::Release;
    }
    if stopped {
        finish(app, run, "stopped", &text, None);
        return WarmTurnEnd::Release;
    }
    if let Some(error) = stdin_error {
        finish(app, run, "failed", &text, Some(error));
        return WarmTurnEnd::Release;
    }
    if has_protocol_mode_error(app, &run.id) {
        finish(
            app,
            run,
            "failed",
            &text,
            Some(tr!("当前智能体不支持规划模式")),
        );
        return WarmTurnEnd::Release;
    }
    match result_error {
        Some(false)
            if process_alive.load(Ordering::SeqCst)
                && !process_exited(child)
                && !warm_pool_state().shutdown.load(Ordering::SeqCst) =>
        {
            finish(app, run, "completed", &text, None);
            WarmTurnEnd::Park
        }
        Some(true) => {
            finish(app, run, "failed", &text, Some(tr!("运行时返回了错误结果")));
            WarmTurnEnd::Release
        }
        _ => {
            let detail = stderr_text.trim();
            let error = if detail.is_empty() {
                tr!("运行时已退出")
            } else {
                tr!(
                    "运行时已退出\n{detail}",
                    detail = truncate_error(detail, 4000)
                )
            };
            finish(app, run, "failed", &text, Some(error));
            WarmTurnEnd::Release
        }
    }
}

fn close_active_stdin(app: &AppHandle, run_id: &str) {
    let state = app.state::<AppState>();
    let Ok(active) = state.active_runs.lock() else {
        return;
    };
    let Some(stdin_slot) = active.get(run_id).map(|run| run.stdin.clone()) else {
        return;
    };
    drop(active);
    let Ok(mut stdin) = stdin_slot.lock() else {
        return;
    };
    *stdin = None;
}

fn claude_control_response(value: &Value, locale: &str) -> Option<Value> {
    let request = value.get("request")?;
    if value.get("type").and_then(Value::as_str) != Some("control_request")
        || request.get("subtype").and_then(Value::as_str) != Some("can_use_tool")
    {
        return None;
    }
    let tool = request
        .get("tool_name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let response = if tool == "ExitPlanMode" {
        json!({
            "behavior": "deny",
            "message": crate::plan_prompts::exit_plan_denied(locale),
            "toolUseID": request.get("tool_use_id").cloned().unwrap_or(Value::Null)
        })
    } else {
        json!({
            "behavior": "allow",
            "updatedInput": request.get("input").cloned().unwrap_or_else(|| json!({})),
            "toolUseID": request.get("tool_use_id").cloned().unwrap_or(Value::Null)
        })
    };
    Some(json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": value.get("request_id").cloned().unwrap_or(Value::Null),
            "response": response
        }
    }))
}

fn respond_to_claude_control_request(value: &Value, stdin_slot: &StdinSlot, locale: &str) {
    let Some(response) = claude_control_response(value, locale) else {
        return;
    };
    let Ok(mut slot) = stdin_slot.lock() else {
        return;
    };
    let Some(stdin) = slot.as_mut() else {
        return;
    };
    let _ = serde_json::to_writer(&mut *stdin, &response)
        .and_then(|_| stdin.write_all(b"\n").map_err(serde_json::Error::io))
        .and_then(|_| stdin.flush().map_err(serde_json::Error::io));
}

fn truncate_error(value: &str, max_chars: usize) -> String {
    let chars = value.chars().collect::<Vec<_>>();
    if chars.len() <= max_chars {
        return value.to_string();
    }
    format!(
        "…{}",
        chars[chars.len() - max_chars..].iter().collect::<String>()
    )
}

/// `0` 或未设置 = 不限时（长任务可能跑很久）。正数按分钟封顶 1440。
fn run_timeout(app: &AppHandle) -> Option<Duration> {
    let state = app.state::<AppState>();
    let minutes = state
        .db
        .lock()
        .ok()
        .and_then(|db| {
            db.query_row(
                "SELECT value FROM app_settings WHERE key = 'runTimeoutMinutes'",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok()
        })
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    if minutes == 0 {
        return None;
    }
    Some(Duration::from_secs(minutes.clamp(1, 1440) * 60))
}

#[allow(clippy::too_many_arguments)]
fn read_stream<R: Read + Send + 'static>(
    app: AppHandle,
    run_id: String,
    session_id: String,
    agent_id: String,
    runtime_id: String,
    parser_id: String,
    run_mode: RunMode,
    stream: R,
    output: Arc<Mutex<String>>,
    event_seq: Arc<AtomicU32>,
    message_id: Option<String>,
    usage: Arc<Mutex<UsageAccumulator>>,
    stdin_slot: StdinSlot,
    warm_done: Option<mpsc::Sender<bool>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut previous: Option<TimelineItem> = None;
        let mut tool_files: HashMap<String, String> = HashMap::new();
        let mut tool_error_tracker = ToolErrorTracker::default();
        let mut tool_error_loop = None;
        let mut last_conversation_id: Option<String> = None;
        let mut usage_dirty = false;
        let mut last_usage_persist = Instant::now();
        // 正文/思考是逐 token 到达的：先攒着，约 STREAM_FLUSH_INTERVAL 才落库并发一次事件，
        // 否则每个 token 都整段 upsert + 整段 IPC。
        let pending = Arc::new(Mutex::new(PendingStream::new()));
        let stream_done = Arc::new(AtomicBool::new(false));
        // 读线程 panic 时也要让 flusher 退出。
        let done_guard = StreamDone(Arc::clone(&stream_done));
        let flusher = {
            let (app, run_id, session_id, agent_id) = (
                app.clone(),
                run_id.clone(),
                session_id.clone(),
                agent_id.clone(),
            );
            let (pending, stream_done) = (Arc::clone(&pending), Arc::clone(&stream_done));
            thread::spawn(move || {
                while !stream_done.load(Ordering::Relaxed) {
                    thread::sleep(STREAM_FLUSH_INTERVAL);
                    if let Ok(mut pending) = pending.lock() {
                        if pending.due() {
                            pending.flush(&app, &run_id, &session_id, &agent_id);
                        }
                    }
                }
            })
        };
        let locale = app
            .state::<AppState>()
            .lock_db()
            .ok()
            .map(|db| crate::app_locale::from_db(&db))
            .unwrap_or("zh-CN");
        let mut last_stop_check = Instant::now();
        // Claude 增量事件只有 index，没有 call id。同一条调用的后续片段写回同一行。
        let mut claude_blocks: HashMap<u64, (String, String)> = HashMap::new();
        let mut open_tools: HashMap<String, TimelineItem> = HashMap::new();
        let mut tool_flushed: HashMap<String, Instant> = HashMap::new();
        // 工具把上一句过程说明打断之后，下一句正文是新的回复，要换掉前面的过程文字。
        let mut text_after_tools = false;
        'lines: for line in crate::process::BoundedLines(BufReader::new(stream)) {
            // 每行都查一次数据库会和写事件抢全局锁；停止信号半秒内到达即可。
            if last_stop_check.elapsed() >= STOP_CHECK_INTERVAL {
                last_stop_check = Instant::now();
                if is_stopped(&app, &run_id) {
                    break;
                }
            }
            let mut warm_end = None;
            let parsed = serde_json::from_str::<Value>(&line).ok();
            if let Some(value) = &parsed {
                if parser_id == "claude" && run_mode == RunMode::Auto {
                    respond_to_claude_control_request(value, &stdin_slot, locale);
                }
                if value.get("type").and_then(Value::as_str) == Some("acp_modes") {
                    persist_acp_modes(&app, value);
                    continue;
                }
                if let Some(id) = conversation::id_from_value(value)
                    .filter(|id| last_conversation_id.as_ref() != Some(id))
                {
                    conversation::persist_id(&app, &session_id, &agent_id, &runtime_id, &id);
                    last_conversation_id = Some(id);
                }
                if let Ok(mut acc) = usage.lock() {
                    acc.note_model(value);
                    if crate::usage::mentions_usage(&line) {
                        usage_dirty |= acc.ingest_value(value);
                        if usage_dirty && last_usage_persist.elapsed() >= USAGE_PERSIST_INTERVAL {
                            persist_run_usage(&app, &run_id, &acc.finalize());
                            usage_dirty = false;
                            last_usage_persist = Instant::now();
                        }
                    }
                }
                // 冷启动收到 result 就关 stdin，进程才会退出。热进程成功的一轮留着 stdin。
                if is_stream_turn_result(&parser_id, value) {
                    if warm_done.is_some() {
                        warm_end = Some(stream_result_is_error(value));
                    } else {
                        close_active_stdin(&app, &run_id);
                    }
                }
            }
            let mut events = normalize_runtime_value(&parser_id, &line, parsed.clone());
            if matches!(parser_id.as_str(), "claude" | "codebuddy") {
                if let Some(value) = &parsed {
                    remember_claude_block(value, &events, &mut claude_blocks);
                    stamp_claude_tool_delta(value, &mut events, &claude_blocks);
                }
            }
            for mut event in events {
                if is_garbage_tool_use(&event) {
                    continue;
                }
                // Cursor 在回合结束后把 HTTP/2 心跳超时写成助手正文。回答已经出来了，这段不进回复。
                if event.event_type == "text" {
                    let notice = event
                        .content
                        .as_deref()
                        .map(scrub_ping_timeout_text)
                        .unwrap_or(PingTimeoutText::Keep);
                    match notice {
                        PingTimeoutText::Drop => {
                            let has_answer = output
                                .lock()
                                .map(|full| !full.trim().is_empty())
                                .unwrap_or(false);
                            if has_answer {
                                continue;
                            }
                        }
                        PingTimeoutText::Replace(text) => event.content = Some(text),
                        PingTimeoutText::Keep => {}
                    }
                }
                mark_text_after_tools(&mut event, &mut text_after_tools);
                if run_mode == RunMode::Auto
                    && event.event_type == "mode_change"
                    && event.tool.as_deref() == Some("ExitPlanMode")
                {
                    continue;
                }
                if event.event_type == "tool_result" {
                    if let Some(actor) = tool_error_tracker
                        .record(event.parent_call_id.as_deref(), is_tool_use_error(&event))
                    {
                        tool_error_loop = Some(actor);
                        break 'lines;
                    }
                }
                if event.event_type == "tool_use" {
                    maybe_capture_file_snapshot(
                        &app,
                        &run_id,
                        &session_id,
                        &agent_id,
                        message_id.as_deref(),
                        &event,
                        &mut tool_files,
                    );
                }
                if let Some(chunk) = event
                    .content
                    .as_deref()
                    .filter(|_| event.event_type == "text")
                {
                    if let Ok(mut full) = output.lock() {
                        if event.replaces_final_text {
                            full.clear();
                        }
                        full.push_str(chunk);
                    }
                }
                let merge = previous
                    .as_ref()
                    .is_some_and(|item| should_merge_timeline(item, &event));
                if matches!(event.event_type, "text" | "thinking") {
                    let Ok(mut pending) = pending.lock() else {
                        continue;
                    };
                    // 同一段正文/思考原地追加，不再每个 token 复制整段内容。
                    if merge && pending.item.is_some() {
                        pending.append(event);
                    } else {
                        pending.flush(&app, &run_id, &session_id, &agent_id);
                        let seq = event_seq.fetch_add(1, Ordering::SeqCst) + 1;
                        pending.start(timeline_item(seq, event));
                        previous = pending.item.as_ref().map(timeline_shell);
                    }
                    if pending.due() {
                        pending.flush(&app, &run_id, &session_id, &agent_id);
                    }
                    continue;
                }
                let open_seq = (event.event_type == "tool_use")
                    .then(|| event.call_id.as_ref())
                    .flatten()
                    .and_then(|call_id| open_tools.get(call_id).map(|item| item.seq));
                let seq = if let Some(seq) = open_seq {
                    seq
                } else {
                    match previous.as_ref().filter(|_| merge) {
                        Some(old) => old.seq,
                        None => event_seq.fetch_add(1, Ordering::SeqCst) + 1,
                    }
                };
                let mut item = timeline_item(seq, event);
                if let Some(call_id) = item
                    .call_id
                    .clone()
                    .filter(|_| item.event_type == "tool_use")
                {
                    if let Some(old) = open_tools.get(&call_id) {
                        item = merge_timeline_item(old, item);
                    }
                } else if let Some(old) = previous.as_ref().filter(|_| merge) {
                    item = merge_timeline_item(old, item);
                }
                if item.event_type == "tool_use" {
                    if let Some(call_id) = item.call_id.clone() {
                        let input_changed = match open_tools.get(&call_id) {
                            None => true,
                            Some(old) => old.input != item.input,
                        };
                        let due = match tool_flushed.get(&call_id) {
                            None => true,
                            Some(flushed) => flushed.elapsed() >= STREAM_FLUSH_INTERVAL,
                        };
                        open_tools.insert(call_id.clone(), item.clone());
                        previous = Some(item.clone());
                        if !input_changed && !due {
                            continue;
                        }
                        tool_flushed.insert(call_id, Instant::now());
                    }
                } else if item.event_type == "tool_result" {
                    if let Some(call_id) = item.call_id.clone() {
                        open_tools.remove(&call_id);
                        tool_flushed.remove(&call_id);
                    }
                }
                if let Ok(mut pending) = pending.lock() {
                    pending.flush(&app, &run_id, &session_id, &agent_id);
                    pending.clear();
                }
                persist_timeline_item(&app, &run_id, &session_id, &item);
                // 只有 tool_use 的参数会继续拼接，需要完整保留；其余只留合并判断用的骨架。
                previous = Some(if item.event_type == "tool_use" {
                    item.clone()
                } else {
                    timeline_shell(&item)
                });
                let affected_file = (item.event_type == "tool_result")
                    .then(|| {
                        item.call_id
                            .as_ref()
                            .and_then(|call_id| tool_files.get(call_id).cloned())
                    })
                    .flatten();
                let mut outgoing = run_event(&run_id, &session_id, &agent_id, "running");
                outgoing.replaces_final_text = item.replaces_final_text;
                outgoing.error =
                    (item.event_type == "error").then(|| item.content.clone().unwrap_or_default());
                outgoing.timeline_item = Some(item);
                outgoing.affected_file = affected_file;
                let _ = app.emit("run-event", outgoing);
            }
            if let Some(is_error) = warm_end {
                if !keep_warm_stdin(true, is_error) {
                    close_active_stdin(&app, &run_id);
                }
                if let Some(done) = &warm_done {
                    let _ = done.send(is_error);
                }
                break 'lines;
            }
        }
        for item in open_tools.values() {
            persist_timeline_item(&app, &run_id, &session_id, item);
            let mut outgoing = run_event(&run_id, &session_id, &agent_id, "running");
            outgoing.timeline_item = Some(item.clone());
            let _ = app.emit("run-event", outgoing);
        }
        drop(done_guard);
        let _ = flusher.join();
        if let Ok(mut pending) = pending.lock() {
            pending.flush(&app, &run_id, &session_id, &agent_id);
        }
        if let Ok(acc) = usage.lock() {
            persist_run_usage(&app, &run_id, &acc.finalize());
        }
        if let Some(actor) = tool_error_loop {
            abort_tool_error_loop(&app, &run_id, &session_id, &agent_id, &event_seq, &actor);
        }
    })
}

fn persist_acp_modes(app: &AppHandle, value: &Value) {
    let Some(runtime_id) = value.get("runtimeId").and_then(Value::as_str) else {
        return;
    };
    let modes = value.get("input").cloned().unwrap_or_else(|| json!([]));
    if let Ok(db) = app.state::<AppState>().lock_db() {
        let _ = db.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![format!("acpModes:{runtime_id}"), modes.to_string()],
        );
    }
}

/// stderr 不逐 token 合并，不需要 flusher；逐行归入批次，按时间或行数合并成一条 error 事件。
fn read_error_stream<R: Read + Send + 'static>(
    app: AppHandle,
    run_id: String,
    session_id: String,
    agent_id: String,
    stream: R,
    output: Arc<Mutex<String>>,
    event_seq: Arc<AtomicU32>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut batch = String::new();
        let mut batch_lines = 0usize;
        let mut last_emit: Option<Instant> = None;
        let mut last_stop_check = Instant::now();
        for line in crate::process::BoundedLines(BufReader::new(stream)) {
            if last_stop_check.elapsed() >= STOP_CHECK_INTERVAL {
                last_stop_check = Instant::now();
                if is_stopped(&app, &run_id) {
                    break;
                }
            }
            if line.trim().is_empty() || is_codex_cli_noise(&line) {
                continue;
            }
            let line = truncate_and_redact(&line, STDERR_LINE_CHARS);
            push_tail(&output, &line, STDERR_TAIL_BYTES);
            if !batch.is_empty() {
                batch.push('\n');
            }
            batch.push_str(&line);
            batch_lines += 1;
            // 首行立即发出；之后的刷屏行攒到间隔或行数上限再合并发送。
            if batch_lines >= STDERR_BATCH_MAX_LINES
                || last_emit.is_none_or(|at| at.elapsed() >= STDERR_BATCH_INTERVAL)
            {
                emit_error_batch(
                    &app,
                    &run_id,
                    &session_id,
                    &agent_id,
                    &event_seq,
                    &mut batch,
                );
                batch_lines = 0;
                last_emit = Some(Instant::now());
            }
        }
        emit_error_batch(
            &app,
            &run_id,
            &session_id,
            &agent_id,
            &event_seq,
            &mut batch,
        );
    })
}

fn emit_error_batch(
    app: &AppHandle,
    run_id: &str,
    session_id: &str,
    agent_id: &str,
    event_seq: &AtomicU32,
    batch: &mut String,
) {
    if batch.is_empty() {
        return;
    }
    let seq = event_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let item = timeline_item(seq, normalized("error", Some(std::mem::take(batch))));
    persist_timeline_item(app, run_id, session_id, &item);
    let mut outgoing = run_event(run_id, session_id, agent_id, "running");
    outgoing.error = item.content.clone();
    outgoing.timeline_item = Some(item);
    let _ = app.emit("run-event", outgoing);
}

/// 只保留末尾 `max_bytes` 字节（按字符边界），供失败时拼进错误详情。
fn push_tail(output: &Mutex<String>, line: &str, max_bytes: usize) {
    let Ok(mut text) = output.lock() else {
        return;
    };
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(line);
    if text.len() <= max_bytes {
        return;
    }
    let cut = (text.len() - max_bytes..text.len())
        .find(|index| text.is_char_boundary(*index))
        .unwrap_or(text.len());
    text.drain(..cut);
}

const STREAM_FLUSH_INTERVAL: Duration = Duration::from_millis(80);

struct StreamDone(Arc<AtomicBool>);

impl Drop for StreamDone {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// 只保留合并判断要用的字段，正文/参数/输出不复制。
fn timeline_shell(item: &TimelineItem) -> TimelineItem {
    TimelineItem {
        content: None,
        input: None,
        output: None,
        ..item.clone()
    }
}

/// 逐 token 到达的正文/思考：正在累积的 item（原地追加）+ 自上次发送以来新增的正文片段。
struct PendingStream {
    item: Option<TimelineItem>,
    chunk: String,
    dirty: bool,
    last_flush: Instant,
}

impl PendingStream {
    fn new() -> Self {
        Self {
            item: None,
            chunk: String::new(),
            dirty: false,
            last_flush: Instant::now(),
        }
    }

    fn start(&mut self, item: TimelineItem) {
        if item.event_type == "text" {
            self.chunk
                .push_str(item.content.as_deref().unwrap_or_default());
        }
        self.item = Some(item);
        self.dirty = true;
    }

    fn append(&mut self, event: NormalizedEvent) {
        let Some(item) = self.item.as_mut() else {
            return;
        };
        if let Some(content) = event.content.as_deref() {
            item.content
                .get_or_insert_with(String::new)
                .push_str(content);
            if item.event_type == "text" {
                self.chunk.push_str(content);
            }
        }
        item.replaces_final_text |= event.replaces_final_text;
        item.tool = event.tool.or(item.tool.take());
        item.call_id = event.call_id.or(item.call_id.take());
        item.input = event.input.or(item.input.take());
        item.output = event.output.or(item.output.take());
        item.parent_call_id = event.parent_call_id.or(item.parent_call_id.take());
        item.status = event.status.or(item.status.take());
        self.dirty = true;
    }

    fn due(&self) -> bool {
        self.dirty && self.last_flush.elapsed() >= STREAM_FLUSH_INTERVAL
    }

    fn clear(&mut self) {
        self.item = None;
        self.chunk.clear();
        self.dirty = false;
    }

    fn flush(&mut self, app: &AppHandle, run_id: &str, session_id: &str, agent_id: &str) {
        self.last_flush = Instant::now();
        let Some(item) = self.item.as_ref().filter(|_| self.dirty) else {
            return;
        };
        self.dirty = false;
        persist_timeline_item(app, run_id, session_id, item);
        let mut outgoing = run_event(run_id, session_id, agent_id, "running");
        outgoing.replaces_final_text = item.replaces_final_text;
        // 前端遇到 replacesFinalText 会用 chunk 整段替换正文，只发增量会把前面的内容截掉。
        outgoing.chunk = (!self.chunk.is_empty()).then(|| std::mem::take(&mut self.chunk));
        if item.replaces_final_text && outgoing.chunk.is_some() {
            outgoing.chunk = item.content.clone();
        }
        outgoing.timeline_item = Some(item.clone());
        let _ = app.emit("run-event", outgoing);
    }
}

fn persist_run_usage(app: &AppHandle, run_id: &str, usage: &TokenUsage) {
    if usage.total_tokens() == 0 && usage.cost_usd <= 0.0 {
        return;
    }
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return;
    };
    let _ = db.execute(
        "UPDATE agent_runs
         SET input_tokens = ?1, output_tokens = ?2, cache_read_tokens = ?3,
             cache_write_tokens = ?4, cost_usd = ?5, usage_model = ?6
         WHERE id = ?7",
        params![
            usage.input_tokens,
            usage.output_tokens,
            usage.cache_read_tokens,
            usage.cache_write_tokens,
            usage.cost_usd,
            usage.model,
            run_id,
        ],
    );
}

fn finish(
    app: &AppHandle,
    run: &QueuedRun,
    status: &'static str,
    output: &str,
    error: Option<String>,
) {
    let _span = crate::diag::span("finish_run");
    crate::diag::write(&format!("RUN end {} {status}", run.id));
    crate::ctl::unregister_run(&run.id);
    let state = app.state::<AppState>();
    let completed_at = Utc::now();
    let mut elapsed_ms = None;
    let mut member_runs = Vec::new();
    let mut parent_followups: Vec<crate::ops::task::ParentFollowup> = Vec::new();
    let mut plan_item = None;
    if let Ok(db) = state.lock_db() {
        elapsed_ms = db
            .query_row(
                "SELECT started_at FROM agent_runs WHERE id=?1",
                [&run.id],
                |row| row.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(&value).ok())
            .map(|started| {
                completed_at
                    .signed_duration_since(started.with_timezone(&Utc))
                    .num_milliseconds()
                    .max(0) as u64
            });
        let updated = db
            .execute(
                "UPDATE agent_runs SET status = ?1, completed_at = ?2
                 WHERE id = ?3 AND status IN ('queued', 'running')",
                params![status, completed_at.to_rfc3339(), run.id],
            )
            .unwrap_or(0);
        if updated == 0 {
            // 状态已被标成 failed/stopped，但没有 completed_at，界面收不到结束事件。
            let still_open: bool = db
                .query_row(
                    "SELECT completed_at IS NULL FROM agent_runs
                     WHERE id=?1 AND status IN ('failed', 'stopped')",
                    [&run.id],
                    |row| row.get(0),
                )
                .unwrap_or(false);
            if !still_open {
                return;
            }
            let _ = db.execute(
                "UPDATE agent_runs SET completed_at=?1 WHERE id=?2 AND completed_at IS NULL",
                params![completed_at.to_rfc3339(), run.id],
            );
        }
        let plan_failed: bool = db
            .query_row(
                "SELECT EXISTS(
                   SELECT 1 FROM run_events
                   WHERE run_id=?1 AND event_type='error'
                     AND (status=?2 OR content LIKE 'session/%失败：%' OR content='当前智能体不支持规划模式')
                 )",
                params![run.id, crate::protocol::MODE_ERROR_CODE],
                |row| row.get(0),
            )
            .unwrap_or(false);
        let auto_plan_submitted = run.mode == RunMode::Auto
            && db
                .query_row(
                    "SELECT EXISTS(
                       SELECT 1 FROM run_events
                       WHERE run_id=?1 AND event_type='tool_use' AND tool='ExitPlanMode'
                         AND COALESCE(json_extract(input_json, '$.plan'), '') != ''
                     )",
                    [&run.id],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap_or(false);
        if status == "completed"
            && (run.mode == RunMode::Plan || auto_plan_submitted)
            && !plan_failed
        {
            plan_item = persist_plan_artifact(&db, run, output, &completed_at.to_rfc3339()).ok();
        }
        if let Some(detail) = error.as_deref() {
            let seq: u32 = db
                .query_row(
                    "SELECT COALESCE(MAX(seq), 0) + 1 FROM run_events WHERE run_id=?1",
                    [&run.id],
                    |row| row.get(0),
                )
                .unwrap_or(1);
            let item = TimelineItem {
                seq,
                event_type: "error",
                call_id: None,
                tool: None,
                content: Some(truncate_and_redact(detail, 32_000)),
                input: None,
                output: None,
                created_at: completed_at.to_rfc3339(),
                replaces_final_text: false,
                parent_call_id: None,
                status: None,
                output_json: None,
            };
            let _ = db.execute(
                "INSERT INTO run_events
                 (id, run_id, session_id, seq, event_type, content, input_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'error', ?5, 'null', ?6)
                 ON CONFLICT(run_id, seq) DO UPDATE SET content=excluded.content",
                params![
                    format!("{}:{seq}", run.id),
                    run.id,
                    run.session_id,
                    seq,
                    item.content,
                    item.created_at
                ],
            );
            save_terminal_message(
                &db,
                run,
                status,
                output,
                error.as_deref(),
                elapsed_ms,
                &completed_at.to_rfc3339(),
            );
        } else {
            save_terminal_message(
                &db,
                run,
                status,
                output,
                None,
                elapsed_ms,
                &completed_at.to_rfc3339(),
            );
        }
        // 工作流里单个智能体节点的回答不解析 @ 派活，避免串到流程外
        // 卡片里的空回复和「评论：」都不解析 @。写了 @ 就会再触发对方。
        let card_mentions =
            matches!(classify_card_reply(output), CardReply::Reply(_)) || !is_card_reply(&db, run);
        if status == "completed"
            && card_mentions
            && !crate::workflow::is_plain_agent_node_session(&db, &run.session_id)
        {
            let now = completed_at.to_rfc3339();
            if let Ok(created) = dispatch_mentions(&db, &run.id, output, &now) {
                member_runs = created;
            }
        }
        if let Some(automation_run_id) = run.session_id.strip_prefix("automation-run:") {
            let active: u32 = db
                .query_row(
                    "SELECT COUNT(*) FROM agent_runs
                     WHERE session_id=?1 AND status IN ('queued', 'running')",
                    [&run.session_id],
                    |row| row.get(0),
                )
                .unwrap_or(1);
            if active == 0 {
                let failed: u32 = db
                    .query_row(
                        "SELECT COUNT(*) FROM agent_runs
                         WHERE session_id=?1 AND status IN ('failed', 'stopped')",
                        [&run.session_id],
                        |row| row.get(0),
                    )
                    .unwrap_or(1);
                let automation_status = if failed == 0 { "completed" } else { "failed" };
                let reason_code = (failed > 0).then_some("runtime_failed");
                let _ = db.execute(
                    "UPDATE automation_runs SET status=?1, completed_at=?2, reason_code=?3,
                     failure_reason=?4 WHERE id=?5",
                    params![
                        automation_status,
                        Utc::now().to_rfc3339(),
                        reason_code,
                        error.as_deref(),
                        automation_run_id
                    ],
                );
                let _ = db.execute(
                    "UPDATE webhook_deliveries SET status=?1, reason_code=?2
                     WHERE automation_run_id=?3",
                    params![
                        if failed == 0 { "dispatched" } else { "failed" },
                        reason_code,
                        automation_run_id
                    ],
                );
                let _ =
                    crate::ops::automation::publish_result(&db, &run.session_id, automation_status);
            }
        }
        let _ = crate::ops::task::sync_from_run(
            &db,
            &run.session_id,
            status,
            &completed_at.to_rfc3339(),
        );
        if status == "completed" || status == "failed" {
            let now = completed_at.to_rfc3339();
            if let Ok(Some(followup)) =
                crate::ops::task::maybe_resume_parent(&db, &run.session_id, &now)
            {
                parent_followups.push(followup);
            }
            // 子任务可能在负责人 run 还没结束时收口；run 结束后补一次汇总检查。
            if let Ok(Some(followup)) =
                crate::ops::task::maybe_resume_after_run(&db, &run.session_id, &run.agent_id, &now)
            {
                parent_followups.push(followup);
            }
        }
    }
    if let Some(turn_id) = &run.turn_id {
        let _ = session::complete_turn(app, turn_id);
    }
    emit_deleted_snapshots(app, run);
    if let Some(item) = plan_item {
        let mut outgoing = run_event(&run.id, &run.session_id, &run.agent_id, "running");
        outgoing.timeline_item = Some(item);
        let _ = app.emit("run-event", outgoing);
    }
    if let Ok(db) = app.state::<AppState>().lock_db() {
        let _ = crate::snapshot_db::cleanup_old_snapshots(&db);
    }
    emit(
        app,
        run,
        status,
        (status == "completed" && !output.trim().is_empty()).then(|| output.trim().to_string()),
        error,
        elapsed_ms,
    );
    for (run_id, agent_id) in &member_runs {
        notify_run(app, run_id, &run.session_id, agent_id, "queued");
    }
    for followup in &parent_followups {
        // 桥接消息已写入父会话/来源会话；通知前端重载，避免只刷新子任务会话。
        let _ = app.emit("session-messages-changed", &followup.parent_session_id);
        if let Some(run_id) = &followup.resume_run_id {
            notify_run(
                app,
                run_id,
                &followup.parent_session_id,
                &followup.parent_agent_id,
                "queued",
            );
        }
    }
    crate::channel::outbound::on_run_finished(app, &run.session_id);
    crate::channel::feishu_send::notify_sends(app, &run.id);
    crate::workflow::runtime::on_agent_run_finished(app, &run.session_id);
    dispatch(app.clone());
}

fn persist_plan_artifact(
    db: &rusqlite::Connection,
    run: &QueuedRun,
    output: &str,
    created_at: &str,
) -> Result<TimelineItem, String> {
    let plan_markdown = crate::plan::recorded_plan_markdown(db, &run.id, &run.runtime_id);
    let source_meta = run
        .user_message_id
        .as_deref()
        .and_then(|message_id| {
            db.query_row(
                "SELECT source_meta_json FROM messages WHERE id=?1",
                [message_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten()
        })
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    let changed_files = run
        .user_message_id
        .as_deref()
        .map(|message_id| changed_snapshot_files(db, message_id))
        .unwrap_or_default();
    let artifact = crate::plan::assemble_plan_artifact(
        plan_markdown.as_deref(),
        output,
        source_meta.as_ref(),
        changed_files,
    );
    let input = crate::plan::artifact_input(&artifact);
    let seq: u32 = db
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM run_events WHERE run_id=?1",
            [&run.id],
            |row| row.get(0),
        )
        .unwrap_or(1);
    db.execute(
        "INSERT INTO run_events
         (id, run_id, session_id, seq, event_type, input_json, created_at)
         VALUES (?1, ?2, ?3, ?4, 'plan', ?5, ?6)",
        params![
            uuid::Uuid::new_v4().to_string(),
            run.id,
            run.session_id,
            seq,
            input.to_string(),
            created_at
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(TimelineItem {
        seq,
        event_type: "plan",
        call_id: None,
        tool: None,
        content: None,
        input: Some(input),
        output: None,
        created_at: created_at.to_string(),
        replaces_final_text: false,
        parent_call_id: None,
        status: None,
        output_json: None,
    })
}

/// 这一轮的用户消息已经随撤回删掉。没有 turn 的会话不在这里判断，避免把任务的停止说明吞掉。
fn chat_prompt_withdrawn(db: &rusqlite::Connection, run: &QueuedRun) -> bool {
    let Some(turn_id) = run.turn_id.as_deref().filter(|id| !id.is_empty()) else {
        return false;
    };
    let linked: Option<String> = db
        .query_row(
            "SELECT user_message_id FROM agent_turns WHERE id=?1",
            [turn_id],
            |row| row.get(0),
        )
        .ok();
    let Some(message_id) = linked else {
        return true;
    };
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)",
            [message_id],
            |row| row.get(0),
        )
        .unwrap_or(true);
    !exists
}

fn changed_snapshot_files(db: &rusqlite::Connection, message_id: &str) -> Vec<String> {
    let Ok(mut statement) = db.prepare(
        "SELECT DISTINCT s.workspace_id, s.file_path, COALESCE(w.work_path, '')
         FROM turn_file_snapshots s
         LEFT JOIN workspaces w ON w.id=s.workspace_id
         WHERE s.message_id=?1 AND s.file_path != '' ORDER BY s.file_path",
    ) else {
        return Vec::new();
    };
    statement
        .query_map([message_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|(workspace_id, file_path, work_path)| {
            let before =
                crate::snapshot_db::get_snapshot_content(db, message_id, &workspace_id, &file_path)
                    .ok()?;
            let current =
                std::fs::read_to_string(std::path::Path::new(&work_path).join(&file_path));
            (!matches!(current.as_deref(), Ok(content) if content == before)).then_some(file_path)
        })
        .collect()
}

fn run_reply_texts(db: &rusqlite::Connection, run_id: &str) -> Vec<String> {
    let Ok(mut statement) = db.prepare(
        "SELECT content FROM messages
         WHERE run_id=?1 AND id != ?2 AND message_kind='message'",
    ) else {
        return Vec::new();
    };
    statement
        .query_map(params![run_id, format!("run:{run_id}")], |row| row.get(0))
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect()
}

fn plain_reply(text: &str) -> String {
    text.replace("**", "")
        .replace('`', "")
        .replace('|', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("")
}

/// 收口正文和已经发出的 session reply 是同一段结论。
fn closing_repeats_reply(replies: &[String], final_text: &str) -> bool {
    if replies.is_empty() {
        return false;
    }
    let final_plain = plain_reply(final_text);
    if final_plain.chars().count() < 8 {
        return true;
    }
    replies.iter().any(|reply| {
        let reply_plain = plain_reply(reply);
        if reply_plain.is_empty() {
            return false;
        }
        let shared = final_plain
            .chars()
            .zip(reply_plain.chars())
            .take_while(|(left, right)| left == right)
            .count();
        shared >= 4 || reply_plain.contains(&final_plain) || final_plain.contains(&reply_plain)
    })
}

fn save_terminal_message(
    db: &rusqlite::Connection,
    run: &QueuedRun,
    status: &str,
    output: &str,
    failure_reason: Option<&str>,
    elapsed_ms: Option<u64>,
    created_at: &str,
) {
    let final_text = output.trim();
    let message_id = format!("run:{}", run.id);
    // session reply 已经把结论写进会话。收口时的正文经常是同一段的再说一遍，不再另存一条。
    if status == "completed" && closing_repeats_reply(&run_reply_texts(db, &run.id), final_text) {
        let _ = db.execute("DELETE FROM messages WHERE id=?1", [&message_id]);
        return;
    }
    let prior = if status == "stopped" && final_text.is_empty() {
        db.query_row(
            "SELECT content FROM messages WHERE id = ?1",
            [&message_id],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty() && text != "运行已停止。")
    } else {
        None
    };
    // 提问已经撤回时，不要再补一条「运行已停止。」。有正文的停止说明仍保留。
    if status == "stopped"
        && final_text.is_empty()
        && prior.is_none()
        && chat_prompt_withdrawn(db, run)
    {
        let _ = db.execute("DELETE FROM messages WHERE id=?1", [&message_id]);
        return;
    }
    let quick_actions_json = "[]".to_string();
    let parents: Option<(String, Option<String>)> = db
        .query_row(
            "SELECT parent.agent_id, grand.agent_id
             FROM agent_runs child
             JOIN agent_runs parent ON parent.id = child.parent_run_id
             LEFT JOIN agent_runs grand ON grand.id = parent.parent_run_id
             WHERE child.id = ?1",
            [&run.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();
    // 负责人接队员的中途进展：话回到这张卡片。空正文表示他决定不回复。
    let card_reply = parents
        .as_ref()
        .and_then(|(_, grand)| grand.as_ref())
        .is_some_and(|grand| grand == &run.agent_id);
    let (content, message_kind) = if card_reply && status == "completed" {
        match classify_card_reply(&final_text) {
            CardReply::Silent => {
                let _ = db.execute("DELETE FROM messages WHERE id=?1", [&message_id]);
                return;
            }
            CardReply::Note(text) => (text, "card_note"),
            CardReply::Reply(text) => (text, "message"),
        }
    } else {
        let message_kind = if status == "completed" && final_text.is_empty() {
            "no_response"
        } else {
            "message"
        };
        let content = match status {
            "completed" if final_text.is_empty() => tr!("运行已完成，但运行时没有返回文本。"),
            "completed" => final_text.to_string(),
            "stopped" if !final_text.is_empty() => final_text.to_string(),
            "stopped" => prior.clone().unwrap_or_else(|| "运行已停止。".to_string()),
            _ if !final_text.is_empty() => final_text.to_string(),
            _ => tr!("这次运行没有成功完成。"),
        };
        (content, message_kind)
    };
    let parent_agent_id = parents.as_ref().map(|(agent, _)| agent.clone());
    let (audience_type, audience_id) = if parent_agent_id.is_some() {
        ("agent", parent_agent_id)
    } else {
        ("user", None)
    };
    let _ = db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, run_id, agent_id, audience_type, audience_id,
          failure_reason, elapsed_ms, message_kind, quick_actions_json, created_at)
         VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(id) DO UPDATE SET
           content=excluded.content, failure_reason=excluded.failure_reason,
           elapsed_ms=excluded.elapsed_ms, message_kind=excluded.message_kind,
           quick_actions_json=excluded.quick_actions_json,
           agent_id=excluded.agent_id, audience_type=excluded.audience_type,
           audience_id=excluded.audience_id",
        params![
            format!("run:{}", run.id),
            run.session_id,
            run.turn_id,
            content,
            run.id,
            run.agent_id,
            audience_type,
            audience_id,
            failure_reason.map(|value| truncate_and_redact(value, 32_000)),
            elapsed_ms.map(|value| value as i64),
            message_kind,
            quick_actions_json,
            created_at
        ],
    );
    place_reply_before_assignments(db, run, &format!("run:{}", run.id), created_at);
}

/// 派活消息在工具调用时就落库，而本轮正文要等收口才落库，时间线会变成「卡片在前、回答在后」。
/// 本轮派过活时，把正文挪到第一条派活之前一毫秒，保证先回答、再出现 @成员 的卡片。
fn place_reply_before_assignments(
    db: &rusqlite::Connection,
    run: &QueuedRun,
    message_id: &str,
    finished_at: &str,
) {
    let first: Option<String> = db
        .query_row(
            "SELECT MIN(created_at) FROM messages
             WHERE session_id=?1 AND message_kind='assignment' AND agent_id=?2
               AND created_at >= (SELECT created_at FROM agent_runs WHERE id=?3)
               AND created_at <= ?4",
            params![run.session_id, run.agent_id, run.id, finished_at],
            |row| row.get(0),
        )
        .ok()
        .flatten();
    let Some(first) = first else { return };
    let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(&first) else {
        return;
    };
    let earlier = (parsed - chrono::Duration::milliseconds(1)).to_rfc3339();
    let _ = db.execute(
        "UPDATE messages SET created_at=?1 WHERE id=?2 AND created_at > ?1",
        params![earlier, message_id],
    );
}

/// 回答里以 `@成员` 开头的段落即派活（对齐 multica 的 @mention）：
/// 去掉 @ 后的指令，连同紧跟着的清单或多段说明，在同一会话里唤起被 @ 的智能体。
/// 这些段落从总管自己的正文里移走，避免同一句话出现两次。对方的回复和中途回报都回到这张卡片。
fn mention_hit(
    paragraph: &str,
    agents: &[(String, String)],
    link: &Regex,
) -> Option<(String, usize)> {
    if let Some(caps) = link.captures(paragraph) {
        let id = caps[1].to_string();
        if agents.iter().any(|(agent_id, _)| *agent_id == id) {
            return Some((id, caps.get(0).map_or(0, |m| m.end())));
        }
    } else if let Some(rest) = paragraph.trim_start().strip_prefix('@') {
        let offset = paragraph.len() - rest.len();
        if let Some((id, name)) = agents
            .iter()
            .find(|(_, name)| rest.starts_with(name.as_str()))
        {
            return Some((id.clone(), offset + name.len()));
        }
    }
    None
}

#[derive(Debug)]
enum CardReply {
    Silent,
    Note(String),
    Reply(String),
}

fn is_card_reply(db: &rusqlite::Connection, run: &QueuedRun) -> bool {
    db.query_row(
        "SELECT grand.agent_id = ?2
         FROM agent_runs child
         JOIN agent_runs parent ON parent.id = child.parent_run_id
         JOIN agent_runs grand ON grand.id = parent.parent_run_id
         WHERE child.id = ?1",
        params![run.id, run.agent_id],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

/// 去掉段首的 @名字 或 mention 链接，留下后面的正文。
fn strip_leading_mention(text: &str) -> &str {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some(marker) = rest.find("](mention://") {
            let after = &rest[marker + "](mention://".len()..];
            if let Some(close) = after.find(')') {
                let consumed = marker + "](mention://".len() + close + 1;
                return rest[consumed..]
                    .trim_start_matches(|c: char| c.is_whitespace() || "，,：:、".contains(c));
            }
        }
    }
    if let Some(rest) = trimmed.strip_prefix('@') {
        let cut = rest
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace() || matches!(*c, '（' | '(' | '，' | ',' | '：' | ':' | '、')
            })
            .map(|(index, _)| index)
            .unwrap_or(rest.len());
        if cut > 0 {
            return rest[cut..]
                .trim_start_matches(|c: char| c.is_whitespace() || "，,：:、".contains(c));
        }
    }
    trimmed
}

fn unwrap_parens(text: &str) -> &str {
    let trimmed = text.trim();
    for (open, close) in [('（', '）'), ('(', ')')] {
        if let Some(inner) = trimmed
            .strip_prefix(open)
            .and_then(|rest| rest.strip_suffix(close))
        {
            return inner.trim();
        }
    }
    trimmed
}

/// 「无补充 / 本轮不回复」这类套话。前面可以带 @名字。真正的要求不会整段都是这些词。
fn is_declination(text: &str) -> bool {
    let original = text.trim();
    if original.is_empty() {
        return false;
    }
    let stripped = unwrap_parens(strip_leading_mention(original));
    let compact: String = stripped
        .chars()
        .filter(|c| {
            !c.is_whitespace() && !"，,。．.！!；;：:、（）()【】[]「」\"'“”‘’…".contains(*c)
        })
        .flat_map(|c| c.to_lowercase())
        .collect();
    if compact.is_empty() {
        return strip_leading_mention(original).trim().is_empty();
    }
    const PHRASES: &[&str] = &[
        "没有要补充的",
        "沒有要補充的",
        "没有要补充",
        "沒有要補充",
        "无需补充",
        "無需補充",
        "无补充",
        "無補充",
        "没有补充",
        "沒有補充",
        "本轮不回复",
        "本輪不回覆",
        "这轮不回复",
        "這輪不回覆",
        "暂不回复",
        "暫不回覆",
        "先不回复",
        "先不回覆",
        "不用回复",
        "不用回覆",
        "无需回复",
        "無需回覆",
        "不回复",
        "不回覆",
        "nothingtoadd",
        "willnotreply",
        "wontreply",
        "noreply",
        "noresponse",
    ];
    let mut rest = compact.as_str();
    while !rest.is_empty() {
        let Some(phrase) = PHRASES.iter().find(|phrase| rest.starts_with(*phrase)) else {
            return false;
        };
        rest = &rest[phrase.len()..];
    }
    true
}

/// 收口时会故意不落消息的正文：空着，或整段都是「不回复」套话。
pub(crate) fn terminal_text_is_silent(text: &str) -> bool {
    matches!(classify_card_reply(text), CardReply::Silent)
}

/// 负责人接中途进展时的正文：空着或「不回复」套话都不展示；「评论：」留在卡片里但不 @；其余才会 @ 回去。
fn classify_card_reply(text: &str) -> CardReply {
    let trimmed = text.trim();
    if trimmed.is_empty() || is_declination(trimmed) {
        return CardReply::Silent;
    }
    let note = ["评论：", "评论:", "comment:", "Comment:"]
        .iter()
        .find_map(|prefix| trimmed.strip_prefix(prefix));
    if let Some(rest) = note {
        let rest = strip_leading_mention(rest.trim()).trim();
        if rest.is_empty() || is_declination(rest) {
            return CardReply::Silent;
        }
        return CardReply::Note(rest.to_string());
    }
    CardReply::Reply(trimmed.to_string())
}

fn looks_like_list(paragraph: &str) -> bool {
    let trimmed = paragraph.trim_start().trim_start_matches('*').trim_start();
    trimmed.starts_with("- ")
        || trimmed.starts_with("1）")
        || trimmed.starts_with("1)")
        || trimmed.starts_with("1.")
        || trimmed.starts_with("（1）")
}
fn dispatch_mentions(
    db: &rusqlite::Connection,
    leader_run_id: &str,
    output: &str,
    now: &str,
) -> Result<Vec<(String, String)>, String> {
    if !output.contains('@') {
        return Ok(Vec::new());
    }
    let (session_id, turn_id, leader_id, parent_run_id, mode): (
        String,
        Option<String>,
        String,
        Option<String>,
        String,
    ) = db
        .query_row(
            "SELECT session_id, turn_id, agent_id, parent_run_id, mode
             FROM agent_runs WHERE id = ?1",
            [leader_run_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .map_err(|error| error.to_string())?;
    // 成员也能继续 @ 别人。卡片的对方（直接上级）可以被 @ 回来；再往上的人不许跳卡。
    // 来回不设次数上限。沿 parent_run_id 收集祖先只为挡住跳卡，遇到环就停。
    let counterpart: Option<String> = parent_run_id.as_deref().and_then(|id| {
        db.query_row(
            "SELECT agent_id FROM agent_runs WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .ok()
    });
    let mut ancestors: Vec<String> = vec![leader_id.clone()];
    let mut seen_runs = HashSet::new();
    let mut cursor = parent_run_id.clone();
    while let Some(id) = cursor {
        if !seen_runs.insert(id.clone()) {
            break;
        }
        let row: (String, Option<String>) = db
            .query_row(
                "SELECT agent_id, parent_run_id FROM agent_runs WHERE id = ?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|error| error.to_string())?;
        ancestors.push(row.0);
        cursor = row.1;
    }
    if mode == "plan" || crate::plan::latest_awaiting_plan(db, &session_id)?.is_some() {
        return Ok(Vec::new());
    }
    let already: u32 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs WHERE parent_run_id = ?1",
            [leader_run_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if already > 0 {
        return Ok(Vec::new());
    }
    let mut agents: Vec<(String, String)> = db
        .prepare("SELECT id, name FROM agents")
        .map_err(|error| error.to_string())?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()
        .map_err(|error| error.to_string())?;
    agents.retain(|(id, _)| {
        if id == &leader_id {
            return false;
        }
        counterpart.as_ref().is_some_and(|other| other == id) || !ancestors.contains(id)
    });
    // 名字长的优先，避免「前端」吃掉「前端队长」。
    agents.sort_by_key(|(_, name)| std::cmp::Reverse(name.chars().count()));
    let link =
        Regex::new(r"^\s*\[@?[^\]]+\]\(mention://agent/([^)\s]+)\)").map_err(|e| e.to_string())?;

    let paragraphs: Vec<&str> = output.split("\n\n").collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut jobs: Vec<(String, String)> = Vec::new();
    let mut dropped_declination = false;
    let mut index = 0;
    while index < paragraphs.len() {
        let paragraph = paragraphs[index];
        let Some((id, end)) = mention_hit(paragraph, &agents, &link) else {
            kept.push(paragraph);
            index += 1;
            continue;
        };
        let mut instruction = paragraph[end..]
            .trim_start_matches(|c: char| c.is_whitespace() || "，,：:、".contains(c))
            .trim()
            .to_string();
        index += 1;
        // 「@名字 两件事：」后面的空行分段仍是同一段派活，要整段进卡片。
        // 一句已经说完的指令（不以冒号结尾、下一段也不是清单）留给负责人自己的正文。
        let absorb = instruction.is_empty()
            || instruction.ends_with('：')
            || instruction.ends_with(':')
            || paragraphs
                .get(index)
                .is_some_and(|next| looks_like_list(next));
        if absorb {
            while index < paragraphs.len() {
                if mention_hit(paragraphs[index], &agents, &link).is_some() {
                    break;
                }
                let next = paragraphs[index].trim();
                index += 1;
                if next.is_empty() {
                    continue;
                }
                if !instruction.is_empty() {
                    instruction.push_str("\n\n");
                }
                instruction.push_str(next);
            }
        }
        if instruction.is_empty() {
            kept.push(paragraph);
        } else if is_declination(&instruction) {
            // 「@对方（无补充，本轮不回复）」不是派活。留下这段会再触发对方。
            dropped_declination = true;
        } else {
            jobs.push((id, instruction));
        }
    }
    if jobs.is_empty() {
        if dropped_declination {
            let remaining = kept.join("\n\n").trim().to_string();
            let message_id = format!("run:{leader_run_id}");
            if remaining.is_empty() {
                db.execute("DELETE FROM messages WHERE id=?1", [&message_id])
                    .map_err(|error| error.to_string())?;
            } else {
                db.execute(
                    "UPDATE messages SET content=?1 WHERE id=?2",
                    params![remaining, message_id],
                )
                .map_err(|error| error.to_string())?;
            }
        }
        return Ok(Vec::new());
    }
    let remaining = kept.join("\n\n").trim().to_string();
    db.execute(
        "UPDATE messages SET content=?1 WHERE id=?2",
        params![remaining, format!("run:{leader_run_id}")],
    )
    .map_err(|error| error.to_string())?;

    let base = chrono::DateTime::parse_from_rfc3339(now).ok();
    let mut created = Vec::new();
    for (index, (member_id, instruction)) in jobs.iter().enumerate() {
        // 派活卡片排在总管正文之后。
        let stamp = base
            .map(|t| (t + chrono::Duration::milliseconds(index as i64 + 1)).to_rfc3339())
            .unwrap_or_else(|| now.to_string());
        db.execute(
            "INSERT INTO messages
             (id, session_id, turn_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
             VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, 'agent', ?6, 'assignment', ?7)",
            params![
                uuid::Uuid::new_v4().to_string(),
                session_id,
                turn_id,
                instruction,
                leader_id,
                member_id,
                stamp
            ],
        )
        .map_err(|error| error.to_string())?;
        let runtime_id: String = db
            .query_row(
                "SELECT runtime_id FROM agents WHERE id = ?1",
                [member_id],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        let id = uuid::Uuid::new_v4().to_string();
        let prompt = if counterpart.as_ref() == Some(member_id) {
            tr!(
                "这是同一张卡片里的下一条消息。对方 @ 了你：\n\n{instruction}\n\n要对方继续，另起一段 @ 对方，把要做的事写在这一段里。不 @ 就不会再叫起对方。只在卡片里留一句、不叫对方，用 `multara session reply --comment --text \"…\"`。要给用户的话，调用 `multara session reply --outside --text \"...\"`。",
                instruction = instruction
            )
        } else {
            format!(
                "{}\n\n{}\n\n{}\n{instruction}",
                tr!("你在这张卡片里接手这件事。按下面的要求做，把结果写在回复正文里。不要再调用 session reply 把同一段结论发一遍。"),
                tr!("这张卡片是你和对方的一段对话。要对方继续，另起一段 @ 对方，把要做的事写在这一段里；不 @ 就不会叫起对方。只在卡片里留一句、不叫对方，用 `multara session reply --comment --text \"…\"`。正在查、正在跑命令、还在看，都不要发。"),
                tr!("对方的要求："),
            )
        };
        db.execute(
            "INSERT INTO agent_runs
             (id, session_id, turn_id, agent_id, runtime_id, parent_run_id, assignment, status, created_at, mode)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'queued', ?8, 'agent')",
            params![id, session_id, turn_id, member_id, runtime_id, leader_run_id, prompt, stamp],
        )
        .map_err(|error| error.to_string())?;
        created.push((id, member_id.clone()));
    }
    Ok(created)
}

fn fail_without_process(app: &AppHandle, run: &QueuedRun, error: &str) {
    finish(app, run, "failed", "", Some(error.to_string()));
}

fn emit(
    app: &AppHandle,
    run: &QueuedRun,
    status: &'static str,
    chunk: Option<String>,
    error: Option<String>,
    elapsed_ms: Option<u64>,
) {
    let mut outgoing = run_event(&run.id, &run.session_id, &run.agent_id, status);
    outgoing.chunk = chunk;
    outgoing.error = error;
    outgoing.elapsed_ms = elapsed_ms;
    let _ = app.emit("run-event", outgoing);
}

fn run_event(run_id: &str, session_id: &str, agent_id: &str, status: &'static str) -> RunEvent {
    RunEvent {
        run_id: run_id.to_string(),
        session_id: session_id.to_string(),
        agent_id: agent_id.to_string(),
        status,
        chunk: None,
        error: None,
        timeline_item: None,
        replaces_final_text: false,
        elapsed_ms: None,
        event_kind: None,
        message_id: None,
        file_path: None,
        snapshot_content: None,
        snapshot_absent: None,
        affected_file: None,
        workspace_id: None,
    }
}

fn user_message_id_for_run(app: &AppHandle, run_id: &str, turn_id: Option<&str>) -> Option<String> {
    let state = app.state::<AppState>();
    let db = state.lock_db().ok()?;
    if let Some(turn_id) = turn_id {
        if let Ok(message_id) = db.query_row(
            "SELECT user_message_id FROM agent_turns WHERE id=?1",
            [turn_id],
            |row| row.get(0),
        ) {
            return Some(message_id);
        }
    }
    db.query_row(
        "SELECT id FROM messages
         WHERE session_id=(SELECT session_id FROM agent_runs WHERE id=?1)
           AND role='user'
           AND created_at <= (SELECT created_at FROM agent_runs WHERE id=?1)
         ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [run_id],
        |row| row.get(0),
    )
    .ok()
}

fn maybe_capture_file_snapshot(
    app: &AppHandle,
    run_id: &str,
    session_id: &str,
    agent_id: &str,
    message_id: Option<&str>,
    event: &NormalizedEvent,
    tool_files: &mut HashMap<String, String>,
) {
    let Some(tool) = event.tool.as_deref() else {
        return;
    };
    // 完成事件到来时文件已经写完，这时记的基线和盘上内容一样，差异是空的。
    if event.status.as_deref().is_some_and(|status| {
        matches!(
            status.to_ascii_lowercase().as_str(),
            "completed" | "failed" | "error"
        )
    }) {
        return;
    }
    if !snapshot::is_file_mutation_tool(tool, event.input.as_ref()) {
        return;
    }
    let Some(raw_path) = snapshot::extract_file_path(event.input.as_ref()) else {
        return;
    };
    if let Some(call_id) = event.call_id.as_deref() {
        tool_files.insert(call_id.to_string(), raw_path.clone());
    }
    let Some(message_id) = message_id else {
        return;
    };
    let captured = (|| {
        let state = app.state::<AppState>();
        // 读文件、sha256、zstd 都在全局 DB 锁外做，改大文件时不卡住其它写库操作。
        let (workspace, rel) = {
            let db = state.lock_db()?;
            let workspaces = session::session_workspaces(&db, session_id)?;
            let (workspace, rel) = snapshot::resolve_workspace_file(&workspaces, &raw_path)
                .ok_or_else(|| "没有可快照的工作区".to_string())?;
            if let Some(call_id) = event.call_id.as_deref() {
                tool_files.insert(call_id.to_string(), rel.clone());
            }
            let rel = snapshot::snapshot_rel_path(&rel)?;
            if rel.is_empty()
                || crate::snapshot_db::snapshot_exists(&db, message_id, &workspace.id, &rel)?
            {
                return Ok(None);
            }
            (workspace.clone(), rel)
        };
        let Some(prepared) = snapshot::prepare_snapshot(&workspace, &rel)? else {
            return Ok(None);
        };
        let db = state.lock_db()?;
        snapshot::save_prepared_snapshot(&db, message_id, session_id, &workspace.id, prepared)
    })();
    if let Ok(Some(snap)) = captured {
        let mut outgoing = run_event(run_id, session_id, agent_id, "running");
        outgoing.event_kind = Some("file_snapshot");
        outgoing.message_id = Some(message_id.to_string());
        outgoing.file_path = Some(snap.file_path);
        outgoing.snapshot_content = Some(snap.content);
        outgoing.snapshot_absent = Some(snap.absent);
        outgoing.workspace_id = Some(snap.workspace_id);
        let _ = app.emit("run-event", outgoing);
    }
}

fn emit_deleted_snapshots(app: &AppHandle, run: &QueuedRun) {
    let Some(message_id) = run.user_message_id.as_deref() else {
        return;
    };
    // 一次拿锁查出 (workspace_id, file_path, work_path)，不要在循环里逐行抢全局数据库锁。
    let rows = {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        let mut statement = match db.prepare(
            "SELECT s.workspace_id, s.file_path, COALESCE(w.work_path, '')
             FROM turn_file_snapshots s
             LEFT JOIN workspaces w ON w.id = s.workspace_id
             WHERE s.message_id=?1 AND s.file_path != ''",
        ) {
            Ok(statement) => statement,
            Err(_) => return,
        };
        statement
            .query_map([message_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .ok()
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>().ok())
            .unwrap_or_default()
    };
    for (workspace_id, file_path, work_path) in rows {
        if work_path.is_empty() {
            continue;
        }
        if std::path::Path::new(&work_path).join(&file_path).exists() {
            continue;
        }
        let mut outgoing = run_event(&run.id, &run.session_id, &run.agent_id, "running");
        outgoing.event_kind = Some("file_deleted");
        outgoing.message_id = Some(message_id.to_string());
        outgoing.file_path = Some(file_path);
        outgoing.workspace_id = Some(workspace_id);
        let _ = app.emit("run-event", outgoing);
    }
}

fn current_status(app: &AppHandle, run_id: &str) -> Option<String> {
    let state = app.state::<AppState>();
    let db = state.lock_db().ok()?;
    db.query_row(
        "SELECT status FROM agent_runs WHERE id = ?1",
        [run_id],
        |row| row.get(0),
    )
    .ok()
}

fn workspace_context(
    app: &AppHandle,
    session_id: &str,
) -> Result<(String, (String, Vec<String>, bool)), String> {
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    let project_ids = session::linked_project_ids(&db, session_id)?;
    if project_ids.is_empty() {
        drop(db);
        let cwd = scratch_workdir(app, session_id)?;
        let mut note = tr!(
            "这次运行没有关联项目。文件都写在这个工作目录里，不要修改目录以外的路径：\n{cwd}",
            cwd = cwd
        );
        note.push_str("\n\n");
        note.push_str(&protected_folder_note());
        return Ok((cwd.clone(), (note, vec![cwd], false)));
    }
    let workspaces = session::session_workspaces(&db, session_id)?;
    let mut paths = workspaces
        .iter()
        .map(|workspace| workspace.work_path.clone())
        .collect::<Vec<_>>();
    let cwd = paths
        .first()
        .cloned()
        .ok_or_else(|| tr!("没有可执行任务的项目目录，请先为需求添加 Git 项目或文件夹"))?;
    let mut described = Vec::new();
    for workspace in &workspaces {
        let project_name: String = db
            .query_row(
                "SELECT name FROM projects WHERE id=?1",
                [&workspace.project_id],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| workspace.project_id.clone());
        let branch = workspace.branch.clone().unwrap_or_default();
        described.push(tr!(
            "项目 {project}（{project_id}）\n工作区 {name}（{workspace_id}）分支 {branch}\n{path}",
            project = project_name,
            project_id = workspace.project_id,
            name = workspace.name,
            workspace_id = workspace.id,
            branch = if branch.is_empty() {
                "-".to_string()
            } else {
                branch
            },
            path = workspace.work_path
        ));
    }
    let mut text = tr!(
        "只能修改以下需求工作区目录。用户拖入或点名的工作区外文件可以阅读，不要修改那些路径：\n{paths}",
        paths = described.join("\n\n")
    );
    if let Some(note) = merge_conflict_note(&db, session_id, &project_ids) {
        text.push_str("\n\n");
        text.push_str(&note.0);
        for path in note.1 {
            if !paths.iter().any(|item| item == &path) {
                paths.push(path);
            }
        }
    }
    text.push_str("\n\n");
    text.push_str(&protected_folder_note());
    Ok((cwd, (text, paths, true)))
}

fn protected_folder_note() -> String {
    tr!(
        "不要主动列出或进入桌面、下载、照片图库，或其他 App 的数据目录。只有用户给出了那里的具体路径时才去读。"
    )
}

fn merge_conflict_note(
    db: &rusqlite::Connection,
    session_id: &str,
    project_ids: &[String],
) -> Option<(String, Vec<String>)> {
    let mut statement = db
        .prepare(
            "SELECT m.session_id, m.source_label, m.target_branch, m.target_remote, w.work_path, COALESCE(m.conflicts, '[]')
             FROM merge_sessions m
             JOIN workspaces w ON w.id = m.workspace_id
             WHERE m.status='resolving' AND (m.session_id=?1 OR m.project_id=?2)",
        )
        .ok()?;
    let mut rows = Vec::new();
    for project_id in project_ids {
        let found = statement
            .query_map(rusqlite::params![session_id, project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })
            .ok()?
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        rows.extend(found);
    }
    if project_ids.is_empty() {
        let found = statement
            .query_map(rusqlite::params![session_id, ""], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })
            .ok()?
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        rows.extend(found);
    }
    rows.sort_by(|left, right| left.4.cmp(&right.4));
    rows.dedup_by(|left, right| left.4 == right.4);
    if rows.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    let mut paths = Vec::new();
    for (owner, source, branch, remote, path, conflicts) in &rows {
        let target = match remote.as_deref().filter(|item| !item.is_empty()) {
            Some(remote) => format!("{remote}/{branch}"),
            None => branch.clone(),
        };
        let files: Vec<String> = serde_json::from_str(conflicts).unwrap_or_default();
        let files = if files.is_empty() {
            String::new()
        } else {
            format!(
                "\n冲突文件：\n{}",
                files
                    .iter()
                    .map(|file| format!("- {file}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };
        if owner == session_id && rows.len() == 1 {
            lines.push(tr!(
                "当前工作区 `{path}` 是「合并到其他分支」的临时目录，只用来解决冲突。方向是把 `{source}` 合并进 `{target}`：目录已经检出在目标分支上，merge 已经开始。不要把目标分支拉到原来的开发目录，也不要在这里再执行 git merge、pull、checkout、switch。冲突改完后先提交并推送，再执行 `multara workspace merge-leave`。仓库没有远程时，提交干净即可。{files}",
                path = path,
                source = source,
                target = target,
                files = files
            ));
        } else {
            lines.push(tr!(
                "临时工作区 `{path}` 正在把 `{source}` 合并到 `{target}`。它只用来解决冲突，源码管理会把它和来源仓库并列显示。只在这个目录里改冲突，不要把目标分支拉到原来的开发目录，也不要再执行 git merge、pull、checkout、switch。冲突改完后先提交并推送，再执行 `multara workspace merge-leave` 回到原来的工作区。仓库没有远程时，提交干净即可。{files}",
                path = path,
                source = source,
                target = target,
                files = files
            ));
        }
        paths.push(path.clone());
    }
    if rows.len() > 1 {
        lines.push(tr!(
            "同一个项目合到多个分支时，上面每个冲突都是一个临时工作区，源码管理会同时列出。全部提交并推送后再执行 `multara workspace merge-leave`。仓库没有远程时，提交干净即可。"
        ));
    }
    Some((lines.join("\n\n"), paths))
}

/// 没关联项目时，这次会话的工作目录：`{app_data}/task-workspaces/{session_id}`。
pub fn session_scratch_dir(
    app: &AppHandle,
    session_id: &str,
) -> Result<std::path::PathBuf, String> {
    let session_id = session_id.trim();
    if session_id.is_empty() || session_id.contains(['/', '\\', '.']) || session_id.contains('\0') {
        return Err(tr!("会话标识无效，无法准备工作目录"));
    }
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("task-workspaces")
        .join(session_id))
}

/// 没关联项目时，给这次会话一块应用数据目录里的工作目录。同一会话重复运行沿用同一目录。
fn scratch_workdir(app: &AppHandle, session_id: &str) -> Result<String, String> {
    let dir = session_scratch_dir(app, session_id)?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| tr!("无法准备工作目录：{error}", error = error))?;
    Ok(dir.to_string_lossy().to_string())
}

fn apply_options(
    mut args: Vec<String>,
    runtime_id: &str,
    model: &str,
    workspace_paths: &[String],
    mcp_config_path: Option<&str>,
) -> Vec<String> {
    if runtime_id == "cursor" {
        if let Some(path) = workspace_paths.first() {
            args.push("--workspace".into());
            args.push(path.clone());
        }
    }
    if crate::runtime_models::supports_model(runtime_id) {
        if let Some(model) = runtime::explicit_cli_model(model) {
            args.push("--model".into());
            args.push(model.into());
        }
    }
    if matches!(runtime_id, "cursor" | "claude" | "codex") {
        for path in workspace_paths.iter().skip(1) {
            args.push("--add-dir".into());
            args.push(path.clone());
        }
    }
    if runtime_id == "claude" {
        if let Some(path) = mcp_config_path {
            args.push("--strict-mcp-config".into());
            args.push("--mcp-config".into());
            args.push(path.into());
        }
    }
    args
}

/// 消息里 `@` 选中的资源（`[实体引用] mcp <id> …`），id 已做百分号编码。
fn referenced_resource_ids(message: &str, kind: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    message
        .lines()
        .filter_map(|line| {
            let mut fields = line.trim().strip_prefix("[实体引用] ")?.split_whitespace();
            if fields.next()? != kind {
                return None;
            }
            let id = resources::percent_decode(fields.next()?);
            (!id.is_empty() && seen.insert(id.clone())).then_some(id)
        })
        .collect()
}

/// 把提示词里的 `[实体引用] <kind> <id> <label>` 改写成智能体能直接照做的一行。
/// 每轮都要做：`--resume` 续接时不发 brief，@ 的 Skill 只能靠这里告诉它文件在哪。
fn describe_references(prompt: &str, scanned: &[crate::models::GlobalResource]) -> String {
    let lines: Vec<String> = prompt
        .lines()
        .map(|line| {
            let Some(rest) = line.trim().strip_prefix("[实体引用] ") else {
                return line.to_string();
            };
            let mut fields = rest.splitn(3, char::is_whitespace);
            let (Some(kind), Some(id)) = (fields.next(), fields.next()) else {
                return line.to_string();
            };
            let id = resources::percent_decode(id);
            let label = resources::percent_decode(fields.next().unwrap_or("").trim());
            let name = if label.is_empty() { id.clone() } else { label };
            match kind {
                "skill" => match scanned
                    .iter()
                    .find(|resource| resource.kind == "skill" && resource.id == id)
                {
                    Some(resource) => tr!(
                        "[引用 Skill] {name}：{path}（本轮已授权。按它执行前先读这个文件；用户要修改这个 Skill 时直接改这个文件）",
                        name = resource.name,
                        path = std::path::Path::new(&resource.source_path)
                            .join("SKILL.md")
                            .display()
                    ),
                    None => tr!(
                        "[引用 Skill] {name}：本机没有找到这个 Skill，用 `multara skill list` 查看",
                        name = name
                    ),
                },
                "mcp" if scanned.iter().any(|resource| {
                    resource.kind == "mcp" && resource.id == id && resource.enabled
                }) => tr!("[引用 MCP] {name}（本轮已授权）", name = name),
                "mcp" => tr!(
                    "[引用 MCP] {name}：这个 MCP 未启用，本轮不可用",
                    name = name
                ),
                "task" => tr!(
                    "[引用任务] {name}（id `{id}`）：用 `multara task get {id}` 查看",
                    name = name,
                    id = id
                ),
                "requirement" => tr!(
                    "[引用需求] {name}（id `{id}`）：已关联到本会话；用 `multara project get {id}` 查看",
                    name = name,
                    id = id
                ),
                "session" => tr!(
                    "[引用会话] {name}（id `{id}`）：用 `multara session history {id}` 查看对话内容",
                    name = name,
                    id = id
                ),
                "workflow" => tr!(
                    "[引用工作流] {name}（id `{id}`）：用 `multara workflow draft {id}` 查看草稿。修改草稿用 `multara workflow node add|set|remove`、`multara workflow edge add|remove`、`multara workflow input add|set|remove`（节点类型只有 agent 和 output）。改的是草稿，打开着的编辑器会跟上。只有用户明确要求发布时才 `multara workflow publish {id}`",
                    name = name,
                    id = id
                ),
                "automation" => tr!(
                    "[引用自动化] {name}（id `{id}`）：用 `multara automation get {id}` 查看。创建用 `multara automation create --name <名称> --agent-id <智能体id> --prompt <内容> --project-id <需求id> [--schedule <5字段Cron>] [--timezone <IANA>] [--enabled true|false]`。修改用 `multara automation update {id}`，可改 --name --prompt --agent-id --project-id --enabled --schedule --timezone；改成仅手动加 `--manual`",
                    name = name,
                    id = id
                ),
                "agent" => tr!("[点名智能体] {name}（id `{id}`）", name = name, id = id),
                "squad" => tr!("[点名小队] {name}（id `{id}`）", name = name, id = id),
                _ => line.to_string(),
            }
        })
        .collect();
    lines.join("\n")
}

/// 消息里以 `/name` 开头（或单独成词）点名的 Skill 名称。
/// 输入框里的标签两边带 U+2060（界面用来识别标签），解析前去掉。
fn invoked_skill_names(message: &str) -> Vec<String> {
    message
        .split_whitespace()
        .filter_map(|word| word.trim_matches('\u{2060}').strip_prefix('/'))
        .map(|name| {
            name.trim_end_matches([',', '，', '。', '.', ':', '：'])
                .to_string()
        })
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .collect()
}

/// 单份 SKILL.md，以及本次已经内联的正文合计。等于上限时仍内联。
const MAX_INLINE_SKILL_BYTES: u64 = 128 * 1024;
const MAX_INLINE_SKILL_TOTAL_BYTES: u64 = 256 * 1024;

fn skill_fits_inline(size: u64, used_bytes: u64) -> bool {
    size <= MAX_INLINE_SKILL_BYTES
        && used_bytes.saturating_add(size) <= MAX_INLINE_SKILL_TOTAL_BYTES
}

/// `inline_body` 为 None 时只给路径，不把正文写进提示词。
fn skill_prompt_section(name: &str, path_display: &str, inline_body: Option<&str>) -> String {
    let body = match inline_body {
        Some(content) => content.to_string(),
        None => tr!(
            "文件过大，正文没有贴进本次提示词。按它执行前先读这个文件；用户要修改这个 Skill 时直接改这个文件。"
        ),
    };
    format!("### {name} (`{path_display}`)\n{body}")
}

fn resource_context(
    app: &AppHandle,
    agent_id: &str,
    runtime_id: &str,
    message: &str,
) -> Result<(String, Option<tempfile::NamedTempFile>), String> {
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    let mut statement = db
        .prepare(
            "SELECT resource_id, kind FROM agent_resources WHERE agent_id = ?1 ORDER BY resource_id",
        )
        .map_err(|error| error.to_string())?;
    let assigned = statement
        .query_map([agent_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    drop(statement);
    drop(db);

    let scanned = resources::scan();
    let mut skill_sections = Vec::new();
    let mut skill_bytes = 0_u64;
    let mut mcp_ids = Vec::new();
    let mut skill_ids = Vec::new();
    for (resource_id, kind) in assigned {
        if kind == "mcp" {
            mcp_ids.push(resource_id);
        } else {
            skill_ids.push(resource_id);
        }
    }
    // 用户在消息里用 /name 点名的已启用 Skill 也一起注入（同名时优先 Multara 自己的）。
    for id in referenced_resource_ids(message, "mcp") {
        if mcp_ids.contains(&id) {
            continue;
        }
        let enabled = scanned
            .iter()
            .any(|resource| resource.id == id && resource.kind == "mcp" && resource.enabled);
        if enabled {
            mcp_ids.push(id);
        }
    }
    for id in referenced_resource_ids(message, "skill") {
        let exists = scanned
            .iter()
            .any(|resource| resource.id == id && resource.kind == "skill");
        if exists && !skill_ids.contains(&id) {
            skill_ids.push(id);
        }
    }
    for name in invoked_skill_names(message) {
        let mut matches: Vec<_> = scanned
            .iter()
            .filter(|resource| resource.kind == "skill" && resource.name == name)
            .collect();
        matches.sort_by_key(|resource| resource.owner != "multara");
        if let Some(resource) = matches.first() {
            if !skill_ids.contains(&resource.id) {
                skill_ids.push(resource.id.clone());
            }
        }
    }
    for resource_id in skill_ids {
        let Some(resource) = scanned.iter().find(|resource| resource.id == resource_id) else {
            continue;
        };
        let skill_path = std::path::Path::new(&resource.source_path).join("SKILL.md");
        let size = std::fs::metadata(&skill_path)
            .map_err(|error| error.to_string())?
            .len();
        let displayed = skill_path.display().to_string();
        // 正文会拼进提示词。单条命令行参数在 Linux 上不能超过 128 KiB，整段再大还会撑破进程启动上限。
        // 放不下的 Skill 只留路径，运行时自己读文件。
        if skill_fits_inline(size, skill_bytes) {
            let content =
                std::fs::read_to_string(&skill_path).map_err(|error| error.to_string())?;
            skill_bytes += size;
            skill_sections.push(skill_prompt_section(
                &resource.name,
                &displayed,
                Some(&content),
            ));
        } else {
            skill_sections.push(skill_prompt_section(&resource.name, &displayed, None));
        }
    }
    let mut context = if skill_sections.is_empty() {
        tr!("本次未授权任何 Multara Skill。")
    } else {
        tr!(
            "本次只授权以下 Skills；不要调用其他 Skill：\n{skills}",
            skills = skill_sections.join("\n\n")
        )
    };
    let mcp_file = if mcp_ids.is_empty() && runtime_id != "claude" {
        context.push('\n');
        context.push_str(&tr!("本次未由 Multara 注入任何 MCP。"));
        None
    } else {
        let config = resources::selected_mcp_config(&mcp_ids)?;
        let names = config
            .get("mcpServers")
            .and_then(Value::as_object)
            .map(|servers| servers.keys().map(String::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if names.is_empty() {
            context.push('\n');
            context.push_str(&tr!("本次未授权任何 MCP。"));
        } else {
            context.push('\n');
            context.push_str(&tr!(
                "本次只授权以下 MCP：{names}。",
                names = names.join(&tr!("、"))
            ));
        }
        let mut file = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
        file.write_all(
            serde_json::to_string_pretty(&config)
                .map_err(|error| error.to_string())?
                .as_bytes(),
        )
        .map_err(|error| error.to_string())?;
        Some(file)
    };
    Ok((context, mcp_file))
}

fn replace_assignment(mut args: Vec<String>, assignment: &str, prompt: &str) -> Vec<String> {
    if let Some(arg) = args.iter_mut().find(|arg| *arg == assignment) {
        *arg = prompt.to_string();
    }
    args
}

fn execution_for(
    app: &AppHandle,
    run: &QueuedRun,
    assignment: &str,
) -> Result<(std::path::PathBuf, Vec<String>, u8), String> {
    if !run.runtime_id.starts_with("custom:") {
        return runtime::execution(&run.runtime_id, assignment, run.mode);
    }
    let launch = custom_runtime_launch(app, &run.runtime_id)?;
    let detected = runtime::detect_custom(
        run.runtime_id.clone(),
        launch.name.clone(),
        launch.command.clone(),
        launch.args.clone(),
        launch.limit,
        launch.provider.clone(),
        launch.protocol.clone(),
        launch.api_url.clone(),
        launch.models.clone(),
        launch.kind.clone(),
        String::new(),
    );
    let path = detected.path.map(std::path::PathBuf::from).ok_or_else(|| {
        tr!(
            "未找到自定义运行时命令：{command}",
            command = detected.command
        )
    })?;
    let args = runtime::compose_args(
        &launch.provider,
        &launch.args,
        assignment,
        false,
        "",
        "",
        &launch.wire_api,
        run.mode,
    );
    Ok((path, args, launch.limit.clamp(1, 6)))
}

fn provider_for(app: &AppHandle, runtime_id: &str) -> String {
    if !runtime_id.starts_with("custom:") {
        return runtime_id.to_string();
    }
    custom_runtime_launch(app, runtime_id)
        .map(|launch| launch.provider)
        .unwrap_or_else(|_| runtime_id.to_string())
}

struct PreparedGateway {
    _proxy: crate::gateway_proxy::GatewayProxy,
    args: Vec<String>,
    env: std::collections::HashMap<String, String>,
    cli_model: String,
}

fn prepare_gateway(launch: &CustomLaunch, selected_model: &str) -> Result<PreparedGateway, String> {
    use crate::gateway_proxy::{ApiFormat, GatewayProxy, GatewayProxyConfig};

    let model = runtime::explicit_cli_model(selected_model)
        .unwrap_or_else(|| launch.models.first().map(String::as_str).unwrap_or(""));
    if model.is_empty() {
        return Err(tr!("自定义 API 中转站需要配置默认模型"));
    }
    let client_format = ApiFormat::parse(
        runtime::native_api_format(&launch.provider),
        ApiFormat::Chat,
    );
    let upstream_format = ApiFormat::parse(&launch.api_format, client_format);
    let client_model = runtime::gateway_client_model(&launch.provider);
    let proxy = GatewayProxy::start(GatewayProxyConfig {
        client_format,
        upstream_format,
        api_url: launch.api_url.clone(),
        api_key: launch.api_key.clone(),
        key_style: launch.key_style.clone(),
        model: model.to_string(),
        client_model: client_model.to_string(),
        client_provider: launch.provider.clone(),
        options: launch.gateway_options.clone(),
    })?;
    let base_url = runtime::gateway_local_base_url(&launch.provider, proxy.origin());
    let env_model = if launch.provider == "opencode" {
        "default"
    } else {
        client_model
    };
    let env = runtime::gateway_env(
        &launch.provider,
        &base_url,
        proxy.token(),
        env_model,
        "bearer",
    );
    let mut args = runtime::gateway_args(
        &launch.provider,
        &base_url,
        "",
        runtime::native_api_format(&launch.provider),
    );
    args.extend(runtime::gateway_settings_args(
        &launch.provider,
        &base_url,
        proxy.token(),
    ));
    let cli_model = if launch.provider == "opencode" {
        format!("multara/{env_model}")
    } else {
        client_model.to_string()
    };
    Ok(PreparedGateway {
        _proxy: proxy,
        args,
        env,
        cli_model,
    })
}

struct CustomLaunch {
    name: String,
    command: String,
    args: Vec<String>,
    limit: u8,
    provider: String,
    protocol: String,
    api_url: String,
    api_key: String,
    models: Vec<String>,
    env: std::collections::HashMap<String, String>,
    kind: String,
    wire_api: String,
    api_format: String,
    key_style: String,
    gateway_options: crate::models::GatewayOptions,
}

fn custom_runtime_launch(app: &AppHandle, runtime_id: &str) -> Result<CustomLaunch, String> {
    if !runtime_id.starts_with("custom:") {
        return Err(tr!("不是自定义运行时"));
    }
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    db.query_row(
        "SELECT c.name, c.command, c.args_json, COALESCE(s.max_concurrent, 6),
                c.provider, c.protocol, c.api_url, c.api_key, c.models_json, c.env_json,
                COALESCE(c.kind, 'profile'), COALESCE(c.wire_api, 'responses'),
                COALESCE(c.api_format, ''), COALESCE(c.key_style, 'bearer'),
                COALESCE(c.gateway_options_json, '{}')
         FROM custom_runtimes c
         LEFT JOIN runtime_settings s ON s.runtime_id = c.id
         WHERE c.id = ?1",
        [runtime_id],
        |row| {
            let args: Vec<String> =
                serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default();
            let models: Vec<String> =
                serde_json::from_str(&row.get::<_, String>(8)?).unwrap_or_default();
            let mut env: std::collections::HashMap<String, String> =
                serde_json::from_str(&row.get::<_, String>(9)?).unwrap_or_default();
            let protocol: String = row.get(5)?;
            let api_url: String = row.get(6)?;
            let api_key: String = row.get(7)?;
            let provider: String = row.get(4)?;
            let kind: String = row.get(10)?;
            let wire_api: String = row.get(11)?;
            let api_format: String = row.get(12)?;
            let key_style: String = row.get(13)?;
            let gateway_options =
                serde_json::from_str(&row.get::<_, String>(14)?).unwrap_or_default();
            for key in runtime::managed_env_keys() {
                env.remove(*key);
            }
            Ok(CustomLaunch {
                name: row.get(0)?,
                command: row.get(1)?,
                args,
                limit: row.get(3)?,
                provider,
                protocol,
                api_url,
                api_key,
                models,
                env,
                kind,
                wire_api,
                api_format,
                key_style,
                gateway_options,
            })
        },
    )
    .map_err(|_| tr!("自定义运行时不存在"))
}

fn normalize_runtime_line(runtime_id: &str, line: &str, is_error: bool) -> Vec<NormalizedEvent> {
    if is_error {
        return (!line.trim().is_empty())
            .then(|| normalized("error", Some(truncate_and_redact(line, 32_000))))
            .into_iter()
            .collect();
    }
    normalize_runtime_value(runtime_id, line, serde_json::from_str(line).ok())
}

/// `parsed` 是调用方已经解析好的 `line`，避免同一行重复 `from_str`。
fn normalize_runtime_value(
    runtime_id: &str,
    line: &str,
    parsed: Option<Value>,
) -> Vec<NormalizedEvent> {
    // Codex 在非 TTY 下（Multara 把 stdin 接到 /dev/null）会往 stdout 打这行进度，
    // 不是模型回复；当成 text 会冒充成「报错后再出一堆身份说明」。
    if runtime_id == "codex" && is_codex_cli_noise(line) {
        return Vec::new();
    }
    let Some(mut value) = parsed else {
        return (!line.trim().is_empty())
            .then(|| normalized("text", Some(truncate_and_redact(line, 64_000))))
            .into_iter()
            .collect();
    };
    sanitize_value(&mut value);
    match runtime_id {
        "claude" | "codebuddy" => normalize_claude(&value),
        "cursor" => normalize_cursor(&value),
        "codex" => normalize_codex(&value),
        "qwen" | "gemini" => normalize_qwen_gemini(&value),
        "copilot" => normalize_copilot(&value),
        "opencode" | "codearts" | "deveco" => normalize_opencode(&value),
        "pi" | "omp" => normalize_pi(&value),
        "wire" => normalize_wire(&value),
        _ => normalize_generic(&value),
    }
}

fn remember_claude_block(
    value: &Value,
    events: &[NormalizedEvent],
    blocks: &mut HashMap<u64, (String, String)>,
) {
    if value.get("type").and_then(Value::as_str) != Some("content_block_start") {
        return;
    }
    let Some(index) = value.get("index").and_then(Value::as_u64) else {
        return;
    };
    let Some(event) = events.iter().find(|event| event.event_type == "tool_use") else {
        return;
    };
    let (Some(call_id), Some(tool)) = (event.call_id.clone(), event.tool.clone()) else {
        return;
    };
    blocks.insert(index, (call_id, tool));
}

fn stamp_claude_tool_delta(
    value: &Value,
    events: &mut [NormalizedEvent],
    blocks: &HashMap<u64, (String, String)>,
) {
    if value.get("type").and_then(Value::as_str) != Some("content_block_delta") {
        return;
    }
    if value.pointer("/delta/type").and_then(Value::as_str) != Some("input_json_delta") {
        return;
    }
    let Some(index) = value.get("index").and_then(Value::as_u64) else {
        return;
    };
    let Some((call_id, tool)) = blocks.get(&index) else {
        return;
    };
    for event in events
        .iter_mut()
        .filter(|event| event.event_type == "tool_use" && event.call_id.is_none())
    {
        event.call_id = Some(call_id.clone());
        if event.tool.is_none() {
            event.tool = Some(tool.clone());
        }
    }
}

fn normalize_claude(value: &Value) -> Vec<NormalizedEvent> {
    let parent = value
        .get("parent_tool_use_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let mut events = normalize_claude_events(value);
    if parent.is_some() {
        for event in &mut events {
            event.parent_call_id = parent.clone();
            // 子代理的文字是它给父代理的中间产物，不能覆盖最终回复。
            if event.event_type == "text" {
                event.replaces_final_text = false;
                event.event_type = "thinking";
            }
        }
    }
    events
}

fn normalize_claude_events(value: &Value) -> Vec<NormalizedEvent> {
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if event_type == "assistant" {
        return value
            .pointer("/message/content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|block| match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    vec![normalized("text", text_at(block, &["/text"])).with_final_replacement()]
                }
                Some("thinking") => vec![normalized(
                    "thinking",
                    text_at(block, &["/thinking", "/text"]),
                )],
                Some("tool_use") => normalize_claude_tool_use(block),
                _ => Vec::new(),
            })
            .collect();
    }
    if event_type == "content_block_start" {
        let block = value.get("content_block").unwrap_or(value);
        return match block.get("type").and_then(Value::as_str) {
            Some("text") => text_at(block, &["/text"])
                .map(|text| normalized("text", Some(text)))
                .into_iter()
                .collect(),
            Some("thinking") => vec![normalized(
                "thinking",
                text_at(block, &["/thinking", "/text"]),
            )],
            Some("tool_use") => normalize_claude_tool_use(block),
            _ => Vec::new(),
        };
    }
    if event_type == "content_block_delta" {
        return match value.pointer("/delta/type").and_then(Value::as_str) {
            Some("text_delta") => vec![normalized("text", text_at(value, &["/delta/text"]))],
            Some("thinking_delta") => {
                vec![normalized("thinking", text_at(value, &["/delta/thinking"]))]
            }
            Some("input_json_delta") => vec![NormalizedEvent {
                event_type: "tool_use",
                call_id: value
                    .pointer("/content_block/id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                tool: value
                    .pointer("/content_block/name")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                content: text_at(value, &["/delta/partial_json"]),
                input: None,
                output: None,
                replaces_final_text: false,
                parent_call_id: None,
                status: None,
                output_json: None,
            }],
            _ => Vec::new(),
        };
    }
    if event_type == "user" {
        return value
            .pointer("/message/content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
            .flat_map(|block| {
                let result = tool_result_event(block);
                let mut events = vec![result.clone()];
                if value.get("tool_use_result").is_some_and(|result| {
                    result.get("agentId").is_some() || result.get("agentType").is_some()
                }) {
                    events.push(NormalizedEvent {
                        event_type: "agent_end",
                        call_id: result.call_id,
                        tool: Some("Agent".into()),
                        content: None,
                        input: Some(json!({
                            "callId": block.get("tool_use_id").cloned().unwrap_or(Value::Null),
                            "status": value.pointer("/tool_use_result/status").cloned().unwrap_or(json!("completed")),
                            "summary": value.pointer("/tool_use_result/content/1/text").cloned().unwrap_or(Value::Null)
                        })),
                        output: None,
                        replaces_final_text: false,
                        parent_call_id: None,
                        status: None,
                        output_json: None,
                    });
                }
                events
            })
            .collect();
    }
    if event_type == "system" {
        return normalize_claude_system_event(value);
    }
    if event_type == "control_request"
        && value.pointer("/request/subtype").and_then(Value::as_str) == Some("can_use_tool")
        && value.pointer("/request/tool_name").and_then(Value::as_str) == Some("ExitPlanMode")
    {
        return vec![NormalizedEvent {
            event_type: "tool_use",
            call_id: value
                .pointer("/request/tool_use_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            tool: Some("ExitPlanMode".into()),
            content: None,
            input: value.pointer("/request/input").cloned(),
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        }];
    }
    Vec::new()
}

fn normalize_claude_tool_use(block: &Value) -> Vec<NormalizedEvent> {
    let tool = block
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let call_id = block.get("id").and_then(Value::as_str).map(str::to_string);
    match tool {
        "EnterPlanMode" | "ExitPlanMode" => {
            let mode_change = NormalizedEvent {
                event_type: "mode_change",
                call_id,
                tool: Some(tool.to_string()),
                content: None,
                input: Some(json!({
                    "from": if tool == "EnterPlanMode" { "agent" } else { "plan" },
                    "to": if tool == "EnterPlanMode" { "plan" } else { "agent" },
                    "source": "model"
                })),
                output: None,
                replaces_final_text: false,
                parent_call_id: None,
                status: None,
                output_json: None,
            };
            if tool == "ExitPlanMode" {
                vec![tool_use_event(block), mode_change]
            } else {
                vec![mode_change]
            }
        }
        "Agent" | "Task" => {
            let tool_event = tool_use_event(block);
            vec![
                tool_event.clone(),
                NormalizedEvent {
                    event_type: "agent_start",
                    call_id: tool_event.call_id.clone(),
                    tool: Some(tool.to_string()),
                    content: None,
                    input: Some(json!({
                        "callId": tool_event.call_id,
                        "name": block.pointer("/input/description"),
                        "description": block.pointer("/input/description"),
                        "subagentType": block.pointer("/input/subagent_type"),
                        "status": "running"
                    })),
                    output: None,
                    replaces_final_text: false,
                    parent_call_id: None,
                    status: None,
                    output_json: None,
                },
            ]
        }
        _ => vec![tool_use_event(block)],
    }
}

fn normalize_claude_system_event(value: &Value) -> Vec<NormalizedEvent> {
    let subtype = value
        .get("subtype")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if subtype == "api_retry" {
        return vec![claude_retry_event(value)];
    }
    if !matches!(
        subtype,
        "task_started" | "task_progress" | "task_updated" | "task_notification"
    ) {
        return Vec::new();
    }
    let ended = subtype == "task_notification"
        || value.pointer("/patch/status").and_then(Value::as_str) == Some("completed");
    let call_id = text_at(value, &["/tool_use_id"]);
    vec![NormalizedEvent {
        event_type: if ended { "agent_end" } else { "agent_start" },
        call_id: call_id.clone(),
        tool: Some("Agent".into()),
        content: None,
        input: Some(json!({
            "callId": call_id,
            "name": value.get("description"),
            "description": value.get("description"),
            "subagentType": value.get("subagent_type"),
            "status": value.get("status").or_else(|| value.pointer("/patch/status")).cloned().unwrap_or(json!(if ended { "completed" } else { "running" })),
            "usage": {
                "totalTokens": value.pointer("/usage/total_tokens"),
                "toolUses": value.pointer("/usage/tool_uses"),
                "durationMs": value.pointer("/usage/duration_ms")
            },
            "summary": value.get("summary")
        })),
        output: None,
        replaces_final_text: false,
        parent_call_id: None,
        status: None,
        output_json: None,
    }]
}

/// CLI 在 API 请求失败后的重试通知。保留为 `error` 事件落库并广播，前端据此显示「正在重试」，
/// 但 `input.kind = "retry"` 让时间线把它当成状态而不是红色错误块。
fn claude_retry_event(value: &Value) -> NormalizedEvent {
    let attempt = value.get("attempt").and_then(Value::as_u64);
    let max_retries = value
        .get("max_retries")
        .or_else(|| value.get("maxRetries"))
        .and_then(Value::as_u64);
    let retry_delay_ms = value
        .get("retry_delay_ms")
        .or_else(|| value.get("retryDelayMs"))
        .and_then(Value::as_u64);
    let error = value
        .get("error")
        .map(|error| match error {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .map(|text| truncate_and_redact(&text, 500))
        .filter(|text| !text.is_empty());
    let content = match (attempt, max_retries) {
        (Some(attempt), Some(max)) => format!("Request timed out, retrying ({attempt}/{max})"),
        _ => "Request timed out, retrying".to_string(),
    };
    NormalizedEvent {
        event_type: "error",
        call_id: None,
        tool: None,
        content: Some(content),
        input: Some(json!({
            "kind": "retry",
            "attempt": attempt,
            "maxRetries": max_retries,
            "retryDelayMs": retry_delay_ms,
            "error": error,
        })),
        output: None,
        replaces_final_text: false,
        parent_call_id: None,
        status: None,
        output_json: None,
    }
}

fn normalize_cursor(value: &Value) -> Vec<NormalizedEvent> {
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match event_type {
        "assistant" | "assistant_message" | "message" => text_at(
            value,
            &[
                "/message/content/0/text",
                "/message/content",
                "/content",
                "/text",
            ],
        )
        .map(|text| normalized("text", Some(text)).with_final_replacement())
        .into_iter()
        .collect(),
        "text" | "text_delta" => text_at(value, &["/text", "/delta/text", "/content"])
            .map(|text| normalized("text", Some(text)))
            .into_iter()
            .collect(),
        "thinking" | "reasoning" => {
            vec![normalized(
                "thinking",
                text_at(value, &["/text", "/content", "/delta/text"]),
            )]
        }
        "tool" | "tool_call" | "tool_calls" | "tool_use" => normalize_cursor_tool(value),
        "tool_result" | "terminal_result" | "command_result" => vec![tool_result_event(value)],
        _ => normalize_generic(value),
    }
}

fn normalize_cursor_tool(value: &Value) -> Vec<NormalizedEvent> {
    if let Some(event) = cursor_nested_tool_event(value) {
        return vec![event];
    }
    let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
    if subtype == "completed" {
        vec![tool_result_event(value)]
    } else if subtype == "progress" {
        Vec::new()
    } else {
        vec![tool_use_event(value)]
    }
}

fn cursor_nested_tool_event(value: &Value) -> Option<NormalizedEvent> {
    let parts = parse_cursor_tool(value)?;
    let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
    if subtype == "progress" {
        return None;
    }
    if subtype == "completed" {
        Some(NormalizedEvent {
            event_type: "tool_result",
            call_id: parts.call_id,
            tool: Some(parts.name),
            content: None,
            input: parts.args,
            output: parts.result.as_ref().map(tool_result_output_text),
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        })
    } else {
        Some(NormalizedEvent {
            event_type: "tool_use",
            call_id: parts.call_id,
            tool: Some(parts.name),
            content: None,
            input: parts.args,
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        })
    }
}

struct CursorToolParts {
    name: String,
    call_id: Option<String>,
    args: Option<Value>,
    result: Option<Value>,
}

fn parse_cursor_tool(value: &Value) -> Option<CursorToolParts> {
    let envelope = value.get("tool_call")?.as_object()?;
    let call_id = cursor_call_id(value, envelope);
    if let Some(function) = envelope.get("function") {
        if let Some(name) = function.get("name").and_then(Value::as_str) {
            if !name.trim().is_empty() {
                return Some(CursorToolParts {
                    name: cursor_title_tool(name),
                    call_id,
                    args: parse_tool_args(function.get("arguments")),
                    result: envelope.get("result").cloned(),
                });
            }
        }
    }
    let key = cursor_tool_payload_key(envelope)?;
    let payload = envelope.get(&key)?;
    Some(CursorToolParts {
        name: cursor_title_tool(key.trim_end_matches("ToolCall")),
        call_id,
        args: payload.get("args").cloned(),
        result: payload.get("result").cloned(),
    })
}

fn cursor_tool_payload_key(envelope: &serde_json::Map<String, Value>) -> Option<String> {
    let mut keys: Vec<&String> = envelope
        .keys()
        .filter(|key| key.len() > "ToolCall".len() && key.ends_with("ToolCall"))
        .collect();
    keys.sort();
    keys.into_iter().next().cloned()
}

fn cursor_call_id(value: &Value, envelope: &serde_json::Map<String, Value>) -> Option<String> {
    text_at(value, &["/call_id", "/id", "/tool_call_id"])
        .or_else(|| {
            envelope
                .get("toolCallId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .map(cursor_first_line)
        .filter(|id| !id.is_empty())
}

fn cursor_first_line(id: String) -> String {
    id.split('\n').next().unwrap_or(&id).trim().to_string()
}

fn cursor_title_tool(name: &str) -> String {
    let trimmed = name.trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn parse_tool_args(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    if let Some(text) = value.as_str() {
        return serde_json::from_str(text)
            .ok()
            .or_else(|| Some(Value::String(text.to_string())));
    }
    Some(value.clone())
}

fn json_preview(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

const TOOL_OUTPUT_CHARS: usize = 32_000;
/// diffString 单独预算：留出 success 信封空间，避免整段 JSON 被截断成非法结构。
const TOOL_DIFF_FIELD_CHARS: usize = 24_000;
const DIFF_OMITTED: &str = "…（diff 过长已省略，请在文件中查看）";

fn looks_like_unified_diff(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed.starts_with("diff ")
        || trimmed.starts_with("--- ")
        || trimmed.starts_with("+++ ")
        || trimmed.starts_with("@@ ")
        || trimmed.contains("\n@@ ")
}

fn shrink_string_fields(value: &mut Value, keys: &[&str], max_chars: usize) {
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
            DIFF_OMITTED.to_string()
        } else {
            let cut: String = text.chars().take(max_chars).collect();
            format!("{cut}\n…（内容已截断）")
        };
        object.insert((*key).to_string(), Value::String(next));
    }
}

/// Cursor Edit/Write 结果常带整文件 diffString，直接截断会切断 JSON，前端再误解析成乱码 diff。
fn tool_result_output_text(result: &Value) -> String {
    let mut owned = result.clone();
    if let Some(success) = owned.get_mut("success") {
        shrink_string_fields(
            success,
            &["diffString", "diff_string", "diff", "patch", "content"],
            TOOL_DIFF_FIELD_CHARS,
        );
    }
    shrink_string_fields(
        &mut owned,
        &["diffString", "diff_string", "diff", "patch", "content"],
        TOOL_DIFF_FIELD_CHARS,
    );
    truncate_and_redact(&json_preview(&owned), TOOL_OUTPUT_CHARS)
}

/// Cursor ACP 捕获传输错误后，用 `\n\nError: ${String(error)}` 再发一块助手正文。
/// `RetriableError: [unavailable] PING timed out` 是 HTTP/2 心跳超时，出现在回答已经写完之后。
const PING_TIMEOUT_NOTICE: &str = "Error: RetriableError: [unavailable] PING timed out";

enum PingTimeoutText {
    Keep,
    Drop,
    Replace(String),
}

fn scrub_ping_timeout_text(text: &str) -> PingTimeoutText {
    let end = text.trim_end();
    let Some(at) = end.rfind(PING_TIMEOUT_NOTICE) else {
        return PingTimeoutText::Keep;
    };
    if at + PING_TIMEOUT_NOTICE.len() != end.len() {
        return PingTimeoutText::Keep;
    }
    let before = &end[..at];
    if !before.is_empty() && !before.ends_with('\n') {
        return PingTimeoutText::Keep;
    }
    let kept = before.trim_end_matches(['\n', '\r']);
    if kept.trim().is_empty() {
        PingTimeoutText::Drop
    } else {
        PingTimeoutText::Replace(kept.to_string())
    }
}

fn is_codex_cli_noise(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.eq_ignore_ascii_case("Reading additional input from stdin...")
        || trimmed.starts_with("Reading additional input from stdin")
}

fn normalize_codex(value: &Value) -> Vec<NormalizedEvent> {
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !matches!(
        event_type,
        "item.started" | "item.updated" | "item.completed"
    ) {
        return normalize_generic(value);
    }
    let item = value.get("item").unwrap_or(value);
    let item_kind = item
        .get("type")
        .or_else(|| item.get("item_type"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    match item_kind {
        "agent_message" | "assistant_message" => text_at(item, &["/text", "/content"])
            .map(|text| {
                let event = normalized("text", Some(text));
                if event_type == "item.completed" {
                    event.with_final_replacement()
                } else {
                    event
                }
            })
            .into_iter()
            .collect(),
        "reasoning" => vec![normalized(
            "thinking",
            text_at(item, &["/text", "/content"]),
        )],
        "file_change" => normalize_codex_file_change(item, event_type),
        "command_execution" | "mcp_tool_call" | "tool_call" => {
            let mut event = if event_type == "item.completed" {
                tool_result_event(item)
            } else {
                tool_use_event(item)
            };
            // 命令在 item.command 上。通用解析会把它当成工具名，折叠里就认不出这是一条 shell。
            if item_kind == "command_execution" {
                if let Some(command) = item
                    .get("command")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|command| !command.is_empty())
                {
                    event.tool = Some("bash".to_string());
                    event.input = Some(serde_json::json!({ "command": command }));
                }
            }
            // codex 的 MCP 调用把 server 和 tool 分开放；通用解析只留了 tool，
            // 这里统一成 claude 的 mcp__<server>__<tool>，MCP Apps 才能找到是哪个 server（R27）
            if item_kind == "mcp_tool_call" {
                if let (Some(server), Some(tool)) = (
                    item.get("server").and_then(Value::as_str),
                    item.get("tool").and_then(Value::as_str),
                ) {
                    event.tool = Some(format!("mcp__{server}__{tool}"));
                }
            }
            vec![event]
        }
        _ => Vec::new(),
    }
}

fn normalize_codex_file_change(item: &Value, event_type: &str) -> Vec<NormalizedEvent> {
    let id = item.get("id").and_then(Value::as_str).unwrap_or("file");
    let Some(changes) = item.get("changes").and_then(Value::as_array) else {
        if event_type == "item.completed" {
            return Vec::new();
        }
        return vec![NormalizedEvent {
            event_type: "tool_use",
            call_id: Some(id.to_string()),
            tool: Some("apply_patch".into()),
            content: None,
            input: None,
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        }];
    };
    let mut events = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        let path = change
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if path.is_empty() {
            continue;
        }
        let call_id = format!("{id}:{index}");
        let input = json!({ "path": path });
        events.push(NormalizedEvent {
            event_type: "tool_use",
            call_id: Some(call_id.clone()),
            tool: Some("apply_patch".into()),
            content: None,
            input: Some(input),
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        });
        if event_type == "item.completed" {
            events.push(NormalizedEvent {
                event_type: "tool_result",
                call_id: Some(call_id),
                tool: Some("apply_patch".into()),
                content: change
                    .get("diff")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                input: None,
                output: None,
                replaces_final_text: false,
                parent_call_id: None,
                status: Some("ok".into()),
                output_json: None,
            });
        }
    }
    events
}

fn normalize_qwen_gemini(value: &Value) -> Vec<NormalizedEvent> {
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match event_type {
        "tool_call" | "tool_use" | "functionCall" => vec![tool_use_event(value)],
        "tool_result" | "functionResponse" => vec![tool_result_event(value)],
        "thinking" | "reasoning" => vec![normalized(
            "thinking",
            text_at(value, &["/text", "/content"]),
        )],
        _ => normalize_generic(value),
    }
}

fn normalize_copilot(value: &Value) -> Vec<NormalizedEvent> {
    let event_type = value.get("type").and_then(Value::as_str).unwrap_or("");
    let data = value.get("data").unwrap_or(value);
    match event_type {
        "assistant.message" => {
            let mut events = Vec::new();
            if let Some(thinking) =
                text_at(data, &["/reasoningText"]).filter(|text| !text.is_empty())
            {
                events.push(normalized("thinking", Some(thinking)));
            }
            if let Some(text) = text_at(data, &["/content"]).filter(|text| !text.is_empty()) {
                events.push(normalized("text", Some(text)).with_final_replacement());
            }
            if let Some(tools) = data.get("toolRequests").and_then(Value::as_array) {
                for tool in tools {
                    events.push(NormalizedEvent {
                        event_type: "tool_use",
                        call_id: tool
                            .get("toolCallId")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        tool: tool.get("name").and_then(Value::as_str).map(str::to_string),
                        content: None,
                        input: tool.get("arguments").cloned(),
                        output: None,
                        replaces_final_text: false,
                        parent_call_id: None,
                        status: None,
                        output_json: None,
                    });
                }
            }
            events
        }
        "assistant.message_delta" => text_at(data, &["/deltaContent"])
            .filter(|text| !text.is_empty())
            .map(|text| normalized("text", Some(text)))
            .into_iter()
            .collect(),
        "assistant.reasoning" | "assistant.reasoning_delta" => {
            text_at(data, &["/content", "/delta"])
                .filter(|text| !text.is_empty())
                .map(|text| normalized("thinking", Some(text)))
                .into_iter()
                .collect()
        }
        "tool.execution_complete" => vec![NormalizedEvent {
            event_type: "tool_result",
            call_id: data
                .get("toolCallId")
                .and_then(Value::as_str)
                .map(str::to_string),
            tool: None,
            content: text_at(data, &["/result/content", "/error/message"]),
            input: None,
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        }],
        _ => Vec::new(),
    }
}

fn normalize_opencode(value: &Value) -> Vec<NormalizedEvent> {
    match value.get("type").and_then(Value::as_str).unwrap_or("") {
        "text" => text_at(value, &["/part/text"])
            .filter(|text| !text.is_empty())
            .map(|text| normalized("text", Some(text)))
            .into_iter()
            .collect(),
        "tool_use" => {
            let call_id = value
                .pointer("/part/callID")
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut events = vec![NormalizedEvent {
                event_type: "tool_use",
                call_id: call_id.clone(),
                tool: value
                    .pointer("/part/tool")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                content: None,
                input: value.pointer("/part/state/input").cloned(),
                output: None,
                replaces_final_text: false,
                parent_call_id: None,
                status: None,
                output_json: None,
            }];
            let status = value
                .pointer("/part/state/status")
                .and_then(Value::as_str)
                .unwrap_or("");
            let output = text_at(value, &["/part/state/output"]).filter(|text| !text.is_empty());
            // pending / running 先只记进行中，完成后再配结果，才能和别的编辑并列。
            let finished = matches!(status, "completed" | "error" | "done")
                || (status.is_empty() && output.is_some());
            if finished {
                if let Some(output) = output {
                    events.push(NormalizedEvent {
                        event_type: "tool_result",
                        call_id,
                        tool: None,
                        content: Some(output),
                        input: None,
                        output: None,
                        replaces_final_text: false,
                        parent_call_id: None,
                        status: None,
                        output_json: None,
                    });
                }
            }
            events
        }
        "error" => text_at(value, &["/error/data/message", "/error/name"])
            .map(|text| normalized("error", Some(text)))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

fn normalize_pi(value: &Value) -> Vec<NormalizedEvent> {
    match value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        // 只取正文 / 思考增量：text_end 会把整段正文再发一遍，toolcall_delta 是工具参数 JSON。
        "message_update" => {
            let kind = match value
                .pointer("/assistantMessageEvent/type")
                .and_then(Value::as_str)
            {
                Some("text_delta") => "text",
                Some("thinking_delta") => "thinking",
                _ => return Vec::new(),
            };
            text_at(value, &["/assistantMessageEvent/delta"])
                .map(|text| normalized(kind, Some(text)))
                .into_iter()
                .collect()
        }
        "tool_execution_start" => vec![NormalizedEvent {
            event_type: "tool_use",
            call_id: text_at(value, &["/toolCallId"]),
            tool: text_at(value, &["/toolName"]),
            content: None,
            input: value.get("args").cloned(),
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        }],
        "tool_execution_end" => text_at(value, &["/result", "/result/content/0/text"])
            .map(|output| NormalizedEvent {
                event_type: "tool_result",
                call_id: text_at(value, &["/toolCallId"]),
                tool: text_at(value, &["/toolName"]),
                content: Some(output),
                input: None,
                output: None,
                replaces_final_text: false,
                parent_call_id: None,
                status: None,
                output_json: None,
            })
            .into_iter()
            .collect(),
        "error" => text_at(value, &["/message", "/errorMessage"])
            .map(|text| normalized("error", Some(text)))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

fn normalize_wire(value: &Value) -> Vec<NormalizedEvent> {
    match value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "text" => text_at(value, &["/text"])
            .map(|text| normalized("text", Some(text)))
            .into_iter()
            .collect(),
        "thinking" => text_at(value, &["/thinking"])
            .map(|text| normalized("thinking", Some(text)))
            .into_iter()
            .collect(),
        "tool_use" => vec![NormalizedEvent {
            event_type: "tool_use",
            call_id: text_at(value, &["/id"]),
            tool: text_at(value, &["/name"]),
            content: None,
            input: value.get("input").cloned(),
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: text_at(value, &["/status"]),
            output_json: None,
        }],
        "tool_result" => vec![NormalizedEvent {
            event_type: "tool_result",
            call_id: text_at(value, &["/call_id"]),
            tool: None,
            content: text_at(value, &["/output"]),
            input: None,
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        }],
        "error" => text_at(value, &["/error"])
            .map(|text| NormalizedEvent {
                status: text_at(value, &["/code"]),
                ..normalized("error", Some(text))
            })
            .into_iter()
            .collect(),
        "plan" => vec![NormalizedEvent {
            event_type: "todo",
            call_id: None,
            tool: Some("plan".into()),
            content: None,
            input: Some(json!({
                "todos": value
                    .get("input")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(|(index, entry)| json!({
                        "id": entry.get("id").cloned().unwrap_or_else(|| json!(format!("todo-{}", index + 1))),
                        "text": entry.get("content").or_else(|| entry.get("text")).or_else(|| entry.get("title")).cloned().unwrap_or(Value::Null),
                        "status": entry.get("status").cloned().unwrap_or_else(|| json!("pending"))
                    }))
                    .collect::<Vec<_>>()
            })),
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        }],
        "permission" => vec![NormalizedEvent {
            event_type: "permission",
            call_id: text_at(value, &["/id"]),
            tool: text_at(value, &["/tool"]),
            content: None,
            input: Some(json!({
                "options": value.get("options").cloned().unwrap_or(Value::Null),
                "toolCall": value.get("input").cloned().unwrap_or(Value::Null)
            })),
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: Some("pending".into()),
            output_json: None,
        }],
        "mode" => vec![NormalizedEvent {
            event_type: "mode_change",
            call_id: None,
            tool: None,
            content: None,
            input: Some(json!({
                "from": Value::Null,
                "to": value.get("content").cloned().unwrap_or(Value::Null),
                "source": "runtime"
            })),
            output: None,
            replaces_final_text: false,
            parent_call_id: None,
            status: None,
            output_json: None,
        }],
        _ => Vec::new(),
    }
}

fn normalize_generic(value: &Value) -> Vec<NormalizedEvent> {
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if matches!(
        event_type,
        "result" | "system" | "user" | "turn.started" | "turn.completed"
    ) {
        return Vec::new();
    }
    text_at(
        value,
        &[
            "/message/content/0/text",
            "/message/content",
            "/content",
            "/text",
            "/event/delta/text",
            "/delta/text",
            "/item/text",
            "/candidates/0/content/parts/0/text",
        ],
    )
    .map(|text| normalized("text", Some(text)))
    .into_iter()
    .collect()
}

/// 工具调用结束了上一句过程说明。下一句正文换掉它，同一句里的后续增量仍接着拼。
fn mark_text_after_tools(event: &mut NormalizedEvent, text_after_tools: &mut bool) {
    if matches!(event.event_type, "tool_use" | "tool_result") {
        *text_after_tools = true;
        return;
    }
    if event.event_type == "text" && *text_after_tools {
        event.replaces_final_text = true;
        *text_after_tools = false;
    }
}

fn normalized(event_type: &'static str, content: Option<String>) -> NormalizedEvent {
    NormalizedEvent {
        event_type,
        call_id: None,
        tool: None,
        content,
        input: None,
        output: None,
        replaces_final_text: false,
        parent_call_id: None,
        status: None,
        output_json: None,
    }
}

impl NormalizedEvent {
    fn with_final_replacement(mut self) -> Self {
        self.replaces_final_text = true;
        self
    }
}

fn tool_use_event(value: &Value) -> NormalizedEvent {
    NormalizedEvent {
        event_type: "tool_use",
        call_id: text_at(value, &["/id", "/call_id", "/tool_call_id", "/item/id"]),
        tool: text_at(
            value,
            &["/name", "/tool", "/tool_name", "/function/name", "/command"],
        ),
        content: None,
        input: value
            .get("input")
            .or_else(|| value.get("arguments"))
            .or_else(|| value.pointer("/function/arguments"))
            .cloned(),
        output: None,
        replaces_final_text: false,
        parent_call_id: None,
        status: None,
        output_json: None,
    }
}

fn tool_result_event(value: &Value) -> NormalizedEvent {
    let raw_output = text_at(
        value,
        &[
            "/output",
            "/content",
            "/result",
            "/aggregated_output",
            "/text",
        ],
    )
    .or_else(|| {
        let blocks = value.get("content")?.as_array()?;
        let text = blocks
            .iter()
            .filter_map(|block| match block.get("type").and_then(Value::as_str) {
                Some("text") => block
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                Some("image") => Some(tr!("[图片]")),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        (!text.is_empty()).then_some(text)
    });
    let failed = value.get("is_error").and_then(Value::as_bool) == Some(true)
        || matches!(
            value.get("status").and_then(Value::as_str),
            Some("failed" | "error")
        );
    NormalizedEvent {
        event_type: "tool_result",
        call_id: text_at(
            value,
            &[
                "/tool_use_id",
                "/call_id",
                "/tool_call_id",
                "/id",
                "/item/id",
            ],
        ),
        tool: text_at(value, &["/name", "/tool", "/tool_name", "/command"]),
        content: None,
        input: None,
        output: raw_output.map(|text| {
            if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                tool_result_output_text(&parsed)
            } else {
                truncate_and_redact(&text, TOOL_OUTPUT_CHARS)
            }
        }),
        replaces_final_text: false,
        parent_call_id: None,
        status: Some(if failed { "error" } else { "ok" }.to_string()),
        output_json: mcp_result_json(value),
    }
}

/// 单条原始结果上限（方案 §7.2）
const MAX_OUTPUT_JSON_BYTES: usize = 256 * 1024;

/// MCP 工具的原始 `CallToolResult`（content / structuredContent / isError），MCP Apps 的
/// `ui/notifications/tool-result` 要原样推给页面。`output` 里压平的文本不够用（structuredContent 会丢）。
/// - codex `mcp_tool_call.result`：`{ content, structured_content? }`
/// - claude `tool_result`：`content` 是块数组
fn mcp_result_json(value: &Value) -> Option<Value> {
    let is_error = value
        .get("is_error")
        .or_else(|| value.get("isError"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut result = if let Some(result) = value.get("result").filter(|result| {
        result.get("content").is_some_and(Value::is_array)
            || result.get("structured_content").is_some()
            || result.get("structuredContent").is_some()
    }) {
        result.clone()
    } else {
        let content = value.get("content").filter(|content| content.is_array())?;
        serde_json::json!({ "content": content })
    };
    let object = result.as_object_mut()?;
    if let Some(structured) = object.remove("structured_content") {
        object.insert("structuredContent".into(), structured);
    }
    if is_error && !object.contains_key("isError") {
        object.insert("isError".into(), Value::Bool(true));
    }
    (serde_json::to_string(&result).ok()?.len() <= MAX_OUTPUT_JSON_BYTES).then_some(result)
}

fn text_at(value: &Value, pointers: &[&str]) -> Option<String> {
    pointers.iter().find_map(|pointer| {
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(|text| truncate_and_redact(text, 64_000))
    })
}

const REDACTED: &str = "[已隐藏敏感信息]";

/// 先截断再脱敏：只对保留下来的那段跑正则。脱敏只替换已知的密钥形态，不整行抹掉正文。
fn truncate_and_redact(value: &str, max_chars: usize) -> String {
    match value.char_indices().nth(max_chars) {
        Some((end, _)) => format!("{}\n…（内容已截断）", redact_secrets(&value[..end])),
        None => redact_secrets(value),
    }
}

fn redact_secrets(value: &str) -> String {
    static PATTERNS: OnceLock<Vec<(Regex, String)>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            (r"\bsk-[A-Za-z0-9_\-]{16,}", REDACTED.to_string()),
            (r"\bgh[pousr]_[A-Za-z0-9]{20,}", REDACTED.to_string()),
            (r"\bgithub_pat_[A-Za-z0-9_]{20,}", REDACTED.to_string()),
            (r"(?i)\b(bearer)\s+[A-Za-z0-9._~+/=\-]{8,}", format!("$1 {REDACTED}")),
            (
                r#"(?i)("(?:api_?key|apikey|password|passwd|secret|client_secret|token|access_token|refresh_token|authorization)"\s*:\s*)"[^"]*""#,
                format!("$1\"{REDACTED}\""),
            ),
            (
                r#"(?i)\b(password|passwd|token|api_?key|apikey|secret|client_secret|access_token)=[^\s&"']+"#,
                format!("$1={REDACTED}"),
            ),
            (
                r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
                REDACTED.to_string(),
            ),
        ]
        .into_iter()
        .filter_map(|(pattern, replacement)| Some((Regex::new(pattern).ok()?, replacement)))
        .collect()
    });
    let mut text = value.to_string();
    for (pattern, replacement) in patterns {
        if pattern.is_match(&text) {
            text = pattern
                .replace_all(&text, replacement.as_str())
                .into_owned();
        }
    }
    text
}

/// 归一化（小写、去 `_`/`-`）后整键匹配：`max_tokens`、`token_count` 这类计数字段不算敏感。
fn is_sensitive_key(key: &str) -> bool {
    let normalized = key
        .chars()
        .filter(|c| !matches!(c, '_' | '-'))
        .collect::<String>()
        .to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "token"
            | "accesstoken"
            | "refreshtoken"
            | "idtoken"
            | "authtoken"
            | "sessiontoken"
            | "bearertoken"
            | "apikey"
            | "xapikey"
            | "secret"
            | "clientsecret"
            | "secretkey"
            | "secretaccesskey"
            | "awssecretaccesskey"
            | "password"
            | "passwd"
            | "authorization"
            | "privatekey"
    )
}

fn sanitize_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if is_sensitive_key(key) {
                    *child = Value::String(REDACTED.to_string());
                } else {
                    sanitize_value(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(sanitize_value),
        _ => {}
    }
}

fn timeline_item(seq: u32, event: NormalizedEvent) -> TimelineItem {
    TimelineItem {
        seq,
        event_type: event.event_type,
        call_id: event.call_id,
        tool: event.tool,
        content: event.content,
        input: event.input,
        output: event.output,
        created_at: Utc::now().to_rfc3339(),
        replaces_final_text: event.replaces_final_text,
        parent_call_id: event.parent_call_id,
        status: event.status,
        output_json: event.output_json,
    }
}

fn should_merge_timeline(previous: &TimelineItem, event: &NormalizedEvent) -> bool {
    if event.replaces_final_text && event.event_type == "text" {
        return false;
    }
    if matches!(event.event_type, "text" | "thinking") && previous.event_type == event.event_type {
        return true;
    }
    if previous.event_type != "tool_use" || event.event_type != "tool_use" {
        return false;
    }
    match (&previous.call_id, &event.call_id) {
        (Some(left), Some(right)) => left == right,
        (Some(_), None) => event.tool.is_none() && event.input.is_none(),
        _ => false,
    }
}

fn merge_timeline_item(previous: &TimelineItem, mut item: TimelineItem) -> TimelineItem {
    item.replaces_final_text = previous.replaces_final_text || item.replaces_final_text;
    if item.tool.is_none() {
        item.tool = previous.tool.clone();
    }
    if item.call_id.is_none() {
        item.call_id = previous.call_id.clone();
    }
    let mut combined = previous.content.clone().unwrap_or_default();
    combined.push_str(item.content.as_deref().unwrap_or_default());
    // 流式工具参数是半截 JSON，没闭合的不必尝试解析。
    let parsed = combined
        .trim_end()
        .ends_with(['}', ']'])
        .then(|| serde_json::from_str::<Value>(&combined).ok())
        .flatten();
    item.input = parsed.or(item.input).or_else(|| previous.input.clone());
    if !combined.is_empty() {
        item.content = Some(combined);
    }
    if item.output.is_none() {
        item.output = previous.output.clone();
    }
    if item.parent_call_id.is_none() {
        item.parent_call_id = previous.parent_call_id.clone();
    }
    if item.status.is_none() {
        item.status = previous.status.clone();
    }
    if item.output_json.is_none() {
        item.output_json = previous.output_json.clone();
    }
    item
}

fn persist_timeline_item(app: &AppHandle, run_id: &str, session_id: &str, item: &TimelineItem) {
    let input_json = item
        .input
        .as_ref()
        .and_then(|value| serde_json::to_string(value).ok());
    let output_json = item
        .output_json
        .as_ref()
        .and_then(|value| serde_json::to_string(value).ok());
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        crate::diag::write(&format!(
            "RUN_EVENT persist {run_id}:{} skipped: db lock failed",
            item.seq
        ));
        return;
    };
    let result = db.execute(
        "INSERT INTO run_events
             (id, run_id, session_id, seq, event_type, call_id, tool, content, input_json, output, created_at,
              parent_call_id, status, output_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(run_id, seq) DO UPDATE SET
               call_id=excluded.call_id, tool=excluded.tool, content=excluded.content,
               input_json=excluded.input_json, output=excluded.output,
               parent_call_id=excluded.parent_call_id, status=excluded.status,
               output_json=excluded.output_json",
        params![
            format!("{run_id}:{}", item.seq),
            run_id,
            session_id,
            item.seq,
            item.event_type,
            item.call_id,
            item.tool,
            item.content,
            input_json,
            item.output,
            item.created_at,
            item.parent_call_id,
            item.status,
            output_json
        ],
    );
    if let Err(error) = result {
        crate::diag::write(&format!(
            "RUN_EVENT persist {run_id}:{} failed: {error}",
            item.seq
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        claude_control_response, is_stream_turn_result, keep_warm_stdin, mark_text_after_tools,
        merge_timeline_item, normalize_runtime_line, push_tail, remember_claude_block,
        replace_assignment, runtime_stdin_payload, sanitize_value, scrub_ping_timeout_text,
        should_merge_timeline, stamp_claude_tool_delta, stream_result_is_error, timeline_item,
        tool_result_output_text, tool_use_event, truncate_and_redact, NormalizedEvent,
        PendingStream, PingTimeoutText, ToolErrorActor, ToolErrorTracker, DIFF_OMITTED,
        MAX_CONSECUTIVE_TOOL_ERRORS,
    };
    use rusqlite::params;
    use serde_json::{json, Value};

    #[test]
    fn ping_timeout_notice_is_removed_from_a_finished_answer() {
        let notice = "\n\nError: RetriableError: [unavailable] PING timed out";
        assert!(matches!(
            scrub_ping_timeout_text(notice),
            PingTimeoutText::Drop
        ));
        match scrub_ping_timeout_text(&format!("设置页会走一遍。{notice}")) {
            PingTimeoutText::Replace(text) => assert_eq!(text, "设置页会走一遍。"),
            _ => panic!("expected the answer to remain"),
        }
        assert!(matches!(
            scrub_ping_timeout_text(
                "正文里提到 Error: RetriableError: [unavailable] PING timed out 之后还有话"
            ),
            PingTimeoutText::Keep
        ));
    }

    #[test]
    fn testing_output_ignores_stdin_notice_and_uses_final_message() {
        let stream = concat!(
            "Reading additional input from stdin...\n",
            r#"{"type":"item.updated","item":{"type":"agent_message","text":"hel"}}"#,
            "\n",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"hello"}}"#,
        );
        let (reply, error) = super::drive_output(stream.as_bytes(), "codex", None);
        assert_eq!(reply, "hello");
        assert!(error.is_empty());
    }

    #[test]
    fn cli_model_selection_skips_placeholders_and_preserves_explicit_ids() {
        for provider in [
            "cursor",
            "claude",
            "codebuddy",
            "codex",
            "copilot",
            "opencode",
            "codearts",
            "deveco",
            "gemini",
            "qwen",
            "pi",
            "omp",
        ] {
            let args = |model| super::apply_options(vec![], provider, model, &[], None);
            for model in ["auto", "", "  ", " auto "] {
                assert!(args(model).is_empty(), "{provider} {model:?}");
            }
            assert_eq!(args(" my-model "), ["--model", "my-model"], "{provider}");
        }
    }

    #[test]
    fn warm_pool_keeps_stdin_open_after_a_successful_result() {
        let ok = json!({"type":"result","subtype":"success","is_error":false});
        let err = json!({"type":"result","subtype":"error_during_execution","is_error":true});
        assert!(is_stream_turn_result("claude", &ok));
        assert!(is_stream_turn_result("codebuddy", &ok));
        assert!(!is_stream_turn_result("cursor", &ok));
        assert!(!stream_result_is_error(&ok));
        assert!(stream_result_is_error(&err));
        assert!(keep_warm_stdin(true, false));
        assert!(!keep_warm_stdin(true, true));
        assert!(!keep_warm_stdin(false, false));
    }

    fn skill_resource(id: &str, name: &str, source_path: &str) -> crate::models::GlobalResource {
        crate::models::GlobalResource {
            id: id.into(),
            kind: "skill",
            owner: "multara".into(),
            scope: "global",
            source_label: String::new(),
            name: name.into(),
            description: String::new(),
            source_path: source_path.into(),
            enabled: true,
            updated_at: String::new(),
            transport: String::new(),
            summary: String::new(),
            needs_auth: false,
            config_status: String::new(),
        }
    }

    #[test]
    fn oversized_skill_stays_authorized_as_a_path() {
        let mut used = 0_u64;
        let mut inlined = Vec::new();
        for (name, size) in [
            ("a", 100 * 1024_u64),
            ("b", 100 * 1024),
            ("c", 100 * 1024),
            ("d", 50 * 1024),
            ("huge", 128 * 1024 + 1),
        ] {
            if super::skill_fits_inline(size, used) {
                used += size;
                inlined.push(name);
            }
        }
        assert_eq!(inlined, ["a", "b", "d"]);
        assert!(super::skill_fits_inline(128 * 1024, 128 * 1024));
        assert!(!super::skill_fits_inline(128 * 1024, 128 * 1024 + 1));

        let section = super::skill_prompt_section("agency", "/skills/agency/SKILL.md", None);
        assert!(section.starts_with("### agency (`/skills/agency/SKILL.md`)"));
        assert!(section.contains("按它执行前先读这个文件"));
        assert!(section.contains("直接改这个文件"));

        let inlined_section =
            super::skill_prompt_section("small", "/skills/small/SKILL.md", Some("do the thing"));
        assert!(inlined_section.contains("do the thing"));
        assert!(!inlined_section.contains("文件过大"));
    }

    #[test]
    fn skill_chips_are_parsed_by_id_and_by_marked_slash_name() {
        let message = "[实体引用] skill skill%3Amultara%3Arepo repo\n\n修改这个skill \u{2060}/repo\u{2060} ，加一条";
        assert_eq!(
            super::referenced_resource_ids(message, "skill"),
            ["skill:multara:repo"]
        );
        assert_eq!(super::invoked_skill_names(message), ["repo"]);
    }

    #[test]
    fn reference_lines_tell_the_agent_where_and_how_to_look() {
        let prompt = "[实体引用] skill skill%3Amultara%3Arepo repo\n\
                      [实体引用] task t1 %E4%BF%AE%E6%8C%89%E9%92%AE\n\
                      [实体引用] session s1 %E6%97%A7%E4%BC%9A%E8%AF%9D\n\
                      [实体引用] workflow wf1 %E5%BB%BA%E4%BB%93\n\
                      [实体引用] skill skill%3Amultara%3Agone gone\n\
                      \n\
                      改一下";
        let scanned = [skill_resource("skill:multara:repo", "repo", "/skills/repo")];
        let described = super::describe_references(prompt, &scanned);
        assert!(described.contains("[引用 Skill] repo：/skills/repo/SKILL.md"));
        assert!(described.contains("[引用任务] 修按钮（id `t1`）：用 `multara task get t1` 查看"));
        assert!(described.contains("`multara session history s1`"));
        assert!(described
            .contains("[引用工作流] 建仓（id `wf1`）：用 `multara workflow draft wf1` 查看草稿"));
        assert!(described.contains("`multara workflow publish wf1`"));
        let automation =
            super::describe_references("[实体引用] automation a1 %E6%97%A5%E6%8A%A5\n改", &[]);
        assert!(automation.contains("[引用自动化] 日报（id `a1`）"));
        assert!(automation.contains("`multara automation get a1`"));
        assert!(automation.contains("`multara automation update a1`"));
        assert!(described.contains("[引用 Skill] gone：本机没有找到这个 Skill"));
        assert!(!described.contains("[实体引用]"));
        assert!(described.ends_with("改一下"));
    }

    fn text_event(text: &str, replaces: bool) -> NormalizedEvent {
        NormalizedEvent {
            event_type: "text",
            call_id: None,
            tool: None,
            content: Some(text.into()),
            input: None,
            output: None,
            replaces_final_text: replaces,
            parent_call_id: None,
            status: None,
            output_json: None,
        }
    }

    #[test]
    fn card_reply_silence_note_and_mention() {
        assert!(matches!(
            super::classify_card_reply("  "),
            super::CardReply::Silent
        ));
        assert!(matches!(
            super::classify_card_reply("评论："),
            super::CardReply::Silent
        ));
        match super::classify_card_reply("评论：等他写完即可") {
            super::CardReply::Note(text) => assert_eq!(text, "等他写完即可"),
            other => panic!("expected note, got {other:?}"),
        }
        match super::classify_card_reply("文档路径对上了") {
            super::CardReply::Reply(text) => assert_eq!(text, "文档路径对上了"),
            other => panic!("expected reply, got {other:?}"),
        }
        assert!(matches!(
            super::classify_card_reply("@CMDB发布（无补充，本轮不回复。）"),
            super::CardReply::Silent
        ));
        assert!(matches!(
            super::classify_card_reply("[@CMDB发布](mention://agent/cmdb)（无补充，本轮不回复。）"),
            super::CardReply::Silent
        ));
        assert!(matches!(
            super::classify_card_reply("评论：无补充"),
            super::CardReply::Silent
        ));
        match super::classify_card_reply("评论：@CMDB发布 等他写完即可") {
            super::CardReply::Note(text) => assert_eq!(text, "等他写完即可"),
            other => panic!("expected note, got {other:?}"),
        }
        match super::classify_card_reply("@CMDB发布 再查一下订单") {
            super::CardReply::Reply(text) => assert!(text.contains("再查一下订单")),
            other => panic!("expected reply, got {other:?}"),
        }
    }

    #[test]
    fn mention_paragraphs_dispatch_members_and_leave_the_rest() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO projects (id, name, created_at, opened_at) VALUES ('p', 'P', 'n', 'n');
             INSERT INTO agents (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
               VALUES ('miku', 'Miku', '', '', '', 'cursor', 'auto', 1),
                      ('doc', '文档助手', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions (id, project_id, title, target_type, target_id, created_at, updated_at)
               VALUES ('s', 'p', 'S', 'agent', 'miku', 'n', 'n');
             INSERT INTO agent_runs (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
               VALUES ('r', 's', 'miku', 'cursor', 'go', 'completed', 'n', 'agent');
             INSERT INTO messages (id, session_id, role, content, created_at)
               VALUES ('run:r', 's', 'assistant', 'x', '2026-01-01T00:00:00+00:00');",
        )
        .unwrap();
        let output = "好的，我来安排。\n\n[@文档助手](mention://agent/doc) 写一段简介\n\n稍等。";
        let created =
            super::dispatch_mentions(&db, "r", output, "2026-01-01T00:00:00+00:00").unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].1, "doc");
        let content: String = db
            .query_row("SELECT content FROM messages WHERE id='run:r'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(content, "好的，我来安排。\n\n稍等。");
        let instruction: String = db
            .query_row(
                "SELECT content FROM messages WHERE message_kind='assignment'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(instruction, "写一段简介");
        let long = "好的。\n\n[@文档助手](mention://agent/doc) 两件事：\n\n1）改规则\n\n2）改工单";
        // 同一轮已经派过，长正文这条用来单独验证分段，换一条还没派过的 run。
        db.execute(
            "INSERT INTO agent_runs (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES ('r2', 's', 'miku', 'cursor', 'go', 'completed', 'n', 'agent')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES ('run:r2', 's', 'assistant', 'x', '2026-01-01T00:00:02+00:00')",
            [],
        )
        .unwrap();
        super::dispatch_mentions(&db, "r2", long, "2026-01-01T00:00:02+00:00").unwrap();
        let long_instruction: String = db
            .query_row(
                "SELECT content FROM messages WHERE message_kind='assignment' AND agent_id='miku' ORDER BY created_at DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(long_instruction.contains("两件事："));
        assert!(long_instruction.contains("1）改规则"));
        assert!(long_instruction.contains("2）改工单"));
        let leader_left: String = db
            .query_row("SELECT content FROM messages WHERE id='run:r2'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(leader_left, "好的。");
        // 重复收口不会再派一次
        assert!(
            super::dispatch_mentions(&db, "r", output, "2026-01-01T00:00:01+00:00")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_no_reply_mention_does_not_wake_the_member_or_stay_on_screen() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
               VALUES ('miku', 'Miku', '', '', '', 'cursor', 'auto', 1),
                      ('cmdb', 'CMDB发布', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
               VALUES ('s', 'S', 'agent', 'miku', 'n', 'n');
             INSERT INTO agent_runs (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
               VALUES ('r', 's', 'miku', 'cursor', 'go', 'completed', 'n', 'agent');
             INSERT INTO messages (id, session_id, role, content, created_at)
               VALUES ('run:r', 's', 'assistant', 'x', '2026-01-01T00:00:00+00:00');",
        )
        .unwrap();
        let created = super::dispatch_mentions(
            &db,
            "r",
            "@CMDB发布（无补充，本轮不回复。）",
            "2026-01-01T00:00:00+00:00",
        )
        .unwrap();
        assert!(created.is_empty());
        let runs: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE parent_run_id='r'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(runs, 0);
        let messages: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE id='run:r'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(messages, 0);
    }

    #[test]
    fn multiple_members_get_real_assignment_cards_before_owner_summary() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
               VALUES ('lead', '负责人', '', '', '', 'cursor', 'auto', 1),
                      ('db', '测试库查询', '', '', '', 'cursor', 'auto', 1),
                      ('logs', '测试日志', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
               VALUES ('s', '聊天', 'agent', 'lead', 'now', 'now');
             INSERT INTO agent_runs (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
               VALUES ('r', 's', 'lead', 'cursor', '查账号', 'completed', 'now', 'agent');
             INSERT INTO messages (id, session_id, role, content, created_at)
               VALUES ('run:r', 's', 'assistant', '准备安排', '2026-01-01T00:00:00+00:00');",
        ).unwrap();
        let now = "2026-01-01T00:00:01+00:00";
        assert!(
            super::dispatch_mentions(&db, "r", "准备安排测试库查询和测试日志。", now)
                .unwrap()
                .is_empty()
        );
        let output = "我来安排。\n\n[@测试库查询](mention://agent/db) 查准入条件\n\n[@测试日志](mention://agent/logs) 核对失败原因";
        let created = super::dispatch_mentions(&db, "r", output, now).unwrap();
        assert_eq!(created.len(), 2);
        let count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE message_kind='assignment'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        for (id, agent_id) in &created {
            let parent: String = db
                .query_row(
                    "SELECT parent_run_id FROM agent_runs WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(parent, "r");
            assert!(!crate::runtime_brief::session_is_lead(&db, "s", agent_id, true).unwrap());
        }
        assert!(super::dispatch_mentions(&db, "r", output, now)
            .unwrap()
            .is_empty());
        let first = &created[0].0;
        db.execute(
            "UPDATE agent_runs SET status='completed' WHERE id=?1",
            [first],
        )
        .unwrap();
        db.execute("INSERT INTO messages (id, session_id, role, content, created_at) VALUES (?1, 's', 'assistant', '已找到账号', ?2)", params![format!("run:{first}"), now]).unwrap();
        let second = &created[1].0;
        db.execute(
            "UPDATE agent_runs SET status='completed' WHERE id=?1",
            [second],
        )
        .unwrap();
        db.execute("INSERT INTO messages (id, session_id, role, content, created_at) VALUES (?1, 's', 'assistant', '下一步应查前端', ?2)", params![format!("run:{second}"), now]).unwrap();
        let lead_runs: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE agent_id='lead' AND id != 'r'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(lead_runs, 0);
        let woken = super::dispatch_mentions(
            &db,
            second,
            "下一步应查前端。\n\n[@负责人](mention://agent/lead) 接着查前端为什么没带上 session。",
            now,
        )
        .unwrap();
        assert_eq!(woken.len(), 1);
        assert_eq!(woken[0].1, "lead");
        let summary: String = db
            .query_row(
                "SELECT assignment FROM agent_runs WHERE id=?1",
                [&woken[0].0],
                |r| r.get(0),
            )
            .unwrap();
        assert!(summary.contains("接着查前端"));
        assert!(summary.contains("不 @ 就不会再叫起对方"));
    }

    #[test]
    fn card_mentions_continue_past_the_old_three_hop_cap() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
               VALUES ('lead', '负责人', '', '', '', 'cursor', 'auto', 1),
                      ('logs', '生产日志', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
               VALUES ('s', '聊天', 'agent', 'lead', 'now', 'now');
             INSERT INTO agent_runs (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
               VALUES ('r0', 's', 'lead', 'cursor', '查记录', 'completed', 'now', 'agent');
             INSERT INTO messages (id, session_id, role, content, created_at)
               VALUES ('run:r0', 's', 'assistant', '开始查', '2026-01-01T00:00:00+00:00');",
        )
        .unwrap();

        let mut run_id = "r0".to_string();
        let mut speaker = "lead";
        for hop in 1..=10 {
            let target = if speaker == "lead" { "logs" } else { "lead" };
            let target_name = if target == "lead" {
                "负责人"
            } else {
                "生产日志"
            };
            let output =
                format!("查完了。\n\n[@{target_name}](mention://agent/{target}) 第 {hop} 跳继续。");
            let created =
                super::dispatch_mentions(&db, &run_id, &output, "2026-01-01T00:00:00+00:00")
                    .unwrap();
            assert_eq!(
                created.len(),
                1,
                "hop {hop} should still wake the other side"
            );
            assert_eq!(created[0].1, target);
            run_id = created[0].0.clone();
            speaker = target;
        }
    }

    #[test]
    fn tool_error_limit_is_counted_per_agent_role() {
        let mut tracker = ToolErrorTracker::default();
        for _ in 0..MAX_CONSECUTIVE_TOOL_ERRORS - 1 {
            assert_eq!(tracker.record(None, true), None);
            assert_eq!(tracker.record(Some("task-call"), true), None);
        }

        assert_eq!(
            tracker.record(Some("task-call"), true),
            Some(ToolErrorActor::SubAgent("task-call".to_string()))
        );
        assert_eq!(tracker.record(None, true), Some(ToolErrorActor::Root));
    }

    #[test]
    fn successful_tool_result_only_resets_its_agent_role() {
        let mut tracker = ToolErrorTracker::default();
        for _ in 0..MAX_CONSECUTIVE_TOOL_ERRORS - 1 {
            assert_eq!(tracker.record(None, true), None);
            assert_eq!(tracker.record(Some("task-call"), true), None);
        }

        assert_eq!(tracker.record(Some("task-call"), false), None);
        assert_eq!(tracker.record(None, true), Some(ToolErrorActor::Root));
        assert_eq!(tracker.record(Some("task-call"), true), None);
    }

    #[test]
    fn replaces_only_assignment_argument() {
        assert_eq!(
            replace_assignment(vec!["-p".into(), "task".into()], "task", "full prompt"),
            vec!["-p", "full prompt"]
        );
        assert_eq!(
            replace_assignment(
                vec!["task".into(), "--note".into(), "task".into()],
                "task",
                "full prompt"
            ),
            vec!["full prompt", "--note", "task"]
        );
    }

    #[test]
    fn pending_stream_appends_in_place() {
        let mut pending = PendingStream::new();
        pending.start(timeline_item(1, text_event("你好", true)));
        pending.append(text_event("，世界", false));
        let item = pending.item.as_ref().unwrap();
        assert_eq!(item.content.as_deref(), Some("你好，世界"));
        assert!(item.replaces_final_text);
        assert_eq!(pending.chunk, "你好，世界");
    }

    #[test]
    fn claude_partial_tool_delta_keeps_the_call_id() {
        let start = r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"call-edit","name":"Edit","input":{}}}"#;
        let delta = r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"file_path\":\"src/a.ts\""}}"#;
        let mut blocks = std::collections::HashMap::new();
        let started = normalize_runtime_line("claude", start, false);
        remember_claude_block(&serde_json::from_str(start).unwrap(), &started, &mut blocks);
        let mut streamed = normalize_runtime_line("claude", delta, false);
        stamp_claude_tool_delta(
            &serde_json::from_str(delta).unwrap(),
            &mut streamed,
            &blocks,
        );
        assert_eq!(streamed[0].call_id.as_deref(), Some("call-edit"));
        assert_eq!(streamed[0].tool.as_deref(), Some("Edit"));
    }

    #[test]
    fn codex_file_change_lists_each_path() {
        let started = normalize_runtime_line(
            "codex",
            r#"{"type":"item.started","item":{"id":"fc1","type":"file_change","changes":[{"path":"a.ts"},{"path":"b.ts"}]}}"#,
            false,
        );
        assert_eq!(started.len(), 2);
        assert!(started.iter().all(|event| event.event_type == "tool_use"));
        let done = normalize_runtime_line(
            "codex",
            r#"{"type":"item.completed","item":{"id":"fc1","type":"file_change","changes":[{"path":"a.ts"},{"path":"b.ts"}]}}"#,
            false,
        );
        assert_eq!(done.len(), 4);
        assert_eq!(done[1].event_type, "tool_result");
        assert_eq!(done[3].event_type, "tool_result");
    }

    #[test]
    fn normalizes_claude_fixture() {
        let events = normalize_runtime_line(
            "claude",
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"check"},{"type":"tool_use","id":"call-1","name":"Read","input":{"path":"a.rs"}},{"type":"text","text":"done"}]}}"#,
            false,
        );
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].event_type, "thinking");
        assert_eq!(events[1].call_id.as_deref(), Some("call-1"));
        assert_eq!(events[2].content.as_deref(), Some("done"));
        assert!(events[2].replaces_final_text);
    }

    #[test]
    fn normalizes_claude_api_retry_as_retry_status() {
        let events = normalize_runtime_line(
            "claude",
            r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":30000,"error":"Request timed out."}"#,
            false,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "error");
        assert!(events[0].status.is_none());
        assert_eq!(
            events[0].content.as_deref(),
            Some("Request timed out, retrying (2/10)")
        );
        let input = events[0].input.as_ref().unwrap();
        assert_eq!(input.get("kind").and_then(Value::as_str), Some("retry"));
        assert_eq!(input.get("attempt").and_then(Value::as_u64), Some(2));
        assert_eq!(input.get("maxRetries").and_then(Value::as_u64), Some(10));
        assert_eq!(
            input.get("retryDelayMs").and_then(Value::as_u64),
            Some(30000)
        );
        assert_eq!(
            input.get("error").and_then(Value::as_str),
            Some("Request timed out.")
        );
    }

    #[test]
    fn normalizes_claude_api_retry_without_counts_and_redacts_error() {
        let events = normalize_runtime_line(
            "claude",
            r#"{"type":"system","subtype":"api_retry","error":"upstream failed with sk-abcdefghijklmnopqrstuvwx"}"#,
            false,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].content.as_deref(),
            Some("Request timed out, retrying")
        );
        let error = events[0]
            .input
            .as_ref()
            .and_then(|input| input.get("error"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(!error.contains("sk-abcdefghijklmnopqrstuvwx"));
    }

    #[test]
    fn ignores_unknown_claude_system_events() {
        assert!(normalize_runtime_line(
            "claude",
            r#"{"type":"system","subtype":"init","session_id":"abc"}"#,
            false,
        )
        .is_empty());
    }

    #[test]
    fn replays_plan_fixture_and_assembles_artifact() {
        let fixture = include_str!("../tests/fixtures/plan_subagent/claude_plan_mode.jsonl");
        let mut plan_markdown = None;
        let mut final_text = String::new();
        for line in fixture.lines() {
            for event in normalize_runtime_line("claude", line, false) {
                if event.event_type == "tool_use"
                    && event.tool.as_deref() == Some("Write")
                    && event
                        .input
                        .as_ref()
                        .and_then(|input| input.get("file_path"))
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|path| path.contains("/.claude/plans/"))
                {
                    plan_markdown = event
                        .input
                        .as_ref()
                        .and_then(|input| input.get("content"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string);
                }
                if event.event_type == "text" {
                    final_text = event.content.unwrap_or_default();
                }
            }
        }
        let artifact = crate::plan::assemble_plan_artifact(
            plan_markdown.as_deref(),
            &final_text,
            None,
            Vec::new(),
        );
        assert!(artifact.markdown.starts_with("# Plan:"));
        assert!(artifact.structured);
        assert_eq!(artifact.steps.len(), 8);
    }

    #[test]
    fn replays_claude_auto_plan_control_requests() {
        let fixture =
            include_str!("../tests/fixtures/plan_subagent/claude_auto_plan_permissions.jsonl");
        let responses = fixture
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter_map(|value| claude_control_response(&value, "zh-CN"))
            .collect::<Vec<_>>();
        assert_eq!(responses.len(), 2);
        assert_eq!(
            responses[0].pointer("/response/response/behavior"),
            Some(&json!("allow"))
        );
        assert_eq!(
            responses[0].pointer("/response/response/updatedInput/file_path"),
            Some(&json!("/tmp/claude-auto-plan/auth.py"))
        );
        assert_eq!(
            responses[1].pointer("/response/response/behavior"),
            Some(&json!("deny"))
        );
        assert!(responses[1]
            .pointer("/response/response/message")
            .and_then(Value::as_str)
            .is_some_and(|message| message.contains("等待")));

        let events = include_str!("../tests/fixtures/plan_subagent/claude_auto_plan_exit.jsonl")
            .lines()
            .flat_map(|line| normalize_runtime_line("claude", line, false))
            .collect::<Vec<_>>();
        assert!(events.iter().any(|event| {
            event.event_type == "mode_change" && event.tool.as_deref() == Some("EnterPlanMode")
        }));
        let plan = events
            .iter()
            .find_map(|event| {
                (event.event_type == "tool_use" && event.tool.as_deref() == Some("ExitPlanMode"))
                    .then(|| event.input.as_ref()?.get("plan")?.as_str())
                    .flatten()
            })
            .unwrap();
        let artifact = crate::plan::assemble_plan_artifact(Some(plan), "", None, Vec::new());
        assert!(artifact.markdown.starts_with("# 认证错误重构"));
        assert!(artifact.structured);
    }

    #[test]
    fn replays_cursor_and_opencode_plan_fixtures() {
        let cursor = include_str!("../tests/fixtures/plan_subagent/cursor_plan_mode.jsonl")
            .lines()
            .flat_map(|line| normalize_runtime_line("cursor", line, false))
            .collect::<Vec<_>>();
        let plan_markdown = cursor
            .iter()
            .find(|event| {
                event.event_type == "tool_use" && event.tool.as_deref() == Some("CreatePlan")
            })
            .and_then(|event| event.input.as_ref())
            .and_then(|input| input.get("plan"))
            .and_then(serde_json::Value::as_str);
        let cursor_artifact = crate::plan::assemble_plan_artifact(
            plan_markdown,
            "已生成计划，工作区未修改。",
            None,
            Vec::new(),
        );
        assert!(cursor_artifact.markdown.starts_with("# 给 hello.txt"));
        assert!(cursor_artifact.structured);

        let opencode = include_str!("../tests/fixtures/plan_subagent/opencode_plan_mode.jsonl")
            .lines()
            .flat_map(|line| normalize_runtime_line("opencode", line, false))
            .collect::<Vec<_>>();
        let final_text = opencode
            .iter()
            .filter(|event| event.event_type == "text")
            .filter_map(|event| event.content.as_deref())
            .last()
            .unwrap_or_default();
        let opencode_artifact =
            crate::plan::assemble_plan_artifact(None, final_text, None, Vec::new());
        assert!(opencode_artifact.markdown.starts_with("# 修改方案"));
        assert!(opencode_artifact.structured);
    }

    #[test]
    fn replays_copilot_pi_omp_plan_fixtures() {
        for (runtime, fixture) in [
            (
                "copilot",
                include_str!("../tests/fixtures/plan_subagent/copilot_plan_mode.jsonl"),
            ),
            (
                "pi",
                include_str!("../tests/fixtures/plan_subagent/pi_plan_mode.jsonl"),
            ),
            (
                "omp",
                include_str!("../tests/fixtures/plan_subagent/omp_plan_mode.jsonl"),
            ),
        ] {
            let events = fixture
                .lines()
                .flat_map(|line| normalize_runtime_line(runtime, line, false))
                .collect::<Vec<_>>();
            let text = events
                .iter()
                .filter(|event| event.event_type == "text")
                .filter_map(|event| event.content.as_deref())
                .collect::<String>();
            let artifact = crate::plan::assemble_plan_artifact(None, &text, None, Vec::new());
            assert!(artifact.markdown.starts_with("# 给 hello.txt"), "{runtime}");
            assert_eq!(
                artifact.markdown.matches("# 给 hello.txt").count(),
                1,
                "{runtime}"
            );
            assert!(artifact.structured, "{runtime}");
            for kind in ["tool_use", "tool_result"] {
                assert!(
                    events.iter().any(|event| event.event_type == kind),
                    "{runtime} {kind}"
                );
            }
        }
    }

    #[test]
    fn replays_nested_agent_fixtures_without_leaking_prompt_as_text() {
        let mut events = Vec::new();
        for fixture in [
            include_str!("../tests/fixtures/plan_subagent/claude_nested_task.jsonl"),
            include_str!("../tests/fixtures/plan_subagent/claude_subagent_tools.jsonl"),
        ] {
            for line in fixture.lines() {
                events.extend(normalize_runtime_line("claude", line, false));
            }
        }
        assert!(events.iter().any(|event| event.event_type == "agent_start"));
        assert!(events.iter().any(|event| event.event_type == "agent_end"));
        assert!(events.iter().any(|event| event.parent_call_id.is_some()));
        let child_text = normalize_runtime_line(
            "claude",
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"child"}]},"parent_tool_use_id":"parent"}"#,
            false,
        );
        assert_eq!(child_text[0].event_type, "thinking");
        assert_eq!(child_text[0].parent_call_id.as_deref(), Some("parent"));
        assert!(!events.iter().any(|event| {
            event.event_type == "text"
                && event
                    .content
                    .as_deref()
                    .is_some_and(|text| text.starts_with("Use the Agent"))
        }));
    }

    #[test]
    fn wire_mode_and_plan_are_normalized() {
        let mode = normalize_runtime_line("wire", r#"{"type":"mode","content":"plan"}"#, false);
        assert_eq!(mode[0].event_type, "mode_change");
        assert_eq!(mode[0].input.as_ref().unwrap()["source"], "runtime");
        let todo = normalize_runtime_line(
            "wire",
            r#"{"type":"plan","input":[{"content":"Inspect","status":"in_progress"}]}"#,
            false,
        );
        assert_eq!(todo[0].event_type, "todo");
        assert_eq!(
            todo[0].input.as_ref().unwrap()["todos"][0]["text"],
            "Inspect"
        );
    }

    #[test]
    fn normalizes_claude_tool_block_start() {
        let events = normalize_runtime_line(
            "claude",
            r#"{"type":"content_block_start","content_block":{"type":"tool_use","id":"call-9","name":"Read","input":{}}}"#,
            false,
        );
        assert_eq!(events[0].event_type, "tool_use");
        assert_eq!(events[0].tool.as_deref(), Some("Read"));
        assert_eq!(events[0].call_id.as_deref(), Some("call-9"));
    }

    #[test]
    fn merges_streaming_tool_json_into_one_call() {
        let start = timeline_item(
            1,
            tool_use_event(&serde_json::json!({
                "id": "call-9",
                "name": "Read",
                "input": {}
            })),
        );
        let delta = timeline_item(
            2,
            NormalizedEvent {
                event_type: "tool_use",
                call_id: None,
                tool: None,
                content: Some(r#"{"path":"ChatPanel.vue","offset":20,"limit":11}"#.into()),
                input: None,
                output: None,
                replaces_final_text: false,
                parent_call_id: None,
                status: None,
                output_json: None,
            },
        );
        assert!(should_merge_timeline(
            &start,
            &NormalizedEvent {
                event_type: "tool_use",
                call_id: None,
                tool: None,
                content: Some(r#"{"path":"ChatPanel.vue"}"#.into()),
                input: None,
                output: None,
                replaces_final_text: false,
                parent_call_id: None,
                status: None,
                output_json: None,
            }
        ));
        let merged = merge_timeline_item(&start, delta);
        assert_eq!(merged.tool.as_deref(), Some("Read"));
        assert_eq!(merged.input.as_ref().unwrap()["path"], "ChatPanel.vue");
        assert_eq!(merged.input.as_ref().unwrap()["offset"], 20);
    }

    #[test]
    fn encodes_claude_prompt_as_stream_json_input() {
        let payload = runtime_stdin_payload("claude", "hello \"world\"");
        let value: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(value["type"], "user");
        assert_eq!(value["message"]["content"][0]["text"], "hello \"world\"");
        assert!(payload.ends_with(b"\n"));
    }

    #[test]
    fn codex_mcp_calls_keep_server_and_raw_result() {
        let started = super::normalize_codex(&serde_json::json!({
            "type": "item.started",
            "item": { "type": "mcp_tool_call", "id": "m1", "server": "charts", "tool": "draw", "arguments": { "n": 1 } }
        }));
        assert_eq!(started[0].tool.as_deref(), Some("mcp__charts__draw"));
        let done = super::normalize_codex(&serde_json::json!({
            "type": "item.completed",
            "item": {
                "type": "mcp_tool_call", "id": "m1", "server": "charts", "tool": "draw",
                "result": { "content": [{ "type": "text", "text": "ok" }], "structured_content": { "points": [1, 2] } }
            }
        }));
        assert_eq!(done[0].tool.as_deref(), Some("mcp__charts__draw"));
        let raw = done[0].output_json.as_ref().unwrap();
        assert_eq!(raw["structuredContent"]["points"][1], 2);
        assert_eq!(raw["content"][0]["text"], "ok");
        // claude 的 tool_result 块：content 数组原样保留
        let claude = super::mcp_result_json(&serde_json::json!({
            "type": "tool_result", "tool_use_id": "t1", "is_error": true,
            "content": [{ "type": "text", "text": "boom" }]
        }))
        .unwrap();
        assert_eq!(claude["isError"], true);
        // 纯文本结果不存
        assert!(super::mcp_result_json(
            &serde_json::json!({ "tool_use_id": "t2", "content": "plain" })
        )
        .is_none());
    }

    #[test]
    fn normalizes_cursor_codex_and_qwen_fixtures() {
        let cursor = normalize_runtime_line(
            "cursor",
            r#"{"type":"tool_call","id":"c1","name":"Shell","input":{"command":"pwd"}}"#,
            false,
        );
        assert_eq!(cursor[0].event_type, "tool_use");
        let nested = normalize_runtime_line(
            "cursor",
            r#"{"type":"tool_call","subtype":"started","call_id":"call-1\nfc_9","tool_call":{"readToolCall":{"args":{"path":"ChatPanel.vue"}}}}"#,
            false,
        );
        assert_eq!(nested[0].event_type, "tool_use");
        assert_eq!(nested[0].tool.as_deref(), Some("Read"));
        assert_eq!(nested[0].call_id.as_deref(), Some("call-1"));
        assert_eq!(nested[0].input.as_ref().unwrap()["path"], "ChatPanel.vue");
        let edited = normalize_runtime_line(
            "cursor",
            r#"{"type":"tool_call","subtype":"completed","call_id":"call-2","tool_call":{"editToolCall":{"args":{"path":"gz-commit.config.js"},"result":{"success":{"diffString":"- messagePrefix: '[git gz] '\n+ messagePrefix: '[git-gz] '"}}}}}"#,
            false,
        );
        assert_eq!(edited[0].event_type, "tool_result");
        assert_eq!(edited[0].tool.as_deref(), Some("Edit"));
        assert!(edited[0]
            .output
            .as_deref()
            .unwrap_or_default()
            .contains("diffString"));
        let codex = normalize_runtime_line(
            "codex",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}"#,
            false,
        );
        assert_eq!(codex[0].content.as_deref(), Some("ok"));
        assert!(codex[0].replaces_final_text);
        assert!(
            normalize_runtime_line("codex", "Reading additional input from stdin...", false,)
                .is_empty()
        );
        let command = normalize_runtime_line(
            "codex",
            r#"{"type":"item.started","item":{"id":"item_3","item_type":"command_execution","command":"bash -lc ls","aggregated_output":"","status":"in_progress"}}"#,
            false,
        );
        assert_eq!(command[0].event_type, "tool_use");
        assert_eq!(command[0].tool.as_deref(), Some("bash"));
        assert_eq!(command[0].input.as_ref().unwrap()["command"], "bash -lc ls");
        let finished = normalize_runtime_line(
            "codex",
            r#"{"type":"item.completed","item":{"id":"item_3","item_type":"command_execution","command":"bash -lc ls","aggregated_output":"src\n","exit_code":0,"status":"completed"}}"#,
            false,
        );
        assert_eq!(finished[0].event_type, "tool_result");
        assert_eq!(finished[0].call_id.as_deref(), Some("item_3"));
        assert_eq!(
            finished[0].input.as_ref().unwrap()["command"],
            "bash -lc ls"
        );
        assert!(finished[0]
            .output
            .as_deref()
            .unwrap_or_default()
            .contains("src"));
        let qwen = normalize_runtime_line(
            "qwen",
            r#"{"type":"tool_result","call_id":"q1","output":"saved"}"#,
            false,
        );
        assert_eq!(qwen[0].event_type, "tool_result");
        assert_eq!(qwen[0].call_id.as_deref(), Some("q1"));
    }

    #[test]
    fn raw_json_does_not_become_user_text() {
        assert!(normalize_runtime_line(
            "claude",
            r#"{"type":"user","message":{"content":[{"type":"text","text":"private prompt"}]}}"#,
            false,
        )
        .is_empty());
        assert!(
            normalize_runtime_line("cursor", r#"{"type":"result","result":"done"}"#, false,)
                .is_empty()
        );
    }

    #[test]
    fn normalizes_copilot_and_opencode_events() {
        let copilot = normalize_runtime_line(
            "copilot",
            r#"{"type":"assistant.message","data":{"content":"done","toolRequests":[{"toolCallId":"t1","name":"shell","arguments":{"command":"ls"}}]}}"#,
            false,
        );
        assert_eq!(copilot[0].event_type, "text");
        assert_eq!(copilot[0].content.as_deref(), Some("done"));
        assert_eq!(copilot[1].event_type, "tool_use");
        assert_eq!(copilot[1].tool.as_deref(), Some("shell"));
        let opencode = normalize_runtime_line(
            "opencode",
            r#"{"type":"text","sessionID":"ses-1","part":{"text":"hello"}}"#,
            false,
        );
        assert_eq!(opencode[0].content.as_deref(), Some("hello"));
        assert_eq!(
            crate::conversation::id_from_line(
                r#"{"type":"text","sessionID":"ses-1","part":{"text":"hello"}}"#
            )
            .as_deref(),
            Some("ses-1")
        );
    }

    #[test]
    fn omits_oversized_edit_diff_string_instead_of_breaking_json() {
        let huge_diff = format!(
            "--- a/zh-HK.json\n+++ b/zh-HK.json\n@@ -1,1 +1,2 @@\n {}\n",
            "x".repeat(40_000)
        );
        let result = serde_json::json!({
            "success": {
                "path": "/tmp/zh-HK.json",
                "linesAdded": 1,
                "linesRemoved": 0,
                "diffString": huge_diff,
            }
        });
        let text = tool_result_output_text(&result);
        let parsed: Value = serde_json::from_str(&text).expect("output must stay valid JSON");
        assert_eq!(parsed["success"]["path"], "/tmp/zh-HK.json");
        assert_eq!(parsed["success"]["linesAdded"], 1);
        assert_eq!(parsed["success"]["diffString"], DIFF_OMITTED);
        assert!(!text.contains("…（内容已截断）"));
    }

    #[test]
    fn redacts_and_truncates_provider_data() {
        assert_eq!(
            truncate_and_redact("Authorization: Bearer abcdefgh12345678\nsafe", 100),
            "Authorization: Bearer [已隐藏敏感信息]\nsafe"
        );
        let mut value = serde_json::json!({"input": {"api_key": "secret", "path": "ok"}});
        sanitize_value(&mut value);
        assert_eq!(value["input"]["api_key"], "[已隐藏敏感信息]");
        assert_eq!(value["input"]["path"], "ok");
        assert_eq!(truncate_and_redact("abcdef", 3), "abc\n…（内容已截断）");
        assert_eq!(truncate_and_redact("末尾换行\n", 100), "末尾换行\n");
    }

    #[test]
    fn redacts_only_secret_shapes() {
        let prose = "如何设置 token= 参数？password 字段要加密";
        assert_eq!(truncate_and_redact(prose, 1000), prose);
        assert_eq!(
            truncate_and_redact("key sk-abcdefghijklmnopqrstuv end", 1000),
            "key [已隐藏敏感信息] end"
        );
        assert_eq!(
            truncate_and_redact("url?token=abc123&x=1", 1000),
            "url?token=[已隐藏敏感信息]&x=1"
        );
        assert_eq!(
            truncate_and_redact(r#"{"api_key": "abc", "path": "a"}"#, 1000),
            r#"{"api_key": "[已隐藏敏感信息]", "path": "a"}"#
        );
        assert_eq!(
            truncate_and_redact(
                "a\n-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----\nb",
                1000
            ),
            "a\n[已隐藏敏感信息]\nb"
        );
        assert_eq!(
            truncate_and_redact("ghp_abcdefghijklmnopqrstuvwxyz", 1000),
            "[已隐藏敏感信息]"
        );
    }

    #[test]
    fn sanitize_keeps_token_counters() {
        let mut value = serde_json::json!({
            "max_tokens": 1024,
            "token_count": 3,
            "access_token": "abc",
            "X-Api-Key": "abc",
        });
        sanitize_value(&mut value);
        assert_eq!(value["max_tokens"], 1024);
        assert_eq!(value["token_count"], 3);
        assert_eq!(value["access_token"], "[已隐藏敏感信息]");
        assert_eq!(value["X-Api-Key"], "[已隐藏敏感信息]");
    }

    #[test]
    fn push_tail_keeps_last_bytes_on_char_boundary() {
        let output = std::sync::Mutex::new(String::new());
        push_tail(&output, "第一行", 8);
        push_tail(&output, "第二行", 8);
        let text = output.lock().unwrap().clone();
        assert!(text.len() <= 8);
        assert!(text.ends_with("二行"));
    }

    #[test]
    fn text_after_a_tool_replaces_the_progress_sentence() {
        let mut after_tools = false;
        let mut progress = text_event("我先看这张会话。", false);
        mark_text_after_tools(&mut progress, &mut after_tools);
        assert!(!progress.replaces_final_text);

        let mut tool = tool_use_event(&serde_json::json!({"id":"c1","name":"Read"}));
        mark_text_after_tools(&mut tool, &mut after_tools);

        let mut answer = text_event("结论在这里。", false);
        mark_text_after_tools(&mut answer, &mut after_tools);
        assert!(answer.replaces_final_text);

        let mut more = text_event("后半句。", false);
        mark_text_after_tools(&mut more, &mut after_tools);
        assert!(!more.replaces_final_text);
        assert!(should_merge_timeline(&timeline_item(2, answer), &more));
    }

    #[test]
    fn complete_assistant_messages_do_not_merge() {
        let previous = timeline_item(1, text_event("先查看扫描实现", true));
        assert!(!should_merge_timeline(
            &previous,
            &text_event("开始实现", true)
        ));
        assert!(should_merge_timeline(
            &previous,
            &text_event("，再补 PWA", false)
        ));
    }

    #[test]
    fn closing_text_is_not_saved_when_session_reply_already_said_it() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute(
            "INSERT INTO chat_sessions
             (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('s', 'c', 'agent', 'a', 't', 't')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages
             (id, session_id, role, content, run_id, agent_id, audience_type, message_kind, created_at)
             VALUES ('reply', 's', 'assistant', '**灰度未填。** 当天总单只有生产行', 'run-1', 'a', 'agent', 'message', 't')",
            [],
        )
        .unwrap();
        let run = super::QueuedRun {
            id: "run-1".into(),
            session_id: "s".into(),
            turn_id: None,
            agent_id: "a".into(),
            runtime_id: "cursor".into(),
            assignment: String::new(),
            instructions: String::new(),
            model: String::new(),
            user_message_id: None,
            agent_name: "CMDB".into(),
            system_key: None,
            mode: crate::models::RunMode::Agent,
        };
        super::save_terminal_message(
            &db,
            &run,
            "completed",
            "**灰度未填。** 这两服务没有灰度",
            None,
            None,
            "t2",
        );
        let kept: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE id='run:run-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kept, 0);

        super::save_terminal_message(
            &db,
            &run,
            "completed",
            "另外发现后端分支还没合",
            None,
            None,
            "t3",
        );
        let extra: String = db
            .query_row(
                "SELECT content FROM messages WHERE id='run:run-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(extra.contains("后端分支"));
    }
}

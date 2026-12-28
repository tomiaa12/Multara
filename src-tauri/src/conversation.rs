use std::{fs, path::Path};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::database::AppState;

pub const CONTINUE_ASSIGNMENT: &str =
    "上一次运行中断了。从停下的地方继续完成原来的任务，不要重头再做一遍。";

const HISTORY_CHAR_LIMIT: usize = 60_000;
const ENTRY_CHAR_LIMIT: usize = 8_000;
const MAX_CONVERSATION_ID_LEN: usize = 128;

pub fn resumes_via_cli(runtime_id: &str) -> bool {
    matches!(
        runtime_id,
        "cursor"
            | "claude"
            | "copilot"
            | "opencode"
            | "qwen"
            | "codebuddy"
            | "codearts"
            | "deveco"
            | "antigravity"
    ) || crate::runtime::protocol_driver(runtime_id).is_some()
        || (runtime_id == "codex" && crate::warm_pool::eligible(runtime_id, true))
}

/// CLI 回报的会话 id 会拼进 transcripts 路径、也会作为 `--resume` 参数传回去，只接受安全字符。
fn is_safe_conversation_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CONVERSATION_ID_LEN
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn id_from_line(line: &str) -> Option<String> {
    id_from_value(&serde_json::from_str(line).ok()?)
}

pub fn id_from_value(value: &Value) -> Option<String> {
    ["session_id", "sessionId", "sessionID"]
        .iter()
        .find_map(|key| {
            value
                .get(*key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| is_safe_conversation_id(id))
                .map(str::to_string)
        })
}

pub fn apply_resume(
    mut args: Vec<String>,
    runtime_id: &str,
    conversation_id: Option<&str>,
) -> Vec<String> {
    let Some(id) = conversation_id
        .map(str::trim)
        .filter(|id| is_safe_conversation_id(id))
    else {
        return args;
    };
    match runtime_id {
        "opencode" | "codearts" | "deveco" => {
            args.push("--session".into());
            args.push(id.into());
        }
        "antigravity" => {
            args.push("--conversation".into());
            args.push(id.into());
        }
        "cursor" | "copilot" | "qwen" | "codebuddy" => {
            args.push("--resume".into());
            args.push(id.into());
        }
        // Claude 和 Codex 只在当前进程中复用上下文。
        _ => {}
    }
    args
}

pub fn build_prompt(
    brief: &str,
    history: &str,
    assignment: &str,
    resume_id: Option<&str>,
    runtime_id: &str,
) -> String {
    if resume_id.is_some() && resumes_via_cli(runtime_id) {
        if history.is_empty() {
            return assignment.to_string();
        }
        return format!("{history}{}{assignment}", tr!("用户任务："));
    }
    format!(
        "{brief}\n\n{}\n{history}{}{assignment}",
        tr!("--- 以下为本轮 ---"),
        tr!("用户任务：")
    )
}

pub fn load_id(
    db: &Connection,
    session_id: &str,
    agent_id: &str,
    runtime_id: &str,
) -> Result<Option<String>, String> {
    db.query_row(
        "SELECT conversation_id FROM session_runtime_chats
         WHERE session_id=?1 AND agent_id=?2 AND runtime_id=?3",
        params![
            session_id,
            agent_id,
            crate::cli_history::storage_key(runtime_id)
        ],
        |row| row.get(0),
    )
    .optional()
    .map_err(|error| error.to_string())
}

pub fn save_id(
    db: &Connection,
    session_id: &str,
    agent_id: &str,
    runtime_id: &str,
    conversation_id: &str,
) -> Result<(), String> {
    if session_id.starts_with("automation-run:") || session_id == "commit-message" {
        return Ok(());
    }
    let id = conversation_id.trim();
    if id.is_empty() {
        return Ok(());
    }
    db.execute(
        "INSERT INTO session_runtime_chats
         (session_id, agent_id, runtime_id, conversation_id, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(session_id, agent_id, runtime_id) DO UPDATE SET
           conversation_id=excluded.conversation_id,
           updated_at=excluded.updated_at",
        params![
            session_id,
            agent_id,
            crate::cli_history::storage_key(runtime_id),
            id,
            chrono::Utc::now().to_rfc3339()
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn clear_session(db: &Connection, session_id: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM session_runtime_chats WHERE session_id=?1",
        [session_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn conversation_ids(db: &Connection, session_id: &str) -> Result<Vec<String>, String> {
    let mut statement = db
        .prepare("SELECT conversation_id FROM session_runtime_chats WHERE session_id=?1")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([session_id], |row| row.get(0))
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    Ok(rows)
}

pub fn mark_rollback_reask(db: &Connection, session_id: &str) -> Result<(), String> {
    db.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [rollback_key(session_id)],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn take_rollback_note(db: &Connection, session_id: &str) -> Result<Option<String>, String> {
    let key = rollback_key(session_id);
    let found: Option<String> = db
        .query_row(
            "SELECT value FROM app_settings WHERE key=?1",
            [&key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    if found.is_none() {
        return Ok(None);
    }
    db.execute("DELETE FROM app_settings WHERE key=?1", [&key])
        .map_err(|error| error.to_string())?;
    Ok(Some(tr!(
        "回退说明：用户刚刚确认把工作区文件恢复到这条提问之前。那些改动是有意丢弃的。\
         不要从 agent-transcripts、旧对话、git 历史或其他日志里把它们找回来再套用。\
         只根据当前工作区文件和本轮任务重新实现。"
    )))
}

pub fn cursor_project_slug(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    let without_root = trimmed.trim_start_matches(['/', '\\']);
    without_root
        .chars()
        .filter(|c| *c != '.')
        .map(|c| if c == '/' || c == '\\' { '-' } else { c })
        .collect()
}

pub fn clear_runtime_transcripts(
    home: &Path,
    work_paths: &[String],
    source_paths: &[String],
    conversation_ids: &[String],
) -> usize {
    let mut removed = 0usize;
    for path in work_paths {
        if !is_multara_worktree(path) {
            continue;
        }
        let transcripts = cursor_project_dir(home, path).join("agent-transcripts");
        if transcripts.is_dir() && fs::remove_dir_all(&transcripts).is_ok() {
            removed += 1;
        }
    }
    let ids: Vec<&str> = conversation_ids
        .iter()
        .map(|id| id.trim())
        .filter(|id| is_safe_conversation_id(id))
        .collect();
    if ids.is_empty() {
        return removed;
    }
    for path in source_paths.iter().chain(work_paths.iter()) {
        if is_multara_worktree(path) {
            continue;
        }
        let transcripts = cursor_project_dir(home, path).join("agent-transcripts");
        for id in &ids {
            let dir = transcripts.join(id);
            if dir.is_dir()
                && is_strictly_inside(&dir, &transcripts)
                && fs::remove_dir_all(&dir).is_ok()
            {
                removed += 1;
            }
        }
    }
    removed
}

/// 解析符号链接后 `dir` 仍在 `root` 之下（且不是 `root` 本身）。
fn is_strictly_inside(dir: &Path, root: &Path) -> bool {
    match (dir.canonicalize(), root.canonicalize()) {
        (Ok(dir), Ok(root)) => dir != root && dir.starts_with(&root),
        _ => false,
    }
}

fn rollback_key(session_id: &str) -> String {
    format!("reask_rollback:{session_id}")
}

fn is_multara_worktree(path: &str) -> bool {
    let mut parts = Path::new(path).components();
    while let Some(part) = parts.next() {
        if part.as_os_str() == ".multara"
            && parts
                .clone()
                .next()
                .is_some_and(|next| next.as_os_str() == "workspaces")
        {
            return true;
        }
    }
    false
}

fn cursor_project_dir(home: &Path, path: &str) -> std::path::PathBuf {
    home.join(".cursor")
        .join("projects")
        .join(cursor_project_slug(path))
}

pub fn persist_id(
    app: &AppHandle,
    session_id: &str,
    agent_id: &str,
    runtime_id: &str,
    conversation_id: &str,
) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Ok(db) = state.lock_db() else {
        return;
    };
    let _ = save_id(&db, session_id, agent_id, runtime_id, conversation_id);
}

pub fn prepare(
    app: &AppHandle,
    session_id: &str,
    agent_id: &str,
    runtime_id: &str,
    provider: &str,
    run_id: &str,
) -> Result<(Option<String>, String), String> {
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    let mut resume_id = load_id(&db, session_id, agent_id, runtime_id)?;
    let rollback_note = take_rollback_note(&db, session_id)?;
    if rollback_note.is_some() || crate::cli_history::ephemeral(provider) {
        resume_id = None;
    }
    let mut history = if resume_id.is_some() && resumes_via_cli(provider) {
        missed_block_for(&db, session_id, agent_id, Some(run_id))?
    } else {
        history_block_for(&db, session_id, Some(run_id))?
    };
    if let Some(note) = rollback_note {
        if !history.is_empty() && !history.ends_with('\n') {
            history.push('\n');
        }
        history.push_str(&note);
        history.push_str("\n\n");
    }
    Ok((resume_id, history))
}

/// 从最新一条往回取（不含本轮的用户消息），超出预算就停，不把整个会话都读出来。
/// `since` 给定时只取它之后的消息。
fn history_entries(
    db: &Connection,
    session_id: &str,
    since: Option<&str>,
    run_id: Option<&str>,
) -> Result<Vec<String>, String> {
    let cli_run: Option<String> = match run_id {
        Some(id) => db
            .query_row(
                "SELECT r.id FROM agent_runs r
                 WHERE r.id=?1 AND EXISTS(
                   SELECT 1 FROM cli_session_messages c WHERE c.session_id=?2)",
                params![id, session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?,
        None => None,
    };
    let mut statement = db
        .prepare(
            "SELECT m.role, m.content,
                    CASE WHEN m.role = 'assistant' OR COALESCE(m.audience_type, 'user') = 'agent'
                         THEN a.name END,
                    CASE WHEN m.source_type='cli' AND json_valid(m.source_meta_json)
                         THEN json_extract(m.source_meta_json, '$.senderName') END
             FROM messages m LEFT JOIN agents a ON a.id = m.agent_id
             WHERE m.session_id=?1
               AND m.role IN ('user', 'assistant')
               AND COALESCE(m.message_kind, 'message') IN ('message', 'channel_outbound')
               AND (?2 IS NULL OR m.created_at > ?2
                    OR (?3 IS NOT NULL AND EXISTS (
                      SELECT 1 FROM cli_session_messages c
                      JOIN agent_runs previous ON previous.id=c.run_id
                      JOIN agent_runs current ON current.id=?3
                      WHERE c.message_id=m.id
                        AND previous.started_at > ?2
                        AND previous.id != COALESCE(current.root_run_id, current.id))))
               AND (
                 (?3 IS NULL AND m.id != COALESCE((
                   SELECT id FROM messages
                   WHERE session_id=?1 AND role='user'
                   ORDER BY created_at DESC, rowid DESC
                   LIMIT 1
                 ), ''))
                 OR (?3 IS NOT NULL AND NOT EXISTS (
                   SELECT 1 FROM agent_runs current
                   JOIN agent_runs root ON root.id=COALESCE(current.root_run_id, current.id)
                   JOIN agent_runs other ON other.session_id=current.session_id
                   JOIN agent_turns t ON t.id=other.turn_id
                   WHERE current.id=?3 AND t.user_message_id=m.id
                     AND (
                       COALESCE((SELECT parent_root.rowid FROM agent_runs parent_root
                                 WHERE parent_root.id=other.root_run_id), other.rowid) > root.rowid
                       OR (other.id=current.id)
                       OR EXISTS (
                         SELECT 1 FROM cli_session_messages c
                         WHERE c.run_id=other.id AND other.started_at IS NULL
                           AND other.status IN ('queued','stopped','cancelled'))
                     )
                 ))
               )
             ORDER BY m.created_at DESC, m.rowid DESC",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params![session_id, since, cli_run], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|error| error.to_string())?;
    let mut selected = Vec::new();
    let mut used = 0usize;
    for row in rows {
        let (role, content, speaker, sender) = row.map_err(|error| error.to_string())?;
        let text = clip(&content, ENTRY_CHAR_LIMIT);
        if text.is_empty() {
            continue;
        }
        let label = if let Some(name) = speaker.filter(|name| !name.trim().is_empty()) {
            format!("{name}：")
        } else if role == "assistant" {
            tr!("助手：").to_string()
        } else if let Some(name) = sender.filter(|name| !name.trim().is_empty()) {
            format!("{name}：")
        } else {
            tr!("用户：").to_string()
        };
        let entry = format!("{label}\n{text}");
        let size = entry.chars().count();
        if used + size > HISTORY_CHAR_LIMIT && !selected.is_empty() {
            break;
        }
        used += size;
        selected.push(entry);
    }
    selected.reverse();
    Ok(selected)
}

/// 续接 CLI 会话时运行时只记得自己参与过的轮次。把它上次回复之后、别人在这个会话里的问答补给它，
/// 否则用户 @ 过别的智能体之后再回来，它对中间发生的事一无所知。
#[cfg(test)]
pub fn missed_block(db: &Connection, session_id: &str, agent_id: &str) -> Result<String, String> {
    missed_block_for(db, session_id, agent_id, None)
}

pub fn missed_block_for(
    db: &Connection,
    session_id: &str,
    agent_id: &str,
    run_id: Option<&str>,
) -> Result<String, String> {
    let last_reply: Option<String> = db
        .query_row(
            "SELECT MAX(created_at) FROM messages
             WHERE session_id=?1 AND role='assistant' AND agent_id=?2",
            params![session_id, agent_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let Some(last_reply) = last_reply else {
        return history_block_for(db, session_id, run_id);
    };
    let entries = history_entries(db, session_id, Some(&last_reply), run_id)?;
    if entries.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "{}\n{}\n\n",
        tr!("你上次回复之后，这个会话里还有以下对话（你没有参与）："),
        entries.join("\n\n")
    ))
}

#[cfg(test)]
pub fn history_block(db: &Connection, session_id: &str) -> Result<String, String> {
    history_block_for(db, session_id, None)
}

pub(crate) fn history_block_for(
    db: &Connection,
    session_id: &str,
    run_id: Option<&str>,
) -> Result<String, String> {
    let selected = history_entries(db, session_id, None, run_id)?;
    let compact: Option<String> = db
        .query_row(
            "SELECT compact_summary FROM chat_sessions WHERE id=?1",
            [session_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .flatten()
        .filter(|value| !value.trim().is_empty());
    if selected.is_empty() {
        return Ok(compact
            .map(|summary| format!("{}\n{}\n\n", tr!("对话摘要："), summary.trim()))
            .unwrap_or_default());
    }
    let history = format!("{}\n{}\n\n", tr!("对话历史："), selected.join("\n\n"));
    Ok(match compact {
        Some(summary) => format!("{}\n{}\n\n{history}", tr!("对话摘要："), summary.trim()),
        None => history,
    })
}

fn clip(value: &str, max_chars: usize) -> String {
    let trimmed = value.trim();
    match trimmed.char_indices().nth(max_chars) {
        Some((index, _)) => format!("{}…", &trimmed[..index]),
        None => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{
        apply_resume, build_prompt, clear_runtime_transcripts, clear_session, cursor_project_slug,
        history_block, id_from_line, load_id, mark_rollback_reask, missed_block, save_id,
        take_rollback_note,
    };

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute(
            "INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('sess', '测试', 'agent', 'agent-1', 't0', 't0')",
            [],
        )
        .unwrap();
        db
    }

    #[test]
    fn reads_cursor_session_id_from_system_init() {
        assert_eq!(
            id_from_line(
                r#"{"type":"system","subtype":"init","session_id":"chat-abc","cwd":"/tmp"}"#
            )
            .as_deref(),
            Some("chat-abc")
        );
        assert_eq!(id_from_line(r#"{"type":"assistant","text":"hi"}"#), None);
    }

    #[test]
    fn rejects_unsafe_session_ids() {
        for bad in ["../../etc", "/abs/path", "-rf", "a b", "a/b", "a.b"] {
            let line = serde_json::json!({ "session_id": bad }).to_string();
            assert_eq!(id_from_line(&line), None, "{bad}");
        }
        let long = "a".repeat(200);
        let line = serde_json::json!({ "session_id": long }).to_string();
        assert_eq!(id_from_line(&line), None);
        assert_eq!(
            id_from_line(r#"{"sessionID":"ses_1-A"}"#).as_deref(),
            Some("ses_1-A")
        );
        assert_eq!(
            apply_resume(vec!["-p".into()], "claude", Some("--evil")),
            ["-p"]
        );
    }

    #[test]
    fn transcript_cleanup_ignores_unsafe_ids() {
        let home = tempfile::tempdir().unwrap();
        let source = "/Users/tomiaa/Documents/github/client";
        let project = home
            .path()
            .join(".cursor/projects")
            .join(cursor_project_slug(source));
        std::fs::create_dir_all(project.join("agent-transcripts")).unwrap();
        std::fs::create_dir_all(project.join("keep")).unwrap();
        let removed = clear_runtime_transcripts(
            home.path(),
            &[],
            &[source.to_string()],
            &["../keep".to_string(), "..".to_string()],
        );
        assert_eq!(removed, 0);
        assert!(project.join("keep").exists());
        assert!(project.join("agent-transcripts").exists());
    }

    #[test]
    fn history_keeps_newest_messages_within_budget() {
        let db = db();
        let big = "旧".repeat(super::ENTRY_CHAR_LIMIT);
        for index in 0..10 {
            db.execute(
                "INSERT INTO messages (id, session_id, role, content, created_at)
                 VALUES (?1, 'sess', 'assistant', ?2, ?3)",
                rusqlite::params![
                    format!("a{index}"),
                    format!("{index}{big}"),
                    format!("t{index}")
                ],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES ('u-last', 'sess', 'user', '最新提问', 't9z')",
            [],
        )
        .unwrap();
        let history = history_block(&db, "sess").unwrap();
        assert!(history.contains("9旧"));
        assert!(!history.contains("0旧"));
        assert!(history.chars().count() <= super::HISTORY_CHAR_LIMIT + 100);
        assert!(history.find("8旧").unwrap() < history.find("9旧").unwrap());
    }

    #[test]
    fn resume_flag_only_for_cursor_and_claude() {
        assert_eq!(
            apply_resume(vec!["-p".into(), "--yolo".into()], "cursor", Some("chat-1")),
            ["-p", "--yolo", "--resume", "chat-1"]
        );
        assert_eq!(
            apply_resume(vec!["-p".into()], "claude", Some("sess-9")),
            ["-p"]
        );
        assert_eq!(
            apply_resume(vec!["exec".into()], "codex", Some("chat-1")),
            ["exec"]
        );
        assert_eq!(
            apply_resume(vec!["--yolo".into()], "qwen", Some("q-1")),
            ["--yolo", "--resume", "q-1"]
        );
        assert_eq!(
            apply_resume(vec!["run".into()], "codearts", Some("ca-1")),
            ["run", "--session", "ca-1"]
        );
        assert_eq!(
            apply_resume(vec!["run".into()], "opencode", Some("ses-1")),
            ["run", "--session", "ses-1"]
        );
        assert_eq!(
            apply_resume(vec!["-p".into()], "copilot", Some("cp-1")),
            ["-p", "--resume", "cp-1"]
        );
        assert_eq!(apply_resume(vec!["-p".into()], "cursor", None), ["-p"]);
    }

    #[test]
    fn resume_sends_only_the_new_user_turn() {
        let prompt = build_prompt(
            "你是助手\n\n工作区：/repo\n\n无 Skills",
            "",
            "帮我修复",
            Some("chat-1"),
            "cursor",
        );
        assert_eq!(prompt, "帮我修复");
    }

    #[test]
    fn resume_prepends_turns_the_agent_missed_without_the_brief() {
        let prompt = build_prompt(
            "你是助手\n\n工作区：/repo\n\n无 Skills",
            "你上次回复之后，这个会话里还有以下对话（你没有参与）：\n智能体1：\n改好了\n\n",
            "继续",
            Some("chat-1"),
            "cursor",
        );
        assert!(!prompt.contains("你是助手"));
        assert!(prompt.contains("智能体1：\n改好了"));
        assert!(prompt.ends_with("用户任务：继续"));
    }

    #[test]
    fn missed_block_keeps_only_other_turns_after_the_agents_last_reply() {
        let db = db();
        db.execute_batch(
            "INSERT INTO agents (id, name, avatar, description, instructions, runtime_id)
             VALUES ('miku', 'Miku', 'M', '', '', 'cursor'), ('a1', '智能体1', 'M', '', '', 'cursor');",
        )
        .unwrap();
        db.execute_batch(
            "INSERT INTO messages (id, session_id, role, content, agent_id, created_at) VALUES
               ('u1', 'sess', 'user', '你好', NULL, 't1'),
               ('m1', 'sess', 'assistant', 'Miku 在', 'miku', 't2'),
               ('u2', 'sess', 'user', '[实体引用] agent a1 智能体1\n\n帮我改按钮', NULL, 't3'),
               ('r2', 'sess', 'assistant', '改好了', 'a1', 't4'),
               ('u3', 'sess', 'user', '再调一下颜色', NULL, 't5');",
        )
        .unwrap();
        let missed = missed_block(&db, "sess", "miku").unwrap();
        assert!(!missed.contains("Miku 在"));
        assert!(!missed.contains("你好"));
        assert!(missed.contains("帮我改按钮"));
        assert!(missed.contains("智能体1：\n改好了"));
        assert!(!missed.contains("再调一下颜色"));

        assert_eq!(missed_block(&db, "sess", "a1").unwrap(), "");
    }

    #[test]
    fn history_labels_assistant_replies_with_the_agent_name() {
        let db = db();
        db.execute_batch(
            "INSERT INTO agents (id, name, avatar, description, instructions, runtime_id)
             VALUES ('a1', '智能体1', 'M', '', '', 'cursor');
             INSERT INTO messages (id, session_id, role, content, agent_id, created_at) VALUES
               ('u1', 'sess', 'user', '问题', NULL, 't1'),
               ('r1', 'sess', 'assistant', '回答', 'a1', 't2'),
               ('r0', 'sess', 'assistant', '旧回答', NULL, 't2a'),
               ('u2', 'sess', 'user', '追问', NULL, 't3');",
        )
        .unwrap();
        let history = history_block(&db, "sess").unwrap();
        assert!(history.contains("智能体1：\n回答"));
        assert!(history.contains("助手：\n旧回答"));
    }

    #[test]
    fn first_turn_keeps_wrapper_and_history() {
        let prompt = build_prompt(
            "你是助手\n\n工作区：/repo\n\n无 Skills",
            "对话历史：\n用户：为什么扫不到\n\n助手：只扫 Program Files\n\n",
            "帮我修复",
            None,
            "cursor",
        );
        assert!(prompt.contains("你是助手"));
        assert!(prompt.contains("为什么扫不到"));
        assert!(prompt.contains("只扫 Program Files"));
        assert!(prompt.contains("用户任务：帮我修复"));
    }

    #[test]
    fn history_skips_the_latest_user_message() {
        let db = db();
        db.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES ('u1', 'sess', 'user', '为什么扫不到商店应用', 't1'),
                    ('a1', 'sess', 'assistant', 'WindowsApps 被跳过了', 't2'),
                    ('u2', 'sess', 'user', '帮我修复', 't3')",
            [],
        )
        .unwrap();
        let history = history_block(&db, "sess").unwrap();
        assert!(history.contains("为什么扫不到商店应用"));
        assert!(history.contains("WindowsApps 被跳过了"));
        assert!(!history.contains("帮我修复"));
    }

    #[test]
    fn stores_and_clears_runtime_chat_ids() {
        let db = db();
        db.execute(
            "INSERT INTO session_runtime_chats VALUES ('sess','agent-1','cursor','native','old')",
            [],
        )
        .unwrap();
        assert_eq!(load_id(&db, "sess", "agent-1", "cursor").unwrap(), None);
        save_id(&db, "sess", "agent-1", "cursor", "chat-1").unwrap();
        assert_eq!(
            load_id(&db, "sess", "agent-1", "cursor")
                .unwrap()
                .as_deref(),
            Some("chat-1")
        );
        clear_session(&db, "sess").unwrap();
        assert_eq!(load_id(&db, "sess", "agent-1", "cursor").unwrap(), None);
    }

    #[test]
    fn rollback_note_is_one_shot() {
        let db = db();
        assert_eq!(take_rollback_note(&db, "sess").unwrap(), None);
        mark_rollback_reask(&db, "sess").unwrap();
        let note = take_rollback_note(&db, "sess").unwrap().unwrap();
        assert!(note.contains("有意丢弃"));
        assert!(note.contains("agent-transcripts"));
        assert_eq!(take_rollback_note(&db, "sess").unwrap(), None);
    }

    #[test]
    fn cursor_slug_matches_worktree_project_dir() {
        assert_eq!(
            cursor_project_slug(
                "/Users/tomiaa/.multara/workspaces/a5362779-9a24-4e0c-92fc-43e3536ca9e1/c9174a13-bed4-444e-adc7-f19ab0dbeb1e"
            ),
            "Users-tomiaa-multara-workspaces-a5362779-9a24-4e0c-92fc-43e3536ca9e1-c9174a13-bed4-444e-adc7-f19ab0dbeb1e"
        );
    }

    #[test]
    fn reask_clears_worktree_transcripts_and_only_known_source_chats() {
        let home = tempfile::tempdir().unwrap();
        let work = "/Users/tomiaa/.multara/workspaces/proj/ws";
        let source = "/Users/tomiaa/Documents/github/client";
        let work_slug = cursor_project_slug(work);
        let source_slug = cursor_project_slug(source);
        let work_transcripts = home
            .path()
            .join(".cursor/projects")
            .join(&work_slug)
            .join("agent-transcripts");
        let source_transcripts = home
            .path()
            .join(".cursor/projects")
            .join(&source_slug)
            .join("agent-transcripts");
        std::fs::create_dir_all(work_transcripts.join("old-chat")).unwrap();
        std::fs::write(work_transcripts.join("old-chat/old-chat.jsonl"), "{}").unwrap();
        std::fs::create_dir_all(
            home.path()
                .join(".cursor/projects")
                .join(&work_slug)
                .join("agent-tools"),
        )
        .unwrap();
        std::fs::create_dir_all(source_transcripts.join("chat-old")).unwrap();
        std::fs::create_dir_all(source_transcripts.join("other-chat")).unwrap();

        let removed = clear_runtime_transcripts(
            home.path(),
            &[work.to_string()],
            &[source.to_string()],
            &["chat-old".to_string()],
        );

        assert_eq!(removed, 2);
        assert!(!work_transcripts.exists());
        assert!(home
            .path()
            .join(".cursor/projects")
            .join(&work_slug)
            .join("agent-tools")
            .exists());
        assert!(!source_transcripts.join("chat-old").exists());
        assert!(source_transcripts.join("other-chat").exists());
    }
}

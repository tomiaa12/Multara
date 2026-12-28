use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    models::RunMode,
    ops::run::{self, Enqueue},
};

pub const MAX_DEPTH: i64 = 2;
pub const MAX_PER_BATCH: i64 = 8;
pub const MAX_RUNS_PER_ROOT: i64 = 30;
pub const DISCUSSION_DEFAULT_TURNS: i64 = 6;
pub const DISCUSSION_MAX_TURNS: i64 = 12;
const RESULTS_PLACEHOLDER: &str = "results";
const MAX_RESULTS_FAILURES: i64 = 2;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DelegationView {
    pub id: String,
    pub session_id: String,
    pub kind: String,
    pub from_agent_id: String,
    pub to_agent_id: Option<String>,
    pub brief: String,
    pub status: String,
    pub result: Option<String>,
    pub after_id: Option<String>,
    pub created_at: String,
    pub participants: Vec<String>,
    pub next_agent_id: Option<String>,
    pub transcript: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MentionInput {
    pub kind: String,
    pub id: String,
    #[serde(default = "default_mention_intent")]
    pub intent: String,
}

fn default_mention_intent() -> String {
    "auto".into()
}

#[derive(Debug, Default)]
pub struct FinishOutcome {
    pub session_id: String,
    pub queued: Vec<(String, String)>,
}

struct RunRow {
    id: String,
    session_id: String,
    turn_id: Option<String>,
    agent_id: String,
    status: String,
    mode: String,
    kind: String,
    delegation_id: Option<String>,
    root_run_id: Option<String>,
    batch_id: Option<String>,
    assignment: String,
}

struct DelegationRow {
    id: String,
    session_id: String,
    turn_id: Option<String>,
    root_run_id: String,
    batch_id: String,
    parent_id: Option<String>,
    kind: String,
    from_agent_id: String,
    to_agent_id: Option<String>,
    brief: String,
    after_id: Option<String>,
    status: String,
    result: Option<String>,
    #[allow(dead_code)]
    delivered_run_id: Option<String>,
    participants: Option<String>,
    max_turns: Option<i64>,
    turns_used: i64,
    next_agent_id: Option<String>,
}

pub fn owner_of(db: &Connection, session_id: &str) -> Result<Option<String>, String> {
    if session_id.starts_with(crate::workflow::WF_NODE_PREFIX)
        || session_id.starts_with(crate::workflow::WF_RUN_PREFIX)
    {
        return Ok(None);
    }
    if let Some(agent_id) = db
        .query_row(
            "SELECT agent_id FROM tasks WHERE session_id=?1",
            [session_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
    {
        return Ok(Some(agent_id));
    }
    let target: Option<(String, String)> = db
        .query_row(
            "SELECT target_type, target_id FROM chat_sessions WHERE id=?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    match target
        .as_ref()
        .map(|(kind, id)| (kind.as_str(), id.as_str()))
    {
        Some(("agent", id)) => Ok(Some(id.to_string())),
        Some(("squad", id)) => db
            .query_row(
                "SELECT leader_agent_id FROM squads WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string()),
        _ => Ok(None),
    }
}

pub fn is_lead(db: &Connection, session_id: &str, agent_id: &str) -> Result<bool, String> {
    Ok(owner_of(db, session_id)?.as_deref() == Some(agent_id))
}

pub fn delegate(
    db: &Connection,
    run_id: &str,
    target: &str,
    brief: &str,
    after: Option<&str>,
    now: &str,
) -> Result<DelegationView, String> {
    let brief: String = brief.trim().chars().take(8_000).collect();
    if brief.is_empty() {
        return Err(tr!("缺少 --brief。写清目标、范围和怎样算完成。"));
    }
    let run = load_run(db, run_id)?;
    ensure_run_open(&run)?;
    ensure_can_delegate(db, &run)?;
    let to_agent_id = resolve_target(db, target)?;
    if to_agent_id == run.agent_id {
        return Err(tr!("不能派给自己。换一个队友，或自己做完这轮。"));
    }
    if mentioned_as_reference(db, &run, &to_agent_id)? {
        return Err(tr!(
            "用户把这位标成了仅参考，不能派给他。需要他动手时，请用户改口或发新消息。"
        ));
    }
    reject_cycle(db, &run, &to_agent_id)?;
    let depth = delegation_depth(db, run.delegation_id.as_deref())? + 1;
    if depth > MAX_DEPTH {
        return Err(tr!(
            "派单最多 {max} 层。把结果写进本轮回答，交给派你的人。",
            max = MAX_DEPTH
        ));
    }
    let batch_id = run.batch_id.clone().unwrap_or_else(|| run.id.clone());
    let open_in_batch: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM delegations WHERE batch_id=?1",
            [&batch_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if open_in_batch >= MAX_PER_BATCH {
        return Err(tr!(
            "这一轮最多派 {max} 张单。先结束本轮，等结果回来再派。",
            max = MAX_PER_BATCH
        ));
    }
    let root_run_id = run.root_run_id.clone().unwrap_or_else(|| run.id.clone());
    let runs_for_root: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs WHERE root_run_id=?1",
            [&root_run_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if runs_for_root >= MAX_RUNS_PER_ROOT {
        return Err(tr!(
            "这条用户消息已经派出太多轮。先收口，等用户下一条消息再继续。",
        ));
    }
    let mut status = "queued".to_string();
    let mut after_result = None;
    if let Some(after_id) = after.map(str::trim).filter(|value| !value.is_empty()) {
        let prior = load_delegation(db, after_id)?;
        if prior.session_id != run.session_id {
            return Err(tr!("--after 必须是本会话里的单号。"));
        }
        match prior.status.as_str() {
            "done" => after_result = prior.result.clone(),
            "failed" | "cancelled" => {
                return Err(tr!(
                    "前置单 {id} 没有完成，不能接着派。先处理失败原因，或另派一张不依赖它的单。",
                    id = after_id
                ));
            }
            _ => status = "blocked".to_string(),
        }
    }
    let id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO delegations
         (id, session_id, turn_id, root_run_id, batch_id, parent_id, kind, from_agent_id, to_agent_id,
          brief, after_id, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'task', ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            run.session_id,
            run.turn_id,
            root_run_id,
            batch_id,
            run.delegation_id,
            run.agent_id,
            to_agent_id,
            brief,
            after,
            status,
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    insert_card_message(db, &run, &id, &to_agent_id, &brief, now)?;
    mark_mention_dispatched(db, &run, &to_agent_id)?;
    if status == "queued" {
        start_delegation_run(db, &id, after_result.as_deref(), now)?;
    }
    load_view(db, &id)
}

pub fn reference(
    db: &Connection,
    run_id: &str,
    agent: &str,
    reason: &str,
    now: &str,
) -> Result<(), String> {
    let run = load_run(db, run_id)?;
    ensure_run_open(&run)?;
    let agent_id = resolve_target(db, agent)?;
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(tr!("缺少 --reason。说明为什么这次只参考、不派给他。"));
    }
    db.execute(
        "UPDATE message_mentions SET outcome='referenced', reason=?1
         WHERE message_id IN (
           SELECT id FROM messages WHERE session_id=?3 AND role='user'
           ORDER BY created_at DESC LIMIT 8
         ) AND (
           (kind='agent' AND target_id=?2)
           OR (kind='squad' AND target_id IN (
             SELECT id FROM squads WHERE leader_agent_id=?2
           ))
         )",
        params![reason, agent_id, run.session_id],
    )
    .map_err(|error| error.to_string())?;
    let _ = now;
    Ok(())
}

pub fn note(db: &Connection, run_id: &str, text: &str, now: &str) -> Result<String, String> {
    let text: String = text.trim().chars().take(8_000).collect();
    if text.is_empty() {
        return Err(tr!("缺少 --text"));
    }
    let run = load_run(db, run_id)?;
    ensure_run_open(&run)?;
    let message_id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, run_id, agent_id, audience_type, audience_id,
          message_kind, created_at, source_meta_json)
         VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, ?6, 'agent', ?7, 'card_note', ?8, ?9)",
        params![
            message_id,
            run.session_id,
            run.turn_id,
            text,
            run.id,
            run.agent_id,
            run.agent_id,
            now,
            run.delegation_id
                .as_ref()
                .map(|id| serde_json::json!({ "delegationId": id }).to_string())
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(message_id)
}

pub fn discuss(
    db: &Connection,
    run_id: &str,
    with: &str,
    topic: &str,
    turns: Option<i64>,
    now: &str,
) -> Result<DelegationView, String> {
    let topic: String = topic.trim().chars().take(8_000).collect();
    if topic.is_empty() {
        return Err(tr!("缺少 --topic"));
    }
    let run = load_run(db, run_id)?;
    ensure_run_open(&run)?;
    ensure_can_delegate(db, &run)?;
    let mut participants = Vec::new();
    for token in with.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let id = resolve_target(db, token)?;
        if id == run.agent_id {
            return Err(tr!("讨论由你发起，你不用加入发言名单。"));
        }
        if !participants.contains(&id) {
            participants.push(id);
        }
    }
    if participants.len() < 2 {
        return Err(tr!("讨论至少要两位参与者。一问一答请用 delegate。"));
    }
    let max_turns = turns
        .unwrap_or(DISCUSSION_DEFAULT_TURNS)
        .clamp(1, DISCUSSION_MAX_TURNS);
    let batch_id = run.batch_id.clone().unwrap_or_else(|| run.id.clone());
    let root_run_id = run.root_run_id.clone().unwrap_or_else(|| run.id.clone());
    let id = Uuid::new_v4().to_string();
    let first = participants[0].clone();
    db.execute(
        "INSERT INTO delegations
         (id, session_id, turn_id, root_run_id, batch_id, parent_id, kind, from_agent_id, to_agent_id,
          brief, status, participants, max_turns, turns_used, next_agent_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'discussion', ?7, NULL, ?8, 'queued', ?9, ?10, 0, ?11, ?12)",
        params![
            id,
            run.session_id,
            run.turn_id,
            root_run_id,
            batch_id,
            run.delegation_id,
            run.agent_id,
            topic,
            serde_json::to_string(&participants).unwrap_or_else(|_| "[]".into()),
            max_turns,
            first,
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    insert_card_message(db, &run, &id, &first, &topic, now)?;
    start_discussion_turn(db, &id, &first, now)?;
    load_view(db, &id)
}

pub fn next_speaker(db: &Connection, run_id: &str, target: &str) -> Result<(), String> {
    let run = load_run(db, run_id)?;
    ensure_run_open(&run)?;
    let Some(delegation_id) = run.delegation_id.as_deref() else {
        return Err(tr!("只有讨论进行中才能指定下一位。"));
    };
    let discussion = load_delegation(db, delegation_id)?;
    if discussion.kind != "discussion" {
        return Err(tr!("当前这张单不是讨论。"));
    }
    let next = resolve_target(db, target)?;
    if next == run.agent_id {
        return Err(tr!("下一位不能是你自己。"));
    }
    let participants = parse_participants(discussion.participants.as_deref());
    if !participants.iter().any(|id| id == &next) {
        return Err(tr!("下一位必须是这次讨论的参与者。"));
    }
    db.execute(
        "UPDATE delegations SET next_agent_id=?1 WHERE id=?2",
        params![next, discussion.id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn cancel(db: &Connection, delegation_id: &str, now: &str) -> Result<FinishOutcome, String> {
    let row = load_delegation(db, delegation_id)?;
    cancel_tree(db, &row.id, now)?;
    let mut outcome = FinishOutcome {
        session_id: row.session_id.clone(),
        queued: Vec::new(),
    };
    settle(db, &row.batch_id, now, &mut outcome)?;
    Ok(outcome)
}

pub fn cancel_session(db: &Connection, session_id: &str, now: &str) -> Result<(), String> {
    let ids: Vec<String> = db
        .prepare(
            "SELECT id FROM delegations
             WHERE session_id=?1 AND status NOT IN ('done', 'failed', 'cancelled')",
        )
        .map_err(|error| error.to_string())?
        .query_map([session_id], |row| row.get(0))
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    for id in ids {
        cancel_tree(db, &id, now)?;
    }
    db.execute(
        "UPDATE agent_runs SET status='cancelled', completed_at=?1
         WHERE session_id=?2 AND status IN ('queued', 'running')",
        params![now, session_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn on_run_finished(
    db: &Connection,
    run_id: &str,
    status: &str,
    output: &str,
    error: Option<&str>,
    now: &str,
) -> Result<FinishOutcome, String> {
    let tx = db
        .unchecked_transaction()
        .map_err(|error| error.to_string())?;
    let outcome = on_run_finished_inner(&tx, run_id, status, output, error, now)?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(outcome)
}

fn on_run_finished_inner(
    db: &Connection,
    run_id: &str,
    status: &str,
    output: &str,
    error: Option<&str>,
    now: &str,
) -> Result<FinishOutcome, String> {
    let run = load_run(db, run_id)?;
    let mut outcome = FinishOutcome {
        session_id: run.session_id.clone(),
        queued: Vec::new(),
    };
    save_visible_answer(db, &run, status, output, error, now)?;
    if run.kind == "results" && status == "failed" {
        db.execute(
            "UPDATE delegations SET delivered_run_id=NULL WHERE delivered_run_id=?1",
            [run_id],
        )
        .map_err(|error| error.to_string())?;
        retry_failed_results(db, &run, now, &mut outcome)?;
    }
    if let Some(delegation_id) = run.delegation_id.as_deref() {
        let mut delegation = load_delegation(db, delegation_id)?;
        if delegation.kind == "discussion" {
            finish_discussion_turn(
                db,
                &run,
                &delegation,
                status,
                output,
                error,
                now,
                &mut outcome,
            )?;
            delegation = load_delegation(db, delegation_id)?;
        } else if matches!(delegation.status.as_str(), "cancelled") {
            // 用户停止已经取消这张单，不再改成失败，也不再叫醒。
        } else if status != "completed" {
            let summary = error
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| output.trim());
            let summary = if summary.is_empty() {
                tr!("这次运行没有成功完成。")
            } else {
                summary.to_string()
            };
            mark_terminal(db, &delegation.id, "failed", &summary, now)?;
            fail_blocked_after(db, &delegation.id, now)?;
        } else if has_open_children(db, &delegation.id)? {
            db.execute(
                "UPDATE delegations SET status='waiting' WHERE id=?1",
                [&delegation.id],
            )
            .map_err(|error| error.to_string())?;
        } else {
            let result = if output.trim().is_empty() {
                tr!("没有文字结果")
            } else {
                output.trim().to_string()
            };
            mark_terminal(db, &delegation.id, "done", &result, now)?;
            start_blocked_after(db, &delegation.id, &result, now, &mut outcome)?;
        }
        if matches!(
            load_delegation(db, delegation_id)?.status.as_str(),
            "done" | "failed" | "cancelled"
        ) {
            settle(db, &delegation.batch_id, now, &mut outcome)?;
            if let Some(parent_id) = delegation.parent_id.as_deref() {
                maybe_finish_waiting_parent(db, parent_id, now, &mut outcome)?;
            }
        }
    }
    if status == "completed"
        && matches!(run.kind.as_str(), "user" | "nudge" | "results")
        && is_lead(db, &run.session_id, &run.agent_id)?
    {
        check_mentions(db, &run, output, now, &mut outcome)?;
    }
    if let Some(batch_id) = run.batch_id.as_deref() {
        settle(db, batch_id, now, &mut outcome)?;
    }
    if status == "completed" {
        if let Some(parent_id) = run.delegation_id.as_deref() {
            maybe_finish_waiting_parent(db, parent_id, now, &mut outcome)?;
        }
    }
    Ok(outcome)
}

pub fn prepare_run_start(db: &Connection, run_id: &str, now: &str) -> Result<String, String> {
    let run = load_run(db, run_id)?;
    if run.kind == "results" {
        return assemble_results(db, &run, now);
    }
    if run.kind == "user" {
        let extra = open_work_note(db, &run.session_id)?;
        if extra.is_empty() {
            return Ok(run.assignment);
        }
        return Ok(format!("{}\n\n{extra}", run.assignment));
    }
    Ok(run.assignment)
}

pub fn record_mentions(
    db: &Connection,
    message_id: &str,
    mentions: &[MentionInput],
) -> Result<(), String> {
    for mention in mentions {
        let intent = match mention.intent.as_str() {
            "do" | "ref" | "auto" => mention.intent.as_str(),
            _ => "auto",
        };
        db.execute(
            "INSERT OR REPLACE INTO message_mentions (message_id, kind, target_id, intent)
             VALUES (?1, ?2, ?3, ?4)",
            params![message_id, mention.kind, mention.id, intent],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn list_session(db: &Connection, session_id: &str) -> Result<Vec<DelegationView>, String> {
    let mut statement = db
        .prepare(
            "SELECT id, session_id, kind, from_agent_id, to_agent_id, brief, status, result, after_id, created_at,
                    participants, next_agent_id
             FROM delegations WHERE session_id=?1 ORDER BY created_at, id",
        )
        .map_err(|error| error.to_string())?;
    let mut rows = statement
        .query_map([session_id], |row| {
            Ok((DelegationView {
                id: row.get(0)?,
                session_id: row.get(1)?,
                kind: row.get(2)?,
                from_agent_id: row.get(3)?,
                to_agent_id: row.get(4)?,
                brief: row.get(5)?,
                status: row.get(6)?,
                result: row.get(7)?,
                after_id: row.get(8)?,
                created_at: row.get(9)?,
                participants: parse_participants(row.get::<_, Option<String>>(10)?.as_deref()),
                next_agent_id: row.get(11)?,
                transcript: None,
            },))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    for (view,) in &mut rows {
        if view.kind == "discussion" {
            view.transcript = discussion_transcript(db, &view.id)
                .ok()
                .filter(|text| !text.is_empty());
        }
    }
    Ok(rows.into_iter().map(|(view,)| view).collect())
}

pub fn user_visible_error(db: &Connection, session_id: &str, text: &str, now: &str) {
    let _ = db.execute(
        "INSERT INTO messages (id, session_id, role, content, message_kind, created_at)
         VALUES (?1, ?2, 'system', ?3, 'message', ?4)",
        params![Uuid::new_v4().to_string(), session_id, text, now],
    );
}

pub fn run_from_name(db: &Connection, run_id: &str) -> Option<String> {
    let run = load_run(db, run_id).ok()?;
    let delegation_id = run.delegation_id?;
    let row = load_delegation(db, &delegation_id).ok()?;
    Some(agent_name(db, &row.from_agent_id))
}

pub fn run_readonly(db: &Connection, run_id: &str) -> bool {
    let Ok(run) = load_run(db, run_id) else {
        return false;
    };
    let Some(delegation_id) = run.delegation_id else {
        return false;
    };
    load_delegation(db, &delegation_id)
        .map(|row| row.kind == "discussion")
        .unwrap_or(false)
}

pub fn run_is_lead_turn(db: &Connection, run_id: &str) -> bool {
    let Ok(run) = load_run(db, run_id) else {
        return false;
    };
    is_lead(db, &run.session_id, &run.agent_id).unwrap_or(false)
}

fn assemble_results(db: &Connection, run: &RunRow, now: &str) -> Result<String, String> {
    let parent_id = run.delegation_id.clone();
    if let Some(parent_id) = parent_id.as_deref() {
        db.execute(
            "UPDATE delegations SET status='running' WHERE id=?1 AND status='waiting'",
            [parent_id],
        )
        .map_err(|error| error.to_string())?;
    }
    let mut statement = db
        .prepare(
            "SELECT d.id, d.to_agent_id, d.brief, d.status, d.result, a.name
             FROM delegations d
             LEFT JOIN agents a ON a.id = d.to_agent_id
             WHERE d.session_id=?1 AND d.from_agent_id=?2
               AND IFNULL(d.parent_id, '') = IFNULL(?3, '')
               AND d.status IN ('done', 'failed', 'cancelled')
               AND d.delivered_run_id IS NULL
               AND (?4 IS NULL OR d.root_run_id = ?4)
             ORDER BY d.created_at, d.id",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(
            params![
                run.session_id,
                run.agent_id,
                parent_id,
                run.root_run_id.as_deref()
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            },
        )
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let mut body = tr!("你派出的单结束了：").to_string();
    for (id, _to, brief, status, result, name) in &rows {
        let label = match status.as_str() {
            "done" => tr!("完成"),
            "cancelled" => tr!("取消"),
            _ => tr!("失败"),
        };
        let agent = name.clone().unwrap_or_else(|| tr!("讨论"));
        let result = result
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("—");
        body.push_str(&format!(
            "\n- [{label}] {agent}（{} {id}）\n  {}: {brief}\n  {}: {result}",
            tr!("单号"),
            tr!("要求"),
            tr!("结果"),
        ));
        db.execute(
            "UPDATE delegations SET delivered_run_id=?1 WHERE id=?2",
            params![run.id, id],
        )
        .map_err(|error| error.to_string())?;
    }
    let user_text = user_text_for_results(db, run)?;
    if !user_text.is_empty() {
        body.push_str(&format!("\n\n{}\n{user_text}", tr!("用户原话：")));
    }
    db.execute(
        "UPDATE agent_runs SET assignment=?1 WHERE id=?2",
        params![body, run.id],
    )
    .map_err(|error| error.to_string())?;
    let _ = now;
    Ok(body)
}

fn settle(
    db: &Connection,
    batch_id: &str,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    let mut statement = db
        .prepare(
            "SELECT DISTINCT session_id, from_agent_id, parent_id, root_run_id
             FROM delegations WHERE batch_id=?1",
        )
        .map_err(|error| error.to_string())?;
    let groups = statement
        .query_map([batch_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    drop(statement);
    for (session_id, from_agent_id, parent_id, root_run_id) in groups {
        settle_group(
            db,
            &session_id,
            &from_agent_id,
            parent_id.as_deref(),
            batch_id,
            &root_run_id,
            now,
            outcome,
        )?;
    }
    Ok(())
}

fn settle_group(
    db: &Connection,
    session_id: &str,
    from_agent_id: &str,
    parent_id: Option<&str>,
    batch_id: &str,
    root_run_id: &str,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    let unfinished_runs: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs r
             JOIN delegations d ON d.id = r.delegation_id
             WHERE d.batch_id=?1 AND d.from_agent_id=?2
               AND IFNULL(d.parent_id, '') = IFNULL(?3, '')
               AND r.status IN ('queued', 'running')",
            params![batch_id, from_agent_id, parent_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let unfinished_orders: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM delegations
             WHERE batch_id=?1 AND from_agent_id=?2
               AND IFNULL(parent_id, '') = IFNULL(?3, '')
               AND status NOT IN ('done', 'failed', 'cancelled')",
            params![batch_id, from_agent_id, parent_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let undelivered: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM delegations
             WHERE session_id=?1 AND from_agent_id=?2
               AND IFNULL(parent_id, '') = IFNULL(?3, '')
               AND root_run_id=?4
               AND status IN ('done', 'failed', 'cancelled')
               AND delivered_run_id IS NULL",
            params![session_id, from_agent_id, parent_id, root_run_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if unfinished_runs > 0 || unfinished_orders > 0 || undelivered == 0 {
        return Ok(());
    }
    enqueue_results(
        db,
        session_id,
        from_agent_id,
        parent_id,
        root_run_id,
        now,
        outcome,
    )
}

fn retry_failed_results(
    db: &Connection,
    run: &RunRow,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    let Some(root_run_id) = run.root_run_id.as_deref() else {
        return Ok(());
    };
    let failures: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs
             WHERE session_id=?1 AND agent_id=?2 AND kind='results'
               AND IFNULL(delegation_id, '') = IFNULL(?3, '')
               AND IFNULL(root_run_id, '') = ?4
               AND status='failed'",
            params![
                run.session_id,
                run.agent_id,
                run.delegation_id.as_deref(),
                root_run_id
            ],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if failures >= MAX_RESULTS_FAILURES {
        return Ok(());
    }
    let undelivered: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM delegations
             WHERE session_id=?1 AND from_agent_id=?2
               AND IFNULL(parent_id, '') = IFNULL(?3, '')
               AND root_run_id=?4
               AND status IN ('done', 'failed', 'cancelled')
               AND delivered_run_id IS NULL",
            params![
                run.session_id,
                run.agent_id,
                run.delegation_id.as_deref(),
                root_run_id
            ],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if undelivered == 0 {
        return Ok(());
    }
    enqueue_results(
        db,
        &run.session_id,
        &run.agent_id,
        run.delegation_id.as_deref(),
        root_run_id,
        now,
        outcome,
    )
}

fn enqueue_results(
    db: &Connection,
    session_id: &str,
    from_agent_id: &str,
    parent_id: Option<&str>,
    root_run_id: &str,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    let existing: Option<String> = db
        .query_row(
            "SELECT id FROM agent_runs
             WHERE session_id=?1 AND agent_id=?2 AND kind='results'
               AND IFNULL(delegation_id, '') = IFNULL(?3, '')
               AND IFNULL(root_run_id, '') = ?4
               AND status IN ('queued', 'running')
             LIMIT 1",
            params![session_id, from_agent_id, parent_id, root_run_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    if existing.is_some() {
        return Ok(());
    }
    let mode = root_mode(db, root_run_id);
    let turn_id: Option<String> = db
        .query_row(
            "SELECT turn_id FROM agent_runs WHERE id=?1",
            [root_run_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .flatten();
    let run_id = run::enqueue(
        db,
        Enqueue {
            session_id,
            turn_id: turn_id.as_deref(),
            agent_id: from_agent_id,
            parent_run_id: None,
            assignment: RESULTS_PLACEHOLDER,
            status: "queued",
            now,
            mode,
            kind: "results",
            delegation_id: parent_id,
            root_run_id: Some(root_run_id),
            batch_id: None,
        },
    )?;
    outcome.queued.push((run_id, from_agent_id.to_string()));
    Ok(())
}

fn check_mentions(
    db: &Connection,
    run: &RunRow,
    output: &str,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    if run.mode == "plan" || crate::plan::latest_awaiting_plan(db, &run.session_id)?.is_some() {
        return Ok(());
    }
    if crate::workflow::is_plain_agent_node_session(db, &run.session_id) {
        return Ok(());
    }
    if output.contains("multara-questions") {
        return Ok(());
    }
    let mentions = load_open_mentions(db, run)?;
    if mentions.is_empty() {
        return Ok(());
    }
    let owner = owner_of(db, &run.session_id)?;
    let mut pending = Vec::new();
    for (message_id, kind, target_id, intent) in mentions {
        let agent_id = if kind == "squad" {
            resolve_target(db, &target_id).unwrap_or(target_id.clone())
        } else {
            target_id.clone()
        };
        if owner.as_deref() == Some(agent_id.as_str()) {
            mark_mention(db, &message_id, &kind, &target_id, "unused", None)?;
            continue;
        }
        if intent == "ref" {
            continue;
        }
        if already_handled(db, run, &agent_id, &intent)? {
            let outcome_name = if dispatched_to(db, run, &agent_id)? {
                "dispatched"
            } else {
                "referenced"
            };
            mark_mention(db, &message_id, &kind, &target_id, outcome_name, None)?;
            continue;
        }
        pending.push((message_id, kind, target_id, agent_id, intent));
    }
    if pending.is_empty() {
        return Ok(());
    }
    if run.kind != "nudge" {
        let names = pending
            .iter()
            .map(|(_, _, _, agent_id, intent)| format!("{agent_id} ({intent})"))
            .collect::<Vec<_>>()
            .join("、");
        let assignment = tr!(
            "这些 @ 的人还没有着落：{names}。现在派出去（要等前面的单就加 --after），自动档的也可以用 reference 说明。已派过的不要重复派。",
            names = names
        );
        let batch = run.batch_id.clone().unwrap_or_else(|| run.id.clone());
        let root = run.root_run_id.clone().unwrap_or_else(|| run.id.clone());
        let run_id = run::enqueue(
            db,
            Enqueue {
                session_id: &run.session_id,
                turn_id: run.turn_id.as_deref(),
                agent_id: &run.agent_id,
                parent_run_id: Some(&run.id),
                assignment: &assignment,
                status: "queued",
                now,
                mode: run.mode.parse().unwrap_or(RunMode::Auto),
                kind: "nudge",
                delegation_id: run.delegation_id.as_deref(),
                root_run_id: Some(&root),
                batch_id: Some(&batch),
            },
        )?;
        outcome.queued.push((run_id, run.agent_id.clone()));
        return Ok(());
    }
    let user_text = latest_user_text(db, &run.session_id)?;
    let mut last_id: Option<String> = db
        .query_row(
            "SELECT id FROM delegations WHERE batch_id=?1 ORDER BY created_at DESC, id DESC LIMIT 1",
            [run.batch_id.as_deref().unwrap_or(run.id.as_str())],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    for (message_id, kind, target_id, agent_id, intent) in pending {
        if intent == "do" {
            match delegate(db, &run.id, &agent_id, &user_text, last_id.as_deref(), now) {
                Ok(view) => {
                    last_id = Some(view.id);
                    mark_mention(db, &message_id, &kind, &target_id, "dispatched", None)?;
                }
                Err(error) => {
                    user_visible_error(db, &run.session_id, &error, now);
                    mark_mention(db, &message_id, &kind, &target_id, "unused", Some(&error))?;
                }
            }
        } else {
            mark_mention(db, &message_id, &kind, &target_id, "unused", None)?;
        }
    }
    Ok(())
}

fn finish_discussion_turn(
    db: &Connection,
    run: &RunRow,
    discussion: &DelegationRow,
    status: &str,
    output: &str,
    error: Option<&str>,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    let speech = if output.trim().is_empty() {
        error.unwrap_or("").trim().to_string()
    } else {
        output.trim().to_string()
    };
    let _ = db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, run_id, agent_id, audience_type, message_kind, created_at, source_meta_json)
         VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, ?6, 'agent', 'card_note', ?7, ?8)",
        params![
            format!("run:{}", run.id),
            run.session_id,
            run.turn_id,
            speech,
            run.id,
            run.agent_id,
            now,
            serde_json::json!({ "delegationId": discussion.id }).to_string()
        ],
    );
    let turns_used = discussion.turns_used + 1;
    db.execute(
        "UPDATE delegations SET turns_used=?1 WHERE id=?2",
        params![turns_used, discussion.id],
    )
    .map_err(|error| error.to_string())?;
    let max_turns = discussion.max_turns.unwrap_or(DISCUSSION_DEFAULT_TURNS);
    let next = discussion.next_agent_id.clone();
    db.execute(
        "UPDATE delegations SET next_agent_id=NULL WHERE id=?1",
        [&discussion.id],
    )
    .map_err(|error| error.to_string())?;
    if status == "completed"
        && turns_used < max_turns
        && next.as_deref().is_some_and(|id| id != run.agent_id)
    {
        start_discussion_turn(db, &discussion.id, next.as_deref().unwrap(), now)?;
        db.execute(
            "UPDATE delegations SET status='running' WHERE id=?1",
            [&discussion.id],
        )
        .map_err(|error| error.to_string())?;
        return Ok(());
    }
    let transcript = discussion_transcript(db, &discussion.id)?;
    let terminal = if status == "completed" {
        "done"
    } else {
        "failed"
    };
    mark_terminal(db, &discussion.id, terminal, &transcript, now)?;
    settle(db, &discussion.batch_id, now, outcome)?;
    Ok(())
}

fn start_delegation_run(
    db: &Connection,
    delegation_id: &str,
    after_result: Option<&str>,
    now: &str,
) -> Result<String, String> {
    let row = load_delegation(db, delegation_id)?;
    let to_agent = row
        .to_agent_id
        .clone()
        .ok_or_else(|| tr!("这张单没有执行人"))?;
    let from_name = agent_name(db, &row.from_agent_id);
    let user_text = latest_user_text(db, &row.session_id)?;
    let mut assignment = format!(
        "{from} 派给你（单号 {id}）：\n{brief}\n\n用户原话：\n{user}",
        from = from_name,
        id = row.id,
        brief = row.brief,
        user = user_text
    );
    if let Some(result) = after_result {
        assignment.push_str(&format!("\n\n前置单结果：\n{result}"));
    }
    let mode = root_mode(db, &row.root_run_id);
    let parent_run: Option<String> = db
        .query_row(
            "SELECT id FROM agent_runs WHERE delegation_id=?1 ORDER BY created_at DESC LIMIT 1",
            [row.parent_id.as_deref().unwrap_or("")],
            |run| run.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    let run_id = run::enqueue(
        db,
        Enqueue {
            session_id: &row.session_id,
            turn_id: row.turn_id.as_deref(),
            agent_id: &to_agent,
            parent_run_id: parent_run.as_deref(),
            assignment: &assignment,
            status: "queued",
            now,
            mode,
            kind: "delegation",
            delegation_id: Some(&row.id),
            root_run_id: Some(&row.root_run_id),
            batch_id: Some(&row.batch_id),
        },
    )?;
    db.execute(
        "UPDATE delegations SET status='queued' WHERE id=?1",
        [&row.id],
    )
    .map_err(|error| error.to_string())?;
    Ok(run_id)
}

fn start_discussion_turn(
    db: &Connection,
    discussion_id: &str,
    agent_id: &str,
    now: &str,
) -> Result<String, String> {
    let row = load_delegation(db, discussion_id)?;
    let transcript = discussion_transcript(db, discussion_id)?;
    let assignment = if transcript.is_empty() {
        format!("{}\n{}", tr!("讨论主题："), row.brief)
    } else {
        format!(
            "{}\n{}\n\n{}\n{transcript}",
            tr!("讨论主题："),
            row.brief,
            tr!("上次发言后的新内容：")
        )
    };
    let mode = root_mode(db, &row.root_run_id);
    run::enqueue(
        db,
        Enqueue {
            session_id: &row.session_id,
            turn_id: row.turn_id.as_deref(),
            agent_id,
            parent_run_id: None,
            assignment: &assignment,
            status: "queued",
            now,
            mode,
            kind: "delegation",
            delegation_id: Some(discussion_id),
            root_run_id: Some(&row.root_run_id),
            batch_id: Some(&row.batch_id),
        },
    )
}

fn maybe_finish_waiting_parent(
    db: &Connection,
    parent_id: &str,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    let parent = load_delegation(db, parent_id)?;
    if parent.status != "waiting" {
        return Ok(());
    }
    if has_open_children(db, parent_id)? {
        return Ok(());
    }
    let result = parent
        .result
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            latest_delegation_answer(db, parent_id).unwrap_or_else(|| tr!("没有文字结果"))
        });
    mark_terminal(db, parent_id, "done", &result, now)?;
    start_blocked_after(db, parent_id, &result, now, outcome)?;
    settle(db, &parent.batch_id, now, outcome)?;
    if let Some(grand) = parent.parent_id.as_deref() {
        maybe_finish_waiting_parent(db, grand, now, outcome)?;
    }
    Ok(())
}

fn start_blocked_after(
    db: &Connection,
    finished_id: &str,
    result: &str,
    now: &str,
    outcome: &mut FinishOutcome,
) -> Result<(), String> {
    let ids: Vec<String> = db
        .prepare("SELECT id FROM delegations WHERE after_id=?1 AND status='blocked'")
        .map_err(|error| error.to_string())?
        .query_map([finished_id], |row| row.get(0))
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    for id in ids {
        let run_id = start_delegation_run(db, &id, Some(result), now)?;
        let agent: String = db
            .query_row(
                "SELECT to_agent_id FROM delegations WHERE id=?1",
                [&id],
                |row| row.get(0),
            )
            .unwrap_or_default();
        outcome.queued.push((run_id, agent));
    }
    Ok(())
}

fn fail_blocked_after(db: &Connection, finished_id: &str, now: &str) -> Result<(), String> {
    let ids: Vec<String> = db
        .prepare("SELECT id FROM delegations WHERE after_id=?1 AND status='blocked'")
        .map_err(|error| error.to_string())?
        .query_map([finished_id], |row| row.get(0))
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    for id in ids {
        mark_terminal(db, &id, "cancelled", &tr!("前置失败"), now)?;
        fail_blocked_after(db, &id, now)?;
    }
    Ok(())
}

fn cancel_tree(db: &Connection, delegation_id: &str, now: &str) -> Result<(), String> {
    let children: Vec<String> = db
        .prepare(
            "SELECT id FROM delegations
             WHERE parent_id=?1 AND status NOT IN ('done', 'failed', 'cancelled')",
        )
        .map_err(|error| error.to_string())?
        .query_map([delegation_id], |row| row.get(0))
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    for child in children {
        cancel_tree(db, &child, now)?;
    }
    db.execute(
        "UPDATE agent_runs SET status='cancelled', completed_at=?1
         WHERE delegation_id=?2 AND status IN ('queued', 'running')",
        params![now, delegation_id],
    )
    .map_err(|error| error.to_string())?;
    db.execute(
        "UPDATE delegations
         SET status='cancelled', result=COALESCE(result, ?1), delivered_run_id=COALESCE(delivered_run_id, 'cancelled'),
             finished_at=?2
         WHERE id=?3 AND status NOT IN ('done', 'failed', 'cancelled')",
        params![tr!("已取消"), now, delegation_id],
    )
    .map_err(|error| error.to_string())?;
    fail_blocked_after(db, delegation_id, now)?;
    Ok(())
}

fn save_visible_answer(
    db: &Connection,
    run: &RunRow,
    status: &str,
    output: &str,
    error: Option<&str>,
    now: &str,
) -> Result<(), String> {
    if run.kind == "nudge" {
        return Ok(());
    }
    let text = output.trim();
    let content = if !text.is_empty() {
        text.to_string()
    } else if let Some(error) = error.map(str::trim).filter(|value| !value.is_empty()) {
        error.to_string()
    } else if status == "completed" {
        tr!("运行已完成，但运行时没有返回文本。")
    } else {
        tr!("这次运行没有成功完成。")
    };
    let lead_turn = run.delegation_id.is_none();
    let (audience_type, audience_id, kind) = if lead_turn {
        (
            "user",
            None,
            if status == "completed" && text.is_empty() {
                "no_response"
            } else {
                "message"
            },
        )
    } else {
        ("agent", run.delegation_id.clone(), "card_note")
    };
    db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, run_id, agent_id, audience_type, audience_id,
          failure_reason, message_kind, created_at, source_meta_json)
         VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(id) DO UPDATE SET
           content=excluded.content, failure_reason=excluded.failure_reason,
           message_kind=excluded.message_kind, audience_type=excluded.audience_type,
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
            error,
            kind,
            now,
            run.delegation_id
                .as_ref()
                .map(|id| serde_json::json!({ "delegationId": id }).to_string())
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn ensure_can_delegate(db: &Connection, run: &RunRow) -> Result<(), String> {
    if run.mode == "plan" || crate::plan::latest_awaiting_plan(db, &run.session_id)?.is_some() {
        return Err(tr!("规划时不能派活。先结束规划，或等用户批准计划。"));
    }
    if crate::workflow::is_plain_agent_node_session(db, &run.session_id) {
        return Err(tr!("工作流节点里不能派活。"));
    }
    if let Some(delegation_id) = run.delegation_id.as_deref() {
        let row = load_delegation(db, delegation_id)?;
        if row.kind == "discussion" {
            return Err(tr!("讨论进行中不能再派单。"));
        }
    }
    Ok(())
}

fn reject_cycle(db: &Connection, run: &RunRow, target: &str) -> Result<(), String> {
    let mut waiting = vec![run.agent_id.clone()];
    let mut cursor = run.delegation_id.clone();
    while let Some(id) = cursor {
        let row = load_delegation(db, &id)?;
        waiting.push(row.from_agent_id.clone());
        cursor = row.parent_id;
    }
    if waiting.iter().any(|id| id == target) {
        return Err(tr!(
            "不能派给正在等你结果的人。先把当前这张单做完，结果会交回给他。"
        ));
    }
    Ok(())
}

fn delegation_depth(db: &Connection, delegation_id: Option<&str>) -> Result<i64, String> {
    let mut depth = 0;
    let mut cursor = delegation_id.map(str::to_string);
    while let Some(id) = cursor {
        depth += 1;
        cursor = load_delegation(db, &id)?.parent_id;
    }
    Ok(depth)
}

fn mentioned_as_reference(db: &Connection, run: &RunRow, agent_id: &str) -> Result<bool, String> {
    let found: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM message_mentions mm
             JOIN messages m ON m.id = mm.message_id
             WHERE m.session_id=?1 AND mm.intent='ref'
               AND m.id = (
                 SELECT id FROM messages WHERE session_id=?1 AND role='user'
                 ORDER BY created_at DESC, rowid DESC LIMIT 1
               )
               AND (
                 (mm.kind='agent' AND mm.target_id=?2)
                 OR (mm.kind='squad' AND mm.target_id IN (
                   SELECT id FROM squads WHERE leader_agent_id=?2
                 ))
               )",
            params![run.session_id, agent_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    Ok(found > 0)
}

fn mark_mention_dispatched(db: &Connection, run: &RunRow, agent_id: &str) -> Result<(), String> {
    db.execute(
        "UPDATE message_mentions SET outcome='dispatched'
         WHERE message_id IN (
           SELECT id FROM messages WHERE session_id=?2 AND role='user'
         ) AND (
           target_id=?1
           OR (kind='squad' AND target_id IN (
             SELECT id FROM squads WHERE leader_agent_id=?1
           ))
         )",
        params![agent_id, run.session_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn already_handled(
    db: &Connection,
    run: &RunRow,
    agent_id: &str,
    intent: &str,
) -> Result<bool, String> {
    if dispatched_to(db, run, agent_id)? {
        return Ok(true);
    }
    if intent == "auto" {
        let referenced: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM message_mentions
                 WHERE outcome='referenced' AND (
                   target_id=?1
                   OR (kind='squad' AND target_id IN (
                     SELECT id FROM squads WHERE leader_agent_id=?1
                   ))
                 )",
                [agent_id],
                |row| row.get(0),
            )
            .unwrap_or(0);
        return Ok(referenced > 0);
    }
    Ok(false)
}

fn dispatched_to(db: &Connection, run: &RunRow, agent_id: &str) -> Result<bool, String> {
    let batch = run.batch_id.as_deref().unwrap_or(run.id.as_str());
    let delegated: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM delegations WHERE batch_id=?1 AND to_agent_id=?2",
            params![batch, agent_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if delegated > 0 {
        return Ok(true);
    }
    let tasked: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE agent_id=?1 AND session_id IN (
               SELECT session_id FROM tasks WHERE id IN (
                 SELECT origin_session_id FROM tasks WHERE origin_session_id=?2
               )
             ) OR (agent_id=?1 AND origin_session_id=?2)",
            params![agent_id, run.session_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    Ok(tasked > 0)
}

fn load_open_mentions(
    db: &Connection,
    run: &RunRow,
) -> Result<Vec<(String, String, String, String)>, String> {
    let mut statement = db
        .prepare(
            "SELECT mm.message_id, mm.kind, mm.target_id, mm.intent
             FROM message_mentions mm
             JOIN messages m ON m.id = mm.message_id
             WHERE m.session_id=?1 AND m.role='user'
               AND (mm.outcome IS NULL OR mm.outcome='')
             ORDER BY m.created_at, mm.target_id",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([&run.session_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(rows)
}

fn mark_mention(
    db: &Connection,
    message_id: &str,
    kind: &str,
    target_id: &str,
    outcome: &str,
    reason: Option<&str>,
) -> Result<(), String> {
    db.execute(
        "UPDATE message_mentions SET outcome=?1, reason=?2
         WHERE message_id=?3 AND kind=?4 AND target_id=?5",
        params![outcome, reason, message_id, kind, target_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn insert_card_message(
    db: &Connection,
    run: &RunRow,
    delegation_id: &str,
    to_agent_id: &str,
    brief: &str,
    now: &str,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, agent_id, audience_type, audience_id,
          message_kind, created_at, source_meta_json)
         VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, 'agent', ?6, 'delegation', ?7, ?8)",
        params![
            Uuid::new_v4().to_string(),
            run.session_id,
            run.turn_id,
            brief,
            run.agent_id,
            to_agent_id,
            now,
            serde_json::json!({ "delegationId": delegation_id }).to_string()
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn open_work_note(db: &Connection, session_id: &str) -> Result<String, String> {
    let mut statement = db
        .prepare(
            "SELECT d.id, d.to_agent_id, d.brief, d.status, a.name
             FROM delegations d
             LEFT JOIN agents a ON a.id = d.to_agent_id
             WHERE d.session_id=?1 AND d.status NOT IN ('done', 'failed', 'cancelled')
             ORDER BY d.created_at",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([session_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let mut body = tr!("还有未结束的单。要求变了就先 cancel 再重派。").to_string();
    for (id, _to, brief, status, name) in rows {
        body.push_str(&format!(
            "\n- {id} · {} · {status} · {brief}",
            name.unwrap_or_else(|| tr!("讨论"))
        ));
    }
    Ok(body)
}

fn has_open_children(db: &Connection, delegation_id: &str) -> Result<bool, String> {
    let open: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM delegations
             WHERE parent_id=?1 AND (
               status NOT IN ('done', 'failed', 'cancelled')
               OR delivered_run_id IS NULL
             )",
            [delegation_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    Ok(open > 0)
}

fn mark_terminal(
    db: &Connection,
    id: &str,
    status: &str,
    result: &str,
    now: &str,
) -> Result<(), String> {
    db.execute(
        "UPDATE delegations SET status=?1, result=?2, finished_at=?3 WHERE id=?4",
        params![status, result, now, id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn discussion_transcript(db: &Connection, discussion_id: &str) -> Result<String, String> {
    let mut statement = db
        .prepare(
            "SELECT COALESCE(a.name, m.agent_id), m.content
             FROM messages m
             LEFT JOIN agents a ON a.id = m.agent_id
             WHERE m.source_meta_json LIKE ?1 AND m.message_kind='card_note'
             ORDER BY m.created_at, m.rowid",
        )
        .map_err(|error| error.to_string())?;
    let pattern = format!("%{discussion_id}%");
    let rows = statement
        .query_map([&pattern], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(rows
        .into_iter()
        .map(|(name, content)| format!("{name}: {content}"))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn latest_delegation_answer(db: &Connection, delegation_id: &str) -> Option<String> {
    db.query_row(
        "SELECT content FROM messages
         WHERE source_meta_json LIKE ?1 AND role='assistant'
         ORDER BY created_at DESC LIMIT 1",
        [format!("%{delegation_id}%")],
        |row| row.get(0),
    )
    .ok()
}

fn user_text_for_results(db: &Connection, run: &RunRow) -> Result<String, String> {
    if let Some(turn_id) = run.turn_id.as_deref().filter(|id| !id.is_empty()) {
        let text = db
            .query_row(
                "SELECT content FROM messages
                 WHERE session_id=?1 AND turn_id=?2 AND role='user'
                 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                params![run.session_id, turn_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        if let Some(text) = text.filter(|value| !value.trim().is_empty()) {
            return Ok(text);
        }
    }
    if let Some(root_run_id) = run.root_run_id.as_deref() {
        let text = db
            .query_row(
                "SELECT assignment FROM agent_runs WHERE id=?1",
                [root_run_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        if let Some(text) = text.filter(|value| {
            let value = value.trim();
            !value.is_empty() && value != RESULTS_PLACEHOLDER
        }) {
            return Ok(text);
        }
    }
    latest_user_text(db, &run.session_id)
}

fn latest_user_text(db: &Connection, session_id: &str) -> Result<String, String> {
    Ok(db
        .query_row(
            "SELECT content FROM messages
             WHERE session_id=?1 AND role='user'
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [session_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .unwrap_or_default())
}

fn root_mode(db: &Connection, root_run_id: &str) -> RunMode {
    db.query_row(
        "SELECT COALESCE(mode, 'auto') FROM agent_runs WHERE id=?1",
        [root_run_id],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|value| value.parse().ok())
    .unwrap_or(RunMode::Auto)
}

fn agent_name(db: &Connection, agent_id: &str) -> String {
    db.query_row("SELECT name FROM agents WHERE id=?1", [agent_id], |row| {
        row.get(0)
    })
    .unwrap_or_else(|_| agent_id.to_string())
}

fn parse_participants(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or_default()
}

fn resolve_target(db: &Connection, token: &str) -> Result<String, String> {
    if let Ok(id) = resolve_agent(db, token) {
        return Ok(id);
    }
    let squad: Option<String> = db
        .query_row(
            "SELECT leader_agent_id FROM squads WHERE id=?1 OR name=?1",
            [token],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    squad.ok_or_else(|| {
        tr!(
            "找不到智能体：{name}。用名单里的 id 再派一次。",
            name = token
        )
    })
}

fn resolve_agent(db: &Connection, token: &str) -> Result<String, String> {
    let by_id: Option<String> = db
        .query_row("SELECT id FROM agents WHERE id=?1", [token], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|error| error.to_string())?;
    if let Some(id) = by_id {
        return Ok(id);
    }
    let ids = db
        .prepare("SELECT id FROM agents WHERE name=?1")
        .map_err(|error| error.to_string())?
        .query_map([token], |row| row.get(0))
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<String>, _>>()
        .map_err(|error| error.to_string())?;
    match ids.as_slice() {
        [id] => Ok(id.clone()),
        [] => Err(tr!("找不到智能体：{name}", name = token)),
        _ => Err(tr!(
            "有多个叫这个名字的智能体，改用 id：{name}",
            name = token
        )),
    }
}

fn load_run(db: &Connection, run_id: &str) -> Result<RunRow, String> {
    db.query_row(
        "SELECT id, session_id, turn_id, agent_id, status, COALESCE(mode, 'auto'),
                COALESCE(kind, 'user'), delegation_id, root_run_id, batch_id, assignment
         FROM agent_runs WHERE id=?1",
        [run_id],
        |row| {
            Ok(RunRow {
                id: row.get(0)?,
                session_id: row.get(1)?,
                turn_id: row.get(2)?,
                agent_id: row.get(3)?,
                status: row.get(4)?,
                mode: row.get(5)?,
                kind: row.get(6)?,
                delegation_id: row.get(7)?,
                root_run_id: row.get(8)?,
                batch_id: row.get(9)?,
                assignment: row.get(10)?,
            })
        },
    )
    .map_err(|_| tr!("这条运行不存在"))
}

fn load_delegation(db: &Connection, id: &str) -> Result<DelegationRow, String> {
    db.query_row(
        "SELECT id, session_id, turn_id, root_run_id, batch_id, parent_id, kind, from_agent_id,
                to_agent_id, brief, after_id, status, result, delivered_run_id, participants,
                max_turns, turns_used, next_agent_id
         FROM delegations WHERE id=?1",
        [id],
        |row| {
            Ok(DelegationRow {
                id: row.get(0)?,
                session_id: row.get(1)?,
                turn_id: row.get(2)?,
                root_run_id: row.get(3)?,
                batch_id: row.get(4)?,
                parent_id: row.get(5)?,
                kind: row.get(6)?,
                from_agent_id: row.get(7)?,
                to_agent_id: row.get(8)?,
                brief: row.get(9)?,
                after_id: row.get(10)?,
                status: row.get(11)?,
                result: row.get(12)?,
                delivered_run_id: row.get(13)?,
                participants: row.get(14)?,
                max_turns: row.get(15)?,
                turns_used: row.get(16)?,
                next_agent_id: row.get(17)?,
            })
        },
    )
    .map_err(|_| tr!("这张单不存在"))
}

fn load_view(db: &Connection, id: &str) -> Result<DelegationView, String> {
    let row = load_delegation(db, id)?;
    let transcript = if row.kind == "discussion" {
        discussion_transcript(db, id)
            .ok()
            .filter(|text| !text.is_empty())
    } else {
        None
    };
    Ok(DelegationView {
        id: row.id,
        session_id: row.session_id,
        kind: row.kind.clone(),
        from_agent_id: row.from_agent_id,
        to_agent_id: row.to_agent_id,
        brief: row.brief,
        status: row.status,
        result: row.result,
        after_id: row.after_id,
        created_at: db
            .query_row(
                "SELECT created_at FROM delegations WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .unwrap_or_default(),
        participants: parse_participants(row.participants.as_deref()),
        next_agent_id: row.next_agent_id,
        transcript,
    })
}

fn ensure_run_open(run: &RunRow) -> Result<(), String> {
    if run.status == "queued" || run.status == "running" {
        return Ok(());
    }
    if run.kind == "nudge" {
        return Ok(());
    }
    Err(tr!("运行已经结束，不能再派活。等下一轮被叫醒后再派。"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn seed() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES
               ('lead', 'Lead', '', '负责统筹', '', 'cursor', 'auto', 1),
               ('member', 'Member', '', '实现', '', 'cursor', 'auto', 1),
               ('reviewer', 'Reviewer', '', '审查', '', 'cursor', 'auto', 1),
               ('helper', 'Helper', '', '协助', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('s', 'S', 'agent', 'lead', 'now', 'now');
             INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES ('u1', 's', 'user', '把按钮样式改一下', 'now');
             INSERT INTO agent_runs
               (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode, kind, root_run_id, batch_id)
             VALUES ('lead-run', 's', 'lead', 'cursor', '把按钮样式改一下', 'running', 'now', 'auto', 'user', 'lead-run', 'lead-run');",
        )
        .unwrap();
        db
    }

    fn seed_squad(db: &Connection) {
        db.execute_batch(
            "INSERT INTO squads (id, name, description, instructions, leader_agent_id)
             VALUES ('squad', '审查小队', '审查改动', '', 'reviewer');
             INSERT INTO squad_members (squad_id, agent_id)
             VALUES ('squad', 'reviewer'), ('squad', 'member');",
        )
        .unwrap();
    }

    fn mention_outcome(db: &Connection, kind: &str, target_id: &str) -> String {
        db.query_row(
            "SELECT COALESCE(outcome, '') FROM message_mentions WHERE kind=?1 AND target_id=?2",
            params![kind, target_id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn finish(db: &Connection, run_id: &str, status: &str, output: &str) -> FinishOutcome {
        db.execute(
            "UPDATE agent_runs SET status=?1, completed_at='now' WHERE id=?2",
            params![status, run_id],
        )
        .unwrap();
        on_run_finished(db, run_id, status, output, None, "now").unwrap()
    }

    fn child_run(db: &Connection, delegation_id: &str) -> String {
        db.query_row(
            "SELECT id FROM agent_runs WHERE delegation_id=?1
             ORDER BY CASE status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 ELSE 2 END, rowid DESC
             LIMIT 1",
            [delegation_id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn results_for_root(db: &Connection, root_run_id: &str) -> String {
        db.query_row(
            "SELECT id FROM agent_runs
             WHERE kind='results' AND root_run_id=?1 AND status='queued'
             ORDER BY rowid DESC LIMIT 1",
            [root_run_id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn queued_kind(db: &Connection, kind: &str) -> Vec<String> {
        db.prepare(
            "SELECT id FROM agent_runs WHERE kind=?1 AND status='queued' ORDER BY created_at",
        )
        .unwrap()
        .query_map([kind], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
    }

    #[test]
    fn lead_can_go_back_to_an_earlier_member() {
        let db = seed();
        let first = delegate(&db, "lead-run", "member", "先做", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        let member_run = child_run(&db, &first.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&member_run],
        )
        .unwrap();
        finish(&db, &member_run, "completed", "做完了");
        let results = queued_kind(&db, "results");
        assert_eq!(results.len(), 1);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&results[0]],
        )
        .unwrap();
        prepare_run_start(&db, &results[0], "now").unwrap();
        let review = delegate(&db, &results[0], "reviewer", "审一下", None, "now").unwrap();
        finish(&db, &results[0], "completed", "请审查");
        let review_run = child_run(&db, &review.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&review_run],
        )
        .unwrap();
        finish(&db, &review_run, "completed", "不通过");
        let results = queued_kind(&db, "results");
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&results[0]],
        )
        .unwrap();
        prepare_run_start(&db, &results[0], "now").unwrap();
        delegate(&db, &results[0], "member", "按意见改", None, "now").unwrap();
    }

    #[test]
    fn nested_results_return_to_the_lead() {
        let db = seed();
        let first = delegate(&db, "lead-run", "member", "去做", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        let member_run = child_run(&db, &first.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&member_run],
        )
        .unwrap();
        let nested = delegate(&db, &member_run, "helper", "帮一把", None, "now").unwrap();
        finish(&db, &member_run, "completed", "等协助");
        let helper_run = child_run(&db, &nested.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&helper_run],
        )
        .unwrap();
        finish(&db, &helper_run, "completed", "协助完成");
        let member_results = queued_kind(&db, "results");
        assert_eq!(member_results.len(), 1);
        let agent: String = db
            .query_row(
                "SELECT agent_id FROM agent_runs WHERE id=?1",
                [&member_results[0]],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(agent, "member");
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&member_results[0]],
        )
        .unwrap();
        prepare_run_start(&db, &member_results[0], "now").unwrap();
        finish(&db, &member_results[0], "completed", "汇总协助结果");
        let lead_results = queued_kind(&db, "results");
        assert_eq!(lead_results.len(), 1);
        let agent: String = db
            .query_row(
                "SELECT agent_id FROM agent_runs WHERE id=?1",
                [&lead_results[0]],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(agent, "lead");
    }

    #[test]
    fn parallel_finish_wakes_the_lead_once() {
        let db = seed();
        let a = delegate(&db, "lead-run", "member", "做 A", None, "now").unwrap();
        let b = delegate(&db, "lead-run", "reviewer", "做 B", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        let run_b = child_run(&db, &b.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_b],
        )
        .unwrap();
        finish(&db, &run_b, "completed", "B 好了");
        assert!(queued_kind(&db, "results").is_empty());
        let run_a = child_run(&db, &a.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_a],
        )
        .unwrap();
        finish(&db, &run_a, "completed", "A 好了");
        let results = queued_kind(&db, "results");
        assert_eq!(results.len(), 1);
        let assignment = prepare_run_start(&db, &results[0], "now").unwrap();
        assert!(assignment.contains("A 好了"));
        assert!(assignment.contains("B 好了"));
    }

    #[test]
    fn later_question_gets_its_own_results_run() {
        let db = seed();
        let a = delegate(&db, "lead-run", "member", "做 A", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "先派 A");
        let run_a = child_run(&db, &a.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_a],
        )
        .unwrap();
        finish(&db, &run_a, "completed", "A 好了");
        assert_eq!(queued_kind(&db, "results").len(), 1);
        db.execute(
            "INSERT INTO agent_runs
               (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode, kind, root_run_id, batch_id)
             VALUES ('lead-2', 's', 'lead', 'cursor', '再派', 'running', 'now', 'auto', 'user', 'lead-2', 'lead-2')",
            [],
        )
        .unwrap();
        let b = delegate(&db, "lead-2", "reviewer", "做 B", None, "now").unwrap();
        finish(&db, "lead-2", "completed", "再派 B");
        let run_b = child_run(&db, &b.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_b],
        )
        .unwrap();
        finish(&db, &run_b, "completed", "B 好了");
        let results = queued_kind(&db, "results");
        assert_eq!(results.len(), 2);
        let first = results_for_root(&db, "lead-run");
        let second = results_for_root(&db, "lead-2");
        let first_assignment = prepare_run_start(&db, &first, "now").unwrap();
        let second_assignment = prepare_run_start(&db, &second, "now").unwrap();
        assert!(first_assignment.contains("A 好了"));
        assert!(!first_assignment.contains("B 好了"));
        assert!(second_assignment.contains("B 好了"));
        assert!(!second_assignment.contains("A 好了"));
        assert!(second_assignment.contains("再派"));
        assert!(!second_assignment.contains("把按钮样式改一下"));
    }

    #[test]
    fn failed_results_retry_stays_on_the_original_question() {
        let db = seed();
        let a = delegate(&db, "lead-run", "member", "发布", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        let run_a = child_run(&db, &a.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_a],
        )
        .unwrap();
        finish(&db, &run_a, "completed", "中台已经发到 SIT");
        let first_results = results_for_root(&db, "lead-run");
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&first_results],
        )
        .unwrap();
        let first_assignment = prepare_run_start(&db, &first_results, "now").unwrap();
        assert!(first_assignment.contains("中台已经发到 SIT"));
        finish(&db, &first_results, "failed", "和 Cursor 的连接中断了");
        let retry = results_for_root(&db, "lead-run");
        assert_ne!(retry, first_results);

        db.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES ('u2', 's', 'user', '查一下 CorpApplyAuth', 'later')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO agent_runs
               (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode, kind, root_run_id, batch_id)
             VALUES ('lead-2', 's', 'lead', 'cursor', '查一下 CorpApplyAuth', 'running', 'later', 'auto', 'user', 'lead-2', 'lead-2')",
            [],
        )
        .unwrap();
        let b = delegate(&db, "lead-2", "reviewer", "查日志", None, "later").unwrap();
        finish(&db, "lead-2", "completed", "已派出");
        let run_b = child_run(&db, &b.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_b],
        )
        .unwrap();
        finish(&db, &run_b, "completed", "日志还没查完");
        let later = results_for_root(&db, "lead-2");
        let later_assignment = prepare_run_start(&db, &later, "now").unwrap();
        assert!(later_assignment.contains("日志还没查完"));
        assert!(!later_assignment.contains("中台已经发到 SIT"));
        assert!(later_assignment.contains("查一下 CorpApplyAuth"));
        assert!(!later_assignment.contains("把按钮样式改一下"));

        let retry_assignment = prepare_run_start(&db, &retry, "now").unwrap();
        assert!(retry_assignment.contains("中台已经发到 SIT"));
        assert!(!retry_assignment.contains("日志还没查完"));
        assert!(retry_assignment.contains("把按钮样式改一下"));
        assert!(!retry_assignment.contains("查一下 CorpApplyAuth"));
    }

    #[test]
    fn second_results_failure_does_not_retry_again() {
        let db = seed();
        let a = delegate(&db, "lead-run", "member", "去做", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        let run = child_run(&db, &a.id);
        db.execute("UPDATE agent_runs SET status='running' WHERE id=?1", [&run])
            .unwrap();
        finish(&db, &run, "completed", "做完了");
        let first = results_for_root(&db, "lead-run");
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&first],
        )
        .unwrap();
        prepare_run_start(&db, &first, "now").unwrap();
        finish(&db, &first, "failed", "第一次中断");
        let retry = results_for_root(&db, "lead-run");
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&retry],
        )
        .unwrap();
        prepare_run_start(&db, &retry, "now").unwrap();
        finish(&db, &retry, "failed", "第二次中断");
        assert!(queued_kind(&db, "results").is_empty());
        let delivered: Option<String> = db
            .query_row(
                "SELECT delivered_run_id FROM delegations WHERE id=?1",
                [&a.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(delivered.is_none());
    }

    #[test]
    fn failure_timeout_and_restart_still_wake_the_lead() {
        for status in ["failed", "failed", "failed"] {
            let db = seed();
            let order = delegate(&db, "lead-run", "member", "去做", None, "now").unwrap();
            finish(&db, "lead-run", "completed", "已派出");
            let run = child_run(&db, &order.id);
            db.execute("UPDATE agent_runs SET status='running' WHERE id=?1", [&run])
                .unwrap();
            finish(&db, &run, status, "");
            assert_eq!(queued_kind(&db, "results").len(), 1);
        }
    }

    #[test]
    fn after_passes_result_or_cancels_when_prior_failed() {
        let db = seed();
        let a = delegate(&db, "lead-run", "member", "做 A", None, "now").unwrap();
        let b = delegate(&db, "lead-run", "reviewer", "看 A", Some(&a.id), "now").unwrap();
        assert_eq!(b.status, "blocked");
        finish(&db, "lead-run", "completed", "已派出");
        let run_a = child_run(&db, &a.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_a],
        )
        .unwrap();
        finish(&db, &run_a, "completed", "A 的结果");
        let run_b = child_run(&db, &b.id);
        let assignment: String = db
            .query_row(
                "SELECT assignment FROM agent_runs WHERE id=?1",
                [&run_b],
                |row| row.get(0),
            )
            .unwrap();
        assert!(assignment.contains("A 的结果"));

        let db = seed();
        let a = delegate(&db, "lead-run", "member", "做 A", None, "now").unwrap();
        let b = delegate(&db, "lead-run", "reviewer", "看 A", Some(&a.id), "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        let run_a = child_run(&db, &a.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&run_a],
        )
        .unwrap();
        finish(&db, &run_a, "failed", "");
        let status: String = db
            .query_row(
                "SELECT status FROM delegations WHERE id=?1",
                [&b.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "cancelled");
    }

    #[test]
    fn results_turn_stays_lead_and_can_delegate_again() {
        let db = seed();
        let a = delegate(&db, "lead-run", "member", "去做", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        let run = child_run(&db, &a.id);
        db.execute("UPDATE agent_runs SET status='running' WHERE id=?1", [&run])
            .unwrap();
        finish(&db, &run, "completed", "做完了");
        let results = queued_kind(&db, "results");
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&results[0]],
        )
        .unwrap();
        assert!(is_lead(&db, "s", "lead").unwrap());
        delegate(&db, &results[0], "reviewer", "再审", None, "now").unwrap();
        finish(&db, &results[0], "completed", "请审查");
        let audience: String = db
            .query_row(
                "SELECT audience_type FROM messages WHERE id=?1",
                [format!("run:{}", results[0])],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audience, "user");
    }

    #[test]
    fn cycle_depth_and_batch_limits_are_rejected() {
        let db = seed();
        let first = delegate(&db, "lead-run", "member", "去做", None, "now").unwrap();
        let member_run = child_run(&db, &first.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&member_run],
        )
        .unwrap();
        assert!(delegate(&db, &member_run, "lead", "回去", None, "now")
            .unwrap_err()
            .contains("等你"));
        let nested = delegate(&db, &member_run, "helper", "协助", None, "now").unwrap();
        let helper_run = child_run(&db, &nested.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&helper_run],
        )
        .unwrap();
        assert!(delegate(&db, &helper_run, "reviewer", "再派", None, "now")
            .unwrap_err()
            .contains("层"));
        for index in 0..8 {
            let _ = delegate(
                &db,
                "lead-run",
                "reviewer",
                &format!("第 {index} 张"),
                None,
                "now",
            );
        }
        assert!(delegate(&db, "lead-run", "reviewer", "再一张", None, "now")
            .unwrap_err()
            .contains("最多"));
    }

    #[test]
    fn mention_do_is_nudged_then_dispatched_and_ref_is_rejected() {
        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "do".into(),
            }],
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "我自己做完了");
        let nudges = queued_kind(&db, "nudge");
        assert_eq!(nudges.len(), 1);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&nudges[0]],
        )
        .unwrap();
        finish(&db, &nudges[0], "completed", "还是自己做");
        let dispatched: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM delegations WHERE to_agent_id='member'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(dispatched, 1);

        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "ref".into(),
            }],
        )
        .unwrap();
        assert!(delegate(&db, "lead-run", "member", "去做", None, "now")
            .unwrap_err()
            .contains("仅参考"));
    }

    #[test]
    fn mention_auto_nudges_then_stays_unused() {
        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "auto".into(),
            }],
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "我自己做完了");
        let nudges = queued_kind(&db, "nudge");
        assert_eq!(nudges.len(), 1);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&nudges[0]],
        )
        .unwrap();
        finish(&db, &nudges[0], "completed", "这次先不派");
        assert!(queued_kind(&db, "nudge").is_empty());
        assert_eq!(mention_outcome(&db, "agent", "member"), "unused");
        let dispatched: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM delegations WHERE to_agent_id='member'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(dispatched, 0);
    }

    #[test]
    fn mention_ref_does_not_nudge() {
        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "ref".into(),
            }],
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "只参考，不派人");
        assert!(queued_kind(&db, "nudge").is_empty());
    }

    #[test]
    fn mentioning_the_owner_does_not_nudge() {
        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "lead".into(),
                intent: "do".into(),
            }],
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "我就是负责人");
        assert!(queued_kind(&db, "nudge").is_empty());
        assert_eq!(mention_outcome(&db, "agent", "lead"), "unused");
    }

    #[test]
    fn dispatching_the_mentioned_agent_skips_nudge() {
        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "do".into(),
            }],
        )
        .unwrap();
        delegate(&db, "lead-run", "member", "按点名去做", None, "now").unwrap();
        finish(&db, "lead-run", "completed", "已派出");
        assert!(queued_kind(&db, "nudge").is_empty());
        assert_eq!(mention_outcome(&db, "agent", "member"), "dispatched");
    }

    #[test]
    fn reference_settles_an_auto_mention() {
        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "auto".into(),
            }],
        )
        .unwrap();
        reference(&db, "lead-run", "member", "这次只对照他的说明", "now").unwrap();
        finish(&db, "lead-run", "completed", "已说明为何不派");
        assert!(queued_kind(&db, "nudge").is_empty());
        assert_eq!(mention_outcome(&db, "agent", "member"), "referenced");
    }

    #[test]
    fn unknown_mention_intent_is_stored_as_auto() {
        let db = seed();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "later".into(),
            }],
        )
        .unwrap();
        let intent: String = db
            .query_row(
                "SELECT intent FROM message_mentions WHERE target_id='member'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(intent, "auto");
    }

    #[test]
    fn plan_mode_does_not_nudge_mentions() {
        let db = seed();
        db.execute("UPDATE agent_runs SET mode='plan' WHERE id='lead-run'", [])
            .unwrap();
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "agent".into(),
                id: "member".into(),
                intent: "do".into(),
            }],
        )
        .unwrap();
        assert!(delegate(&db, "lead-run", "member", "去做", None, "now").is_err());
        finish(&db, "lead-run", "completed", "先出计划");
        assert!(queued_kind(&db, "nudge").is_empty());
    }

    #[test]
    fn squad_chat_owner_is_the_leader() {
        let db = seed();
        seed_squad(&db);
        db.execute(
            "INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('squad-chat', '小队', 'squad', 'squad', 'now', 'now')",
            [],
        )
        .unwrap();
        assert_eq!(
            owner_of(&db, "squad-chat").unwrap().as_deref(),
            Some("reviewer")
        );
        assert!(is_lead(&db, "squad-chat", "reviewer").unwrap());
        assert!(!is_lead(&db, "squad-chat", "member").unwrap());
        assert!(!is_lead(&db, "squad-chat", "lead").unwrap());
    }

    #[test]
    fn delegate_accepts_squad_id_and_name() {
        let db = seed();
        seed_squad(&db);
        let by_id = delegate(&db, "lead-run", "squad", "请小队审查", None, "now").unwrap();
        assert_eq!(by_id.to_agent_id.as_deref(), Some("reviewer"));
        let by_name = delegate(&db, "lead-run", "审查小队", "再看一眼", None, "now").unwrap();
        assert_eq!(by_name.to_agent_id.as_deref(), Some("reviewer"));
    }

    #[test]
    fn squad_mention_auto_nudges_the_leader() {
        let db = seed();
        seed_squad(&db);
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "squad".into(),
                id: "squad".into(),
                intent: "auto".into(),
            }],
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "我自己做完了");
        let nudges = queued_kind(&db, "nudge");
        assert_eq!(nudges.len(), 1);
        let assignment: String = db
            .query_row(
                "SELECT assignment FROM agent_runs WHERE id=?1",
                [&nudges[0]],
                |row| row.get(0),
            )
            .unwrap();
        assert!(assignment.contains("reviewer"));
    }

    #[test]
    fn squad_mention_do_dispatches_to_the_leader() {
        let db = seed();
        seed_squad(&db);
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "squad".into(),
                id: "squad".into(),
                intent: "do".into(),
            }],
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "我自己做完了");
        let nudges = queued_kind(&db, "nudge");
        assert_eq!(nudges.len(), 1);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&nudges[0]],
        )
        .unwrap();
        finish(&db, &nudges[0], "completed", "还是自己做");
        let to_agent: String = db
            .query_row(
                "SELECT to_agent_id FROM delegations WHERE kind='task'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(to_agent, "reviewer");
        assert_eq!(mention_outcome(&db, "squad", "squad"), "dispatched");
    }

    #[test]
    fn squad_mention_ref_blocks_the_leader() {
        let db = seed();
        seed_squad(&db);
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "squad".into(),
                id: "squad".into(),
                intent: "ref".into(),
            }],
        )
        .unwrap();
        assert!(delegate(&db, "lead-run", "reviewer", "去做", None, "now")
            .unwrap_err()
            .contains("仅参考"));
        assert!(delegate(&db, "lead-run", "squad", "去做", None, "now")
            .unwrap_err()
            .contains("仅参考"));
        finish(&db, "lead-run", "completed", "只参考小队意见");
        assert!(queued_kind(&db, "nudge").is_empty());
    }

    #[test]
    fn reference_settles_a_squad_auto_mention() {
        let db = seed();
        seed_squad(&db);
        record_mentions(
            &db,
            "u1",
            &[MentionInput {
                kind: "squad".into(),
                id: "squad".into(),
                intent: "auto".into(),
            }],
        )
        .unwrap();
        reference(&db, "lead-run", "squad", "这次只对照小队说明", "now").unwrap();
        finish(&db, "lead-run", "completed", "已说明为何不派");
        assert!(queued_kind(&db, "nudge").is_empty());
        assert_eq!(mention_outcome(&db, "squad", "squad"), "referenced");
    }

    #[test]
    fn user_stop_does_not_enqueue_new_runs() {
        let db = seed();
        delegate(&db, "lead-run", "member", "去做", None, "now").unwrap();
        cancel_session(&db, "s", "now").unwrap();
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE status IN ('queued', 'running')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 0);
        let results: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE kind='results'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(results, 0);
    }

    #[test]
    fn discussion_stops_at_limit_or_without_next() {
        let db = seed();
        let discussion = discuss(
            &db,
            "lead-run",
            "member,reviewer",
            "怎么改按钮",
            Some(2),
            "now",
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "去讨论");
        let first = child_run(&db, &discussion.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&first],
        )
        .unwrap();
        finish(&db, &first, "completed", "我觉得加大");
        let status: String = db
            .query_row(
                "SELECT status FROM delegations WHERE id=?1",
                [&discussion.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "done");

        let db = seed();
        let discussion = discuss(
            &db,
            "lead-run",
            "member,reviewer",
            "怎么改按钮",
            Some(2),
            "now",
        )
        .unwrap();
        finish(&db, "lead-run", "completed", "去讨论");
        let first = child_run(&db, &discussion.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&first],
        )
        .unwrap();
        next_speaker(&db, &first, "reviewer").unwrap();
        finish(&db, &first, "completed", "我觉得加大");
        let second = child_run(&db, &discussion.id);
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id=?1",
            [&second],
        )
        .unwrap();
        next_speaker(&db, &second, "member").unwrap();
        finish(&db, &second, "completed", "同意");
        let turns: i64 = db
            .query_row(
                "SELECT turns_used FROM delegations WHERE id=?1",
                [&discussion.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(turns, 2);
        let status: String = db
            .query_row(
                "SELECT status FROM delegations WHERE id=?1",
                [&discussion.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "done");
    }
}

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    conversation::{self, CONTINUE_ASSIGNMENT},
    models::RunMode,
    ops::run::{self, Enqueue},
    session,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeResult {
    pub session_id: String,
    pub run_id: String,
    pub conversation_id: String,
    pub runtime_id: String,
    pub assignment: String,
}

pub fn resume(
    db: &Connection,
    session_id: &str,
    assignment: Option<&str>,
) -> Result<ResumeResult, String> {
    let assignment = assignment
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(CONTINUE_ASSIGNMENT);
    let project_ids = session::linked_project_ids(db, session_id)?;
    session::ensure_session_idle(db, session_id)?;
    let (target_type, target_id): (String, String) = db
        .query_row(
            "SELECT target_type, target_id FROM chat_sessions WHERE id=?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| tr!("聊天不存在"))?;
    if target_type != "agent" {
        return Err(tr!("只能继续单个智能体的会话"));
    }
    let runtime_id: String = db
        .query_row(
            "SELECT runtime_id FROM agents WHERE id=?1",
            [&target_id],
            |row| row.get(0),
        )
        .map_err(|_| tr!("智能体不存在"))?;
    if !conversation::resumes_via_cli(&runtime_id) {
        return Err(tr!(
            "这个运行时不能 resume。目前只有 Cursor 和 Claude 可以接着上次的任务。"
        ));
    }
    let conversation_id = conversation::load_id(db, session_id, &target_id, &runtime_id)?
        .ok_or_else(|| tr!("没有可继续的会话。上次运行还没留下 conversation id。"))?;
    let now = chrono::Utc::now().to_rfc3339();
    let message_id = Uuid::new_v4().to_string();
    let turn_id = (!project_ids.is_empty()).then(|| Uuid::new_v4().to_string());
    if let Some(turn_id) = &turn_id {
        let seq: u32 = db
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM agent_turns WHERE session_id=?1",
                [session_id],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        db.execute(
            "INSERT INTO agent_turns
             (id, session_id, seq, user_message_id, status, created_at)
             VALUES (?1, ?2, ?3, ?4, 'running', ?5)",
            params![turn_id, session_id, seq, message_id, now],
        )
        .map_err(|error| error.to_string())?;
    }
    db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, target_type, target_id, created_at)
         VALUES (?1, ?2, ?3, 'user', ?4, 'agent', ?5, ?6)",
        params![message_id, session_id, turn_id, assignment, target_id, now],
    )
    .map_err(|error| error.to_string())?;
    let run_id = run::enqueue(
        db,
        Enqueue {
            session_id,
            turn_id: turn_id.as_deref(),
            agent_id: &target_id,
            parent_run_id: None,
            assignment,
            status: "queued",
            now: &now,
            mode: crate::models::RunMode::Auto,
        },
    )?;
    Ok(ResumeResult {
        session_id: session_id.to_string(),
        run_id,
        conversation_id,
        runtime_id,
        assignment: assignment.to_string(),
    })
}

const MAX_INTERIM_REPLIES: i64 = 50;

#[derive(Debug)]
pub struct InterimReply {
    pub message_id: String,
    pub session_id: String,
    pub leader_run_id: Option<String>,
    pub leader_agent_id: Option<String>,
    /// 这次新排了一轮负责人。已经有排队中的后续 run 时为 false，调用方不要再派一次。
    pub enqueued: bool,
}

/// 中途一句话交给谁。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyDelivery {
    /// 告诉负责人，并排一轮让他决定要不要接话。
    Notify,
    /// 写给用户，放在卡片外面。
    Outside,
    /// 留在卡片里，不 @、不叫醒负责人。
    Comment,
}

/// 运行中的成员写一条中途进展。
/// `Outside` 直接写给用户；`Comment` 只留在卡片里。叫起另一个人用 `assign_to`，不从正文里认 @。
pub fn reply(
    db: &Connection,
    run_id: &str,
    text: &str,
    now: &str,
    delivery: ReplyDelivery,
) -> Result<InterimReply, String> {
    let text: String = text.trim().chars().take(8_000).collect();
    if text.is_empty() {
        return Err(tr!("缺少 --text"));
    }
    let (session_id, turn_id, agent_id, status, parent_run_id): (
        String,
        Option<String>,
        String,
        String,
        Option<String>,
    ) = db
        .query_row(
            "SELECT session_id, turn_id, agent_id, status, parent_run_id FROM agent_runs WHERE id=?1",
            [run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .map_err(|_| tr!("这条运行不存在"))?;
    if status != "queued" && status != "running" {
        return Err(tr!("运行已经结束，不能再回报进展"));
    }
    let interim: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND id != ?2 AND message_kind IN ('message', 'card_note')",
            params![run_id, format!("run:{run_id}")],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if interim >= MAX_INTERIM_REPLIES {
        return Err(tr!("这条运行的中途回报已达上限"));
    }
    let parent: Option<(String, Option<String>)> = parent_run_id
        .as_deref()
        .map(|parent_id| {
            db.query_row(
                "SELECT agent_id, parent_run_id FROM agent_runs WHERE id=?1",
                [parent_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|error| error.to_string())
        })
        .transpose()?;
    let (audience_type, audience_id, message_kind) = match delivery {
        ReplyDelivery::Outside => ("user", None, "message"),
        ReplyDelivery::Comment => match &parent {
            Some((leader_id, _)) => ("agent", Some(leader_id.clone()), "card_note"),
            None => ("user", None, "card_note"),
        },
        ReplyDelivery::Notify => match &parent {
            Some((leader_id, _)) => ("agent", Some(leader_id.clone()), "message"),
            None => ("user", None, "message"),
        },
    };
    let message_id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, run_id, agent_id, audience_type, audience_id, message_kind, created_at)
         VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            message_id,
            session_id,
            turn_id,
            text,
            run_id,
            agent_id,
            audience_type,
            audience_id,
            message_kind,
            now
        ],
    )
    .map_err(|error| error.to_string())?;

    Ok(InterimReply {
        message_id,
        session_id,
        leader_run_id: None,
        leader_agent_id: None,
        enqueued: false,
    })
}

#[derive(Debug)]
pub struct AssignmentSend {
    pub message_id: String,
    pub session_id: String,
    pub run_id: String,
    pub agent_id: String,
}

/// 智能体指定对方，把这段要求单独发成卡片并叫起对方。不改本轮回复正文。
pub fn assign_to(
    db: &Connection,
    run_id: &str,
    target: &str,
    text: &str,
    now: &str,
) -> Result<AssignmentSend, String> {
    let instruction: String = text.trim().chars().take(8_000).collect();
    if instruction.is_empty() {
        return Err(tr!("缺少 --text"));
    }
    if crate::executor::assignment_text_is_declination(&instruction) {
        return Err(tr!("这句是不回复的套话，没有发出去"));
    }
    let (session_id, turn_id, agent_id, status, parent_run_id, mode): (
        String,
        Option<String>,
        String,
        String,
        Option<String>,
        String,
    ) = db
        .query_row(
            "SELECT session_id, turn_id, agent_id, status, parent_run_id, mode FROM agent_runs WHERE id=?1",
            [run_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .map_err(|_| tr!("这条运行不存在"))?;
    if status != "queued" && status != "running" {
        return Err(tr!("运行已经结束，不能再回报进展"));
    }
    if mode == "plan" || crate::plan::latest_awaiting_plan(db, &session_id)?.is_some() {
        return Err(tr!("规划时不能派活"));
    }
    if crate::workflow::is_plain_agent_node_session(db, &session_id) {
        return Err(tr!("工作流节点里不能派活"));
    }
    let target_id = resolve_agent(db, target.trim())?;
    if target_id == agent_id {
        return Err(tr!("不能把卡片发给自己"));
    }
    let counterpart: Option<String> = parent_run_id.as_deref().and_then(|id| {
        db.query_row("SELECT agent_id FROM agent_runs WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .ok()
    });
    let mut ancestors = HashSet::new();
    ancestors.insert(agent_id.clone());
    let mut seen_runs = HashSet::new();
    let mut cursor = parent_run_id.clone();
    while let Some(id) = cursor {
        if !seen_runs.insert(id.clone()) {
            break;
        }
        let row: (String, Option<String>) = db
            .query_row(
                "SELECT agent_id, parent_run_id FROM agent_runs WHERE id=?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|error| error.to_string())?;
        ancestors.insert(row.0);
        cursor = row.1;
    }
    let same_card = counterpart.as_ref() == Some(&target_id);
    if !same_card && ancestors.contains(&target_id) {
        return Err(tr!("不能跳过中间的人，直接叫更上面的人"));
    }
    let message_id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO messages
         (id, session_id, turn_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
         VALUES (?1, ?2, ?3, 'assistant', ?4, ?5, 'agent', ?6, 'assignment', ?7)",
        params![
            message_id,
            session_id,
            turn_id,
            instruction,
            agent_id,
            target_id,
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    let assignment = handoff_prompt(same_card, &instruction);
    let child_id = run::enqueue(
        db,
        Enqueue {
            session_id: &session_id,
            turn_id: turn_id.as_deref(),
            agent_id: &target_id,
            parent_run_id: Some(run_id),
            assignment: &assignment,
            status: "queued",
            now,
            mode: RunMode::Agent,
        },
    )?;
    Ok(AssignmentSend {
        message_id,
        session_id,
        run_id: child_id,
        agent_id: target_id,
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

fn handoff_prompt(same_card: bool, instruction: &str) -> String {
    if same_card {
        return tr!(
            "这是同一张卡片里的下一条消息。对方发给你：\n\n{instruction}\n\n要对方继续，用 `multara session reply --to <对方id> --text \"…\"`。不发送就不会再叫起对方。只在卡片里留一句、不叫对方，用 `multara session reply --comment --text \"…\"`。要给用户的话，调用 `multara session reply --outside --text \"...\"`。",
            instruction = instruction
        );
    }
    format!(
        "{}\n\n{}\n\n{}\n{instruction}",
        tr!("你在这张卡片里接手这件事。按下面的要求做，把结果写在回复正文里。不要再调用 session reply 把同一段结论发一遍。"),
        tr!("这张卡片是你和对方的一段对话。要对方继续，用 `multara session reply --to <对方id> --text \"…\"`。不发送就不会叫起对方。只在卡片里留一句、不叫对方，用 `multara session reply --comment --text \"…\"`。正在查、正在跑命令、还在看，都不要发。"),
        tr!("对方的要求："),
    )
}

#[cfg(test)]
mod tests {
    use super::{resume, ReplyDelivery};
    use rusqlite::Connection;

    #[test]
    fn resume_is_independent_of_other_tabs_but_not_its_own_active_run() {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO projects (id, name, created_at, opened_at)
             VALUES ('project', 'Project', 'now', 'now');
             INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('agent', 'Agent', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions
               (id, project_id, title, target_type, target_id, created_at, updated_at)
             VALUES
               ('first', 'project', 'First', 'agent', 'agent', 'now', 'now'),
               ('second', 'project', 'Second', 'agent', 'agent', 'now', 'now');
             INSERT INTO agent_runs
               (id, session_id, agent_id, runtime_id, assignment, status, created_at)
             VALUES ('other-run', 'first', 'agent', 'cursor', 'Work', 'running', 'now');",
        )
        .unwrap();
        crate::conversation::save_id(&db, "second", "agent", "cursor", "saved-chat").unwrap();

        let result = resume(&db, "second", Some("Continue second")).unwrap();
        assert_eq!(result.session_id, "second");
        assert_eq!(result.conversation_id, "saved-chat");
        assert_eq!(result.assignment, "Continue second");
        let status: String = db
            .query_row(
                "SELECT status FROM agent_runs WHERE id=?1",
                [&result.run_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "queued");
        assert!(resume(&db, "second", None)
            .unwrap_err()
            .contains("当前会话"));
        let messages: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE session_id='second'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(messages, 1);
    }

    fn seed_assignment() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES
               ('lead', 'Lead', '', '', '', 'cursor', 'auto', 1),
               ('member', 'Member', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions
               (id, title, target_type, target_id, created_at, updated_at)
             VALUES
               ('s', 'S', 'agent', 'lead', 'now', 'now'),
               ('other', 'O', 'agent', 'lead', 'now', 'now');
             INSERT INTO agent_runs
               (id, session_id, turn_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES
               ('parent', 's', 'turn-1', 'lead', 'cursor', 'ask', 'completed', 'now', 'auto'),
               ('child', 's', 'turn-1', 'member', 'cursor', 'do', 'running', 'now', 'auto');
             UPDATE agent_runs SET parent_run_id='parent' WHERE id='child';",
        )
        .unwrap();
        db
    }

    #[test]
    fn interim_reply_with_a_mention_does_not_open_a_card() {
        let db = seed_assignment();
        let result = super::reply(
            &db,
            "child",
            "@Lead 已提交，还在等",
            "2026-01-01T00:00:01+00:00",
            ReplyDelivery::Notify,
        )
        .unwrap();
        assert!(!result.enqueued);
        assert!(result.leader_run_id.is_none());
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE status='queued'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 0);
        let assignments: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE message_kind='assignment'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(assignments, 0);
    }

    #[test]
    fn assign_to_opens_a_card_and_wakes_the_named_agent() {
        let db = seed_assignment();
        db.execute(
            "UPDATE agent_runs SET status='running' WHERE id='parent'",
            [],
        )
        .unwrap();
        let sent = super::assign_to(
            &db,
            "parent",
            "member",
            "查准入条件",
            "2026-01-01T00:00:02+00:00",
        )
        .unwrap();
        assert_eq!(sent.agent_id, "member");
        let (kind, content, audience): (String, String, String) = db
            .query_row(
                "SELECT message_kind, content, audience_id FROM messages WHERE id=?1",
                [&sent.message_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(kind, "assignment");
        assert_eq!(content, "查准入条件");
        assert_eq!(audience, "member");
        let (parent, assignment): (String, String) = db
            .query_row(
                "SELECT parent_run_id, assignment FROM agent_runs WHERE id=?1",
                [&sent.run_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(parent, "parent");
        assert!(assignment.contains("查准入条件"));
        assert!(assignment.contains("session reply --to"));
        let again = super::assign_to(
            &db,
            "parent",
            "Member",
            "再对一下日志",
            "2026-01-01T00:00:03+00:00",
        )
        .unwrap();
        assert_eq!(again.agent_id, "member");
        assert_ne!(again.run_id, sent.run_id);
    }

    #[test]
    fn assign_to_wakes_the_counterpart_on_the_same_card() {
        let db = seed_assignment();
        let sent = super::assign_to(
            &db,
            "child",
            "lead",
            "接着查前端为什么没带上 session",
            "2026-01-01T00:00:04+00:00",
        )
        .unwrap();
        assert_eq!(sent.agent_id, "lead");
        let assignment: String = db
            .query_row(
                "SELECT assignment FROM agent_runs WHERE id=?1",
                [&sent.run_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(assignment.contains("同一张卡片"));
        assert!(assignment.contains("接着查前端"));
        assert!(assignment.contains("不发送就不会再叫起对方"));
    }

    #[test]
    fn assign_to_rejects_self_declination_and_skipping_up() {
        let db = seed_assignment();
        db.execute(
            "INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('grand', 'Grand', '', '', '', 'cursor', 'auto', 1)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO agent_runs
               (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES ('grand-run', 's', 'grand', 'cursor', 'root', 'completed', 'now', 'agent')",
            [],
        )
        .unwrap();
        db.execute(
            "UPDATE agent_runs SET parent_run_id='grand-run' WHERE id='parent'",
            [],
        )
        .unwrap();
        assert!(super::assign_to(&db, "child", "member", "自己", "now")
            .unwrap_err()
            .contains("自己"));
        assert!(super::assign_to(&db, "child", "grand", "跳卡", "now")
            .unwrap_err()
            .contains("跳过"));
        assert!(
            super::assign_to(&db, "child", "member", "无补充，本轮不回复。", "now")
                .unwrap_err()
                .contains("套话")
        );
        db.execute("UPDATE agent_runs SET mode='plan' WHERE id='child'", [])
            .unwrap();
        assert!(
            super::assign_to(&db, "child", "lead", "规划里不要派", "now")
                .unwrap_err()
                .contains("规划")
        );
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE status='queued'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 0);
    }

    #[test]
    fn interim_reply_rejects_a_finished_run() {
        let db = seed_assignment();
        db.execute(
            "UPDATE agent_runs SET status='completed' WHERE id='child'",
            [],
        )
        .unwrap();
        assert!(
            super::reply(&db, "child", "晚了", "now", ReplyDelivery::Notify)
                .unwrap_err()
                .contains("已经结束")
        );
    }

    #[test]
    fn outside_reply_stays_with_the_user_and_does_not_queue_the_leader() {
        let db = seed_assignment();
        let result = super::reply(
            &db,
            "child",
            "文档已齐",
            "2026-01-01T00:00:04+00:00",
            ReplyDelivery::Outside,
        )
        .unwrap();
        assert!(!result.enqueued);
        assert!(result.leader_run_id.is_none());
        let audience: String = db
            .query_row(
                "SELECT audience_type FROM messages WHERE id=?1",
                [&result.message_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audience, "user");
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE status='queued'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 0);
    }

    #[test]
    fn comment_stays_on_the_card_and_does_not_queue_the_leader() {
        let db = seed_assignment();
        let result = super::reply(
            &db,
            "child",
            "还在对仓库",
            "2026-01-01T00:00:05+00:00",
            ReplyDelivery::Comment,
        )
        .unwrap();
        assert!(!result.enqueued);
        assert!(result.leader_run_id.is_none());
        let (kind, audience_type, audience_id): (String, String, String) = db
            .query_row(
                "SELECT message_kind, audience_type, audience_id FROM messages WHERE id=?1",
                [&result.message_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(kind, "card_note");
        assert_eq!(audience_type, "agent");
        assert_eq!(audience_id, "lead");
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE status='queued'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 0);
    }

    #[test]
    fn assign_to_can_bounce_the_same_card_many_times() {
        let db = seed_assignment();
        let mut run_id = "child".to_string();
        let mut speaker = "member";
        for hop in 1..=10 {
            let target = if speaker == "member" {
                "lead"
            } else {
                "member"
            };
            let sent = super::assign_to(
                &db,
                &run_id,
                target,
                &format!("第 {hop} 跳继续"),
                "2026-01-01T00:00:00+00:00",
            )
            .unwrap();
            assert_eq!(sent.agent_id, target, "hop {hop}");
            run_id = sent.run_id;
            speaker = target;
        }
    }
}

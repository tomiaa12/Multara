use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    conversation::{self, CONTINUE_ASSIGNMENT},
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

fn text_mentions_agent(text: &str, agent_id: &str, agent_name: &str) -> bool {
    if text.contains(&format!("mention://agent/{agent_id}")) {
        return true;
    }
    let name = agent_name.trim();
    if name.is_empty() {
        return false;
    }
    text.lines().any(|line| {
        let line = line.trim_start();
        line.strip_prefix('@')
            .is_some_and(|rest| rest.starts_with(name))
            || line
                .strip_prefix("[@")
                .is_some_and(|rest| rest.starts_with(name))
    })
}

/// 运行中的成员写一条中途进展。
/// `Notify` 在正文 @ 了对方时才叫起对方；`Outside` 直接写给用户；`Comment` 只留在卡片里。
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

    let (leader_run_id, leader_agent_id, enqueued) = if delivery != ReplyDelivery::Notify {
        (None, None, false)
    } else if let Some((leader_id, _)) = parent {
        let leader_name: String = db
            .query_row("SELECT name FROM agents WHERE id=?1", [&leader_id], |row| {
                row.get(0)
            })
            .unwrap_or_default();
        if !text_mentions_agent(&text, &leader_id, &leader_name) {
            (None, None, false)
        } else {
            let queued: Option<String> = db
                .query_row(
                    "SELECT id FROM agent_runs
                 WHERE session_id=?1 AND agent_id=?2 AND status='queued'
                 ORDER BY created_at LIMIT 1",
                    params![session_id, leader_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            if let Some(existing) = queued {
                (Some(existing), Some(leader_id), false)
            } else {
                let assignment = tr!(
                "这是同一张卡片里的下一条消息。对方 @ 了你：\n\n{text}\n\n要对方继续，另起一段 @ 对方，把要做的事写在这一段里。不 @ 就不会再叫起对方。只在卡片里留一句、不叫对方，用 `multara session reply --comment --text \"…\"`。要给用户的话，调用 `multara session reply --outside --text \"...\"`，自己的正文留空。",
                text = text
            );
                let id = run::enqueue(
                    db,
                    Enqueue {
                        session_id: &session_id,
                        turn_id: turn_id.as_deref(),
                        agent_id: &leader_id,
                        // 挂在队员这次 run 下面，收口时才能把负责人的话放回这张卡片。
                        parent_run_id: Some(run_id),
                        assignment: &assignment,
                        status: "queued",
                        now,
                        mode: crate::models::RunMode::Auto,
                    },
                )?;
                (Some(id), Some(leader_id), true)
            }
        }
    } else {
        (None, None, false)
    };

    Ok(InterimReply {
        message_id,
        session_id,
        leader_run_id,
        leader_agent_id,
        enqueued,
    })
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
    fn interim_reply_writes_a_message_and_queues_the_leader() {
        let db = seed_assignment();
        let result = super::reply(
            &db,
            "child",
            "@Lead 已提交，还在等",
            "2026-01-01T00:00:01+00:00",
            ReplyDelivery::Notify,
        )
        .unwrap();
        assert!(result.enqueued);
        assert_eq!(result.leader_agent_id.as_deref(), Some("lead"));
        let audience: String = db
            .query_row(
                "SELECT audience_id FROM messages WHERE id=?1",
                [&result.message_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audience, "lead");
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE agent_id='lead' AND status='queued' AND turn_id='turn-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 1);
        let assignment: String = db
            .query_row(
                "SELECT assignment FROM agent_runs WHERE id=?1",
                [result.leader_run_id.as_deref().unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert!(assignment.contains("@Lead 已提交，还在等"));
        assert!(assignment.contains("同一张卡片"));
        assert!(assignment.contains("不 @ 就不会再叫起对方"));
        let parent_run: String = db
            .query_row(
                "SELECT parent_run_id FROM agent_runs WHERE id=?1",
                [result.leader_run_id.as_deref().unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(parent_run, "child");
    }

    #[test]
    fn interim_reply_reuses_a_queued_leader_run_in_the_same_session() {
        let db = seed_assignment();
        db.execute(
            "INSERT INTO agent_runs
             (id, session_id, turn_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES ('queued-lead', 's', 'turn-1', 'lead', 'cursor', 'already', 'queued', 'now', 'auto')",
            [],
        )
        .unwrap();
        let result = super::reply(
            &db,
            "child",
            "@Lead 又有进展",
            "2026-01-01T00:00:02+00:00",
            ReplyDelivery::Notify,
        )
        .unwrap();
        assert!(!result.enqueued);
        assert_eq!(result.leader_run_id.as_deref(), Some("queued-lead"));
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE agent_id='lead' AND status='queued'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 1);
    }

    #[test]
    fn interim_reply_does_not_reuse_a_queued_run_in_another_session() {
        let db = seed_assignment();
        db.execute(
            "INSERT INTO agent_runs
             (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES ('elsewhere', 'other', 'lead', 'cursor', 'other', 'queued', 'now', 'auto')",
            [],
        )
        .unwrap();
        let result = super::reply(
            &db,
            "child",
            "@Lead 本会话的进展",
            "2026-01-01T00:00:03+00:00",
            ReplyDelivery::Notify,
        )
        .unwrap();
        assert!(result.enqueued);
        assert_ne!(result.leader_run_id.as_deref(), Some("elsewhere"));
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
}

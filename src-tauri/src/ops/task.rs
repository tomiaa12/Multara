use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::models::{RunMode, Task};

use super::{parse_task_status, require_agent, require_project};

pub struct CreateTaskInput<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub agent_id: &'a str,
    pub project_id: Option<&'a str>,
    pub project_ids: &'a [String],
    pub source_session_id: Option<&'a str>,
    /// 在普通会话（没有 task）里派活时，当前执行的负责人；用于写派活消息并在子任务收口后唤醒。
    pub origin_agent_id: Option<&'a str>,
    pub status: Option<&'a str>,
    pub parent_task_id: Option<&'a str>,
    pub requested_mode: RunMode,
}

const TASK_COLUMNS: &str = "t.id, t.session_id, t.title, t.description, t.agent_id, t.status,
                    t.created_at, t.updated_at, t.parent_task_id, t.labels_json, t.default_mode,
                    t.result_run_id, t.result_kind, t.result_reason, t.changed_file_count,
                    t.changed_files_json, t.review, t.origin_session_id, t.origin_agent_id, t.archived_at";

fn parse_labels(raw: String) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(&raw)
        .unwrap_or_default()
        .into_iter()
        .filter(|item| !item.trim().is_empty())
        .collect()
}

fn parse_changed_files(raw: String) -> Vec<crate::models::TaskChangedFile> {
    serde_json::from_str(&raw).unwrap_or_default()
}

fn map_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let status: String = row.get(5)?;
    Ok(Task {
        id: row.get(0)?,
        session_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        agent_id: row.get(4)?,
        status: super::parse_task_status(&status).unwrap_or("todo"),
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        parent_task_id: row.get(8)?,
        labels: parse_labels(row.get::<_, String>(9).unwrap_or_else(|_| "[]".into())),
        default_mode: row
            .get::<_, String>(10)
            .unwrap_or_else(|_| "auto".into())
            .parse()
            .unwrap_or(RunMode::Auto),
        result_run_id: row.get(11)?,
        result_kind: row.get(12)?,
        result_reason: row.get::<_, String>(13).unwrap_or_default(),
        changed_file_count: row.get::<_, i64>(14).unwrap_or(0),
        changed_files: parse_changed_files(
            row.get::<_, String>(15).unwrap_or_else(|_| "[]".into()),
        ),
        review: row.get(16)?,
        origin_session_id: row.get(17)?,
        origin_agent_id: row.get(18)?,
        archived_at: row.get(19)?,
    })
}

pub struct CreatedTask {
    pub task: Task,
    pub queued: bool,
}

pub fn create(db: &mut Connection, input: CreateTaskInput<'_>) -> Result<CreatedTask, String> {
    let title = input.title.trim();
    let description = input.description.trim();
    if title.is_empty() {
        return Err(tr!("任务标题不能为空"));
    }
    require_agent(db, input.agent_id)?;
    if let Some(parent_id) = input.parent_task_id {
        let exists: u32 = db
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE id=?1",
                [parent_id],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        if exists == 0 {
            return Err(tr!("父任务不存在"));
        }
    }
    let status = parse_task_status(input.status.unwrap_or("todo"))?;
    let mut project_ids = input
        .project_ids
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    if project_ids.is_empty() {
        project_ids.extend(
            input
                .project_id
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
        );
    }
    let mut unique_project_ids = Vec::new();
    for project_id in project_ids {
        if !unique_project_ids.contains(&project_id) {
            unique_project_ids.push(project_id);
        }
    }
    for project_id in &unique_project_ids {
        require_project(db, project_id)?;
    }
    let project_id = unique_project_ids.first();

    let now = Utc::now().to_rfc3339();
    let task_id = Uuid::new_v4().to_string();
    let session_id = Uuid::new_v4().to_string();
    // 需求工作台、任务会话、右下角聊天里建的任务都记下源会话和创建人。
    // 有父任务时同样留下创建人，收口唤醒仍只在没有父任务时写回来源会话。
    let origin_session = input.source_session_id.filter(|source_session_id| {
        !source_session_id.is_empty()
            && *source_session_id != session_id.as_str()
            && !source_session_id.starts_with("automation-run:")
            && !crate::workflow::is_workflow_session(source_session_id)
            && db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM chat_sessions WHERE id=?1)",
                    [source_session_id],
                    |row| row.get(0),
                )
                .unwrap_or(false)
    });
    let origin_agent = input
        .origin_agent_id
        .filter(|agent_id| !agent_id.is_empty());
    let origin = origin_session.zip(origin_agent);
    let transaction = db.transaction().map_err(|error| error.to_string())?;
    transaction
        .execute(
            "INSERT INTO chat_sessions
             (id, project_id, title, target_type, target_id, created_at, updated_at, default_mode)
             VALUES (?1, ?2, ?3, 'agent', ?4, ?5, ?5, ?6)",
            params![
                session_id,
                project_id,
                title,
                input.agent_id,
                now,
                input.requested_mode.as_str()
            ],
        )
        .map_err(|error| error.to_string())?;
    crate::session::replace_linked_projects(&transaction, &session_id, &unique_project_ids)?;
    transaction
        .execute(
            "INSERT INTO tasks
             (id, session_id, title, description, agent_id, status, created_at, updated_at,
              parent_task_id, default_mode, origin_session_id, origin_agent_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, ?9, ?10, ?11)",
            params![
                task_id,
                session_id,
                title,
                description,
                input.agent_id,
                status,
                now,
                input.parent_task_id,
                input.requested_mode.as_str(),
                origin_session,
                origin_agent
            ],
        )
        .map_err(|error| error.to_string())?;
    let queued = status == "todo";
    if queued {
        let assignment = if description.is_empty() {
            title
        } else {
            description
        };
        super::run::enqueue(
            &transaction,
            super::run::Enqueue {
                session_id: &session_id,
                turn_id: None,
                agent_id: input.agent_id,
                parent_run_id: None,
                assignment,
                status: "queued",
                now: &now,
                mode: input.requested_mode,
            },
        )?;
    }
    // 派活卡片：父任务写回父会话，普通会话写回来源会话；两处都显示为「负责人 @ 被派 agent + 子任务链接」。
    if let Some(parent_id) = input.parent_task_id {
        if let Ok((parent_session, parent_agent)) = transaction.query_row(
            "SELECT session_id, agent_id FROM tasks WHERE id=?1",
            [parent_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        ) {
            let _ = record_assignment(
                &transaction,
                &parent_session,
                &parent_agent,
                input.agent_id,
                title,
                &task_id,
                &now,
            );
        }
    } else if let Some((origin_session, origin_agent)) = origin {
        let _ = record_assignment(
            &transaction,
            origin_session,
            origin_agent,
            input.agent_id,
            title,
            &task_id,
            &now,
        );
    }
    transaction.commit().map_err(|error| error.to_string())?;
    Ok(CreatedTask {
        task: Task {
            id: task_id,
            session_id,
            title: title.to_string(),
            description: description.to_string(),
            agent_id: input.agent_id.to_string(),
            status: if queued { "in_progress" } else { status },
            created_at: now.clone(),
            updated_at: now,
            parent_task_id: input.parent_task_id.map(str::to_string),
            labels: Vec::new(),
            default_mode: input.requested_mode,
            result_run_id: None,
            result_kind: None,
            result_reason: String::new(),
            changed_file_count: 0,
            changed_files: Vec::new(),
            review: None,
            origin_session_id: origin_session.map(str::to_string),
            origin_agent_id: origin_agent.map(str::to_string),
            archived_at: None,
        },
        queued,
    })
}

fn record_assignment(
    db: &Connection,
    session_id: &str,
    assigner_id: &str,
    assignee_id: &str,
    child_title: &str,
    child_id: &str,
    now: &str,
) -> Result<(), String> {
    // 自己建给自己的任务不是派活，不在会话里插一条自己 @ 自己。
    if assigner_id == assignee_id {
        return Ok(());
    }
    let spoken = tr!(
        "请处理子任务「{child_title}」（`{child_id}`），完成后向我汇报。",
        child_title = child_title,
        child_id = child_id
    );
    db.execute(
        "INSERT OR IGNORE INTO messages
         (id, session_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
         VALUES (?1, ?2, 'assistant', ?3, ?4, 'agent', ?5, 'assignment', ?6)",
        params![
            format!("assign:{child_id}"),
            session_id,
            spoken,
            assigner_id,
            assignee_id,
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// 最终回复是否只是在复述刚写的任务评论（引用了评论开头一段）。
fn narrates_comment(reply: &str, comment: &str) -> bool {
    let head: String = comment.trim().chars().take(30).collect();
    head.chars().count() >= 8 && reply.contains(&head)
}

const BRIDGE_REPLY_MAX_CHARS: usize = 16_000;

fn truncate_bridge_content(value: &str, max_chars: usize) -> String {
    let trimmed = value.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let cut: String = trimmed.chars().take(max_chars).collect();
    format!("{cut}\n…（内容已截断）")
}

/// 把子任务最终回复桥进父会话，显示为 B @ A，便于主任务活动里看出双方对话。
/// 消息 id 固定为 `bridge:{child_task_id}`，重复收口幂等。
fn record_parent_bridge_reply(
    db: &Connection,
    child_session_id: &str,
    child_id: &str,
    child_agent_id: &str,
    parent_session: &str,
    parent_agent: &str,
    now: &str,
) -> Result<(), String> {
    let bridge_id = format!("bridge:{child_id}");
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)",
            [&bridge_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if exists {
        return Ok(());
    }
    let content: Option<String> = db
        .query_row(
            "SELECT content FROM messages
             WHERE session_id=?1
               AND role='assistant'
               AND COALESCE(message_kind, 'message') != 'assignment'
               AND TRIM(content) != ''
             ORDER BY created_at DESC, rowid DESC
             LIMIT 1",
            [child_session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    let Some(content) = content.filter(|value| !value.trim().is_empty()) else {
        return Ok(());
    };
    // 智能体常把成果写进任务评论，再用「已写入评论，内容如下：> …」复述一遍。
    // 这种收尾话术不该原样桥进父会话（会出现引用套引用），直接用评论本身。
    let comment: Option<String> = db
        .query_row(
            "SELECT content FROM messages
             WHERE session_id=?1 AND role='system' AND TRIM(content) != ''
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [child_session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    let content = match comment {
        Some(comment) if narrates_comment(&content, &comment) => comment,
        _ => content,
    };
    let body = truncate_bridge_content(&content, BRIDGE_REPLY_MAX_CHARS);
    db.execute(
        "INSERT OR IGNORE INTO messages
         (id, session_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
         VALUES (?1, ?2, 'assistant', ?3, ?4, 'agent', ?5, 'message', ?6)",
        params![
            bridge_id,
            parent_session,
            body,
            child_agent_id,
            parent_agent,
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// 子任务收口后对父任务的后续动作：至少会尝试桥接 B@A；子任务全收口时再排队汇总。
pub struct ParentFollowup {
    pub parent_session_id: String,
    pub parent_agent_id: String,
    pub resume_run_id: Option<String>,
}

#[derive(Clone, Copy)]
enum FollowupScope<'a> {
    Parent {
        task_id: &'a str,
    },
    Origin {
        session_id: &'a str,
        agent_id: &'a str,
    },
}

/// 子任务全部收口后，给父任务负责人或来源会话负责人再排一轮，汇总结果。
/// 无论是否立刻汇总，都会先尝试写入本子任务的 B@A 桥接消息；有后续目标时始终返回 followup，便于前端刷新会话。
pub fn maybe_resume_parent(
    db: &Connection,
    child_session_id: &str,
    now: &str,
) -> Result<Option<ParentFollowup>, String> {
    let Some((child_id, child_title, parent_id, origin_session, origin_agent, child_agent)) = db
        .query_row(
            "SELECT id, title, parent_task_id, origin_session_id, origin_agent_id, agent_id
             FROM tasks WHERE session_id=?1",
            [child_session_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };

    if let Some(parent_id) = parent_id.filter(|id| !id.is_empty()) {
        // 旧数据里可能已有 A→B→A 的环，不拦的话两边会互相排恢复运行，永不停止。
        if parent_chain_contains(db, &parent_id, &child_id)? {
            return Ok(None);
        }
        let (parent_session, parent_agent, parent_title): (String, String, String) = db
            .query_row(
                "SELECT session_id, agent_id, title FROM tasks WHERE id=?1",
                [&parent_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|_| tr!("父任务不存在"))?;
        let _ = record_parent_bridge_reply(
            db,
            child_session_id,
            &child_id,
            &child_agent,
            &parent_session,
            &parent_agent,
            now,
        );
        let resume_run_id = resume_followup(
            db,
            &parent_session,
            &parent_agent,
            Some(&parent_title),
            Some((&child_id, &child_title)),
            FollowupScope::Parent {
                task_id: &parent_id,
            },
            now,
        )?;
        return Ok(Some(ParentFollowup {
            parent_session_id: parent_session,
            parent_agent_id: parent_agent,
            resume_run_id,
        }));
    }

    let (Some(origin_session), Some(origin_agent)) = (origin_session, origin_agent) else {
        return Ok(None);
    };
    if origin_session.is_empty() || origin_agent.is_empty() {
        return Ok(None);
    }
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM chat_sessions WHERE id=?1)",
            [&origin_session],
            |row| row.get(0),
        )
        .unwrap_or(false);
    if !exists {
        return Ok(None);
    }
    let _ = record_parent_bridge_reply(
        db,
        child_session_id,
        &child_id,
        &child_agent,
        &origin_session,
        &origin_agent,
        now,
    );
    let resume_run_id = resume_followup(
        db,
        &origin_session,
        &origin_agent,
        None,
        Some((&child_id, &child_title)),
        FollowupScope::Origin {
            session_id: &origin_session,
            agent_id: &origin_agent,
        },
        now,
    )?;
    Ok(Some(ParentFollowup {
        parent_session_id: origin_session,
        parent_agent_id: origin_agent,
        resume_run_id,
    }))
}

/// 会话空闲后补检查：子任务可能在负责人 run 还没结束时收口，当时为避免同会话并发跳过了汇总；
/// 这里在 run 结束时补一次。父任务会话和普通会话都适用。
pub fn maybe_resume_after_run(
    db: &Connection,
    session_id: &str,
    agent_id: &str,
    now: &str,
) -> Result<Option<ParentFollowup>, String> {
    let task: Option<(String, String, String)> = db
        .query_row(
            "SELECT id, agent_id, title FROM tasks WHERE session_id=?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|error| error.to_string())?;

    if let Some((task_id, task_agent, task_title)) = task {
        if task_agent != agent_id {
            return Ok(None);
        }
        let unreported: u32 = db
            .query_row(
                "SELECT COUNT(*) FROM tasks
                 WHERE parent_task_id=?1
                   AND status IN ('done', 'cancelled')
                   AND followup_reported_at IS NULL",
                [&task_id],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if unreported == 0 {
            return Ok(None);
        }
        let scope = FollowupScope::Parent { task_id: &task_id };
        let finished = latest_closed_child(db, scope)?;
        let resume_run_id = resume_followup(
            db,
            session_id,
            agent_id,
            Some(&task_title),
            finished
                .as_ref()
                .map(|(id, title)| (id.as_str(), title.as_str())),
            scope,
            now,
        )?;
        return Ok(Some(ParentFollowup {
            parent_session_id: session_id.to_string(),
            parent_agent_id: agent_id.to_string(),
            resume_run_id,
        }));
    }

    let unreported: u32 = db
        .query_row(
            "SELECT COUNT(*) FROM tasks
             WHERE origin_session_id=?1 AND origin_agent_id=?2
               AND status IN ('done', 'cancelled')
               AND followup_reported_at IS NULL",
            params![session_id, agent_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if unreported == 0 {
        return Ok(None);
    }
    let scope = FollowupScope::Origin {
        session_id,
        agent_id,
    };
    let finished = latest_closed_child(db, scope)?;
    let resume_run_id = resume_followup(
        db,
        session_id,
        agent_id,
        None,
        finished
            .as_ref()
            .map(|(id, title)| (id.as_str(), title.as_str())),
        scope,
        now,
    )?;
    Ok(Some(ParentFollowup {
        parent_session_id: session_id.to_string(),
        parent_agent_id: agent_id.to_string(),
        resume_run_id,
    }))
}

fn latest_closed_child(
    db: &Connection,
    scope: FollowupScope<'_>,
) -> Result<Option<(String, String)>, String> {
    let row = match scope {
        FollowupScope::Parent { task_id } => db
            .query_row(
                "SELECT id, title FROM tasks
                 WHERE parent_task_id=?1 AND status IN ('done', 'cancelled')
                 ORDER BY updated_at DESC LIMIT 1",
                [task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional(),
        FollowupScope::Origin {
            session_id,
            agent_id,
        } => db
            .query_row(
                "SELECT id, title FROM tasks
                 WHERE origin_session_id=?1 AND origin_agent_id=?2
                   AND status IN ('done', 'cancelled')
                 ORDER BY updated_at DESC LIMIT 1",
                params![session_id, agent_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional(),
    };
    row.map_err(|error| error.to_string())
}

fn resume_followup(
    db: &Connection,
    target_session: &str,
    target_agent: &str,
    parent_title: Option<&str>,
    finished_child: Option<(&str, &str)>,
    scope: FollowupScope<'_>,
    now: &str,
) -> Result<Option<String>, String> {
    let open_children: u32 = match scope {
        FollowupScope::Parent { task_id } => db.query_row(
            "SELECT COUNT(*) FROM tasks
             WHERE parent_task_id=?1
               AND status IN ('backlog', 'todo', 'in_progress', 'blocked')",
            [task_id],
            |row| row.get(0),
        ),
        FollowupScope::Origin {
            session_id,
            agent_id,
        } => db.query_row(
            "SELECT COUNT(*) FROM tasks
             WHERE origin_session_id=?1 AND origin_agent_id=?2
               AND status IN ('backlog', 'todo', 'in_progress', 'blocked')",
            params![session_id, agent_id],
            |row| row.get(0),
        ),
    }
    .map_err(|error| error.to_string())?;
    if open_children > 0 {
        return Ok(None);
    }

    if crate::plan::latest_awaiting_plan(db, target_session)?.is_some() {
        return Ok(None);
    }

    let active: u32 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs
             WHERE session_id=?1 AND status IN ('queued', 'running')",
            [target_session],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if active > 0 {
        return Ok(None);
    }

    // claim：只让一个调用方排汇总，避免负责人 run 结束后的补检查重复排队。
    let claimed = match scope {
        FollowupScope::Parent { task_id } => db.execute(
            "UPDATE tasks SET followup_reported_at=?1
             WHERE parent_task_id=?2
               AND status IN ('done', 'cancelled')
               AND followup_reported_at IS NULL",
            params![now, task_id],
        ),
        FollowupScope::Origin {
            session_id,
            agent_id,
        } => db.execute(
            "UPDATE tasks SET followup_reported_at=?1
             WHERE origin_session_id=?2 AND origin_agent_id=?3
               AND status IN ('done', 'cancelled')
               AND followup_reported_at IS NULL",
            params![now, session_id, agent_id],
        ),
    }
    .map_err(|error| error.to_string())?;
    if claimed == 0 {
        return Ok(None);
    }

    let rows: Vec<(String, String, String, String)> = match scope {
        FollowupScope::Parent { task_id } => {
            let mut statement = db
                .prepare(
                    "SELECT id, title, status, agent_id FROM tasks
                     WHERE parent_task_id=?1
                     ORDER BY updated_at ASC",
                )
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map([task_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(|error| error.to_string())?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|error| error.to_string())?;
            rows
        }
        FollowupScope::Origin {
            session_id,
            agent_id,
        } => {
            let mut statement = db
                .prepare(
                    "SELECT id, title, status, agent_id FROM tasks
                     WHERE origin_session_id=?1 AND origin_agent_id=?2
                     ORDER BY updated_at ASC",
                )
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map(params![session_id, agent_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(|error| error.to_string())?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|error| error.to_string())?;
            rows
        }
    };

    let mut lines = Vec::new();
    for (id, title, status, agent_id) in rows {
        let name: String = db
            .query_row("SELECT name FROM agents WHERE id=?1", [&agent_id], |r| {
                r.get(0)
            })
            .unwrap_or(agent_id);
        lines.push(tr!(
            "- [{status}] {title}（`{id}`，@{name}）",
            status = status,
            title = title,
            id = id,
            name = name
        ));
    }
    let summary = lines.join("\n");

    let assignment = if let Some(parent_title) = parent_title {
        let finished = match finished_child {
            Some((id, title)) => tr!(
                "子任务已全部收口（刚结束的是「{title}」`{id}`）。\n",
                title = title,
                id = id
            ),
            None => tr!("子任务已全部收口。\n"),
        };
        tr!(
            "{finished}请汇总父任务「{parent_title}」的结果。还有未收口的子任务就继续留在进行中；这一轮成功结束且子任务都已收口时，系统会把父任务收成已完成。\n成员的成果已经显示在对话里：不要复述或引用原文，只说结论和下一步（继续派活，还是到此为止）。不要用 `multara task comment` 在父任务上写进度流水。\n\n子任务状态：\n{summary}",
            finished = finished,
            parent_title = parent_title,
            summary = summary
        )
    } else {
        let finished = match finished_child {
            Some((id, title)) => tr!(
                "你派发的子任务已收口（刚结束的是「{title}」`{id}`）。\n",
                title = title,
                id = id
            ),
            None => tr!("你派发的子任务已收口。\n"),
        };
        tr!(
            "{finished}请汇总结果。还有未收口的子任务就继续留在进行中。\n成员的成果已经显示在对话里：不要复述或引用原文，只说结论和下一步（继续派活，还是到此为止）。\n\n子任务状态：\n{summary}",
            finished = finished,
            summary = summary
        )
    };

    match super::run::enqueue(
        db,
        super::run::Enqueue {
            session_id: target_session,
            turn_id: None,
            agent_id: target_agent,
            parent_run_id: None,
            assignment: &assignment,
            status: "queued",
            now,
            mode: RunMode::Auto,
        },
    ) {
        Ok(run_id) => Ok(Some(run_id)),
        Err(error) => {
            // 排不上就退回 claim，下次收口或补检查还能再试。
            let revert = match scope {
                FollowupScope::Parent { task_id } => db.execute(
                    "UPDATE tasks SET followup_reported_at=NULL
                     WHERE parent_task_id=?1 AND followup_reported_at=?2",
                    params![task_id, now],
                ),
                FollowupScope::Origin {
                    session_id,
                    agent_id,
                } => db.execute(
                    "UPDATE tasks SET followup_reported_at=NULL
                     WHERE origin_session_id=?1 AND origin_agent_id=?2 AND followup_reported_at=?3",
                    params![session_id, agent_id, now],
                ),
            };
            let _ = revert;
            Err(error)
        }
    }
}

/// 把已经存在的会话挂成任务，不再新建会话、也不再排队。
/// 自动化先建了 `automation-run:` 会话并派发 run，这里只补看板那一行。
pub fn attach_existing_session(
    db: &Connection,
    session_id: &str,
    title: &str,
    description: &str,
    agent_id: &str,
    status: &str,
    now: &str,
) -> Result<Task, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(tr!("任务标题不能为空"));
    }
    require_agent(db, agent_id)?;
    let status = parse_task_status(status)?;
    let existing: Option<String> = db
        .query_row(
            "SELECT id FROM tasks WHERE session_id=?1",
            [session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    if let Some(task_id) = existing {
        return get(db, &task_id);
    }
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM chat_sessions WHERE id=?1)",
            [session_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if !exists {
        return Err(tr!("会话不存在"));
    }
    let task_id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO tasks
         (id, session_id, title, description, agent_id, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![
            task_id,
            session_id,
            title,
            description.trim(),
            agent_id,
            status,
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    get(db, &task_id)
}

pub fn get(db: &Connection, task_id: &str) -> Result<Task, String> {
    db.query_row(
        &format!(
            "SELECT {TASK_COLUMNS}
             FROM tasks t
             JOIN chat_sessions s ON s.id = t.session_id
             WHERE t.id = ?1"
        ),
        [task_id],
        map_task,
    )
    .optional()
    .map_err(|error| error.to_string())?
    .ok_or_else(|| tr!("任务不存在"))
}

const IDLE_IN_PROGRESS: &str = "status='in_progress'
  AND NOT EXISTS (
    SELECT 1 FROM agent_runs r
    WHERE r.session_id = tasks.session_id AND r.status IN ('queued', 'running')
  )";
const LAST_RUN_STATUS: &str = "(
    SELECT r.status FROM agent_runs r
    WHERE r.session_id = tasks.session_id
    ORDER BY COALESCE(r.completed_at, r.created_at) DESC
    LIMIT 1
  )";

/// 回答已经结束、没有还在排队或运行的记录，却停在进行中时收口。
/// 成功进已完成；失败或中断回待办。等计划批准的留到单次收口里改成已阻塞。
/// 只在打开看板时调用，避免刚拖进进行中又被立刻弹走。
pub(crate) fn settle_finished(db: &Connection) -> Result<(), String> {
    let settleable: bool = db
        .query_row(
            &format!(
                "SELECT EXISTS(
                   SELECT 1 FROM tasks
                   WHERE {IDLE_IN_PROGRESS}
                     AND {LAST_RUN_STATUS} IN ('completed', 'failed', 'stopped')
                 )"
            ),
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if !settleable {
        return Ok(());
    }
    let session_ids = idle_sessions(db)?;
    let now = Utc::now().to_rfc3339();
    for session_id in session_ids {
        settle_terminal(db, &session_id, &now)?;
    }
    Ok(())
}

fn idle_sessions(db: &Connection) -> Result<Vec<String>, String> {
    let mut statement = db
        .prepare(&format!(
            "SELECT session_id FROM tasks
             WHERE {IDLE_IN_PROGRESS}
               AND {LAST_RUN_STATUS} IN ('completed', 'failed', 'stopped')"
        ))
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

/// `ancestor_id` 沿 `parent_task_id` 往上能不能走到 `task_id`（包括两者相同）。
/// `UNION` 去重，库里已有环时也会终止。
fn parent_chain_contains(
    db: &Connection,
    ancestor_id: &str,
    task_id: &str,
) -> Result<bool, String> {
    db.query_row(
        "WITH RECURSIVE chain(id) AS (
           SELECT ?1
           UNION
           SELECT t.parent_task_id FROM tasks t JOIN chain c ON t.id = c.id
           WHERE t.parent_task_id IS NOT NULL AND t.parent_task_id != ''
         )
         SELECT EXISTS(SELECT 1 FROM chain WHERE id = ?2)",
        params![ancestor_id, task_id],
        |row| row.get(0),
    )
    .map_err(|error| error.to_string())
}

pub fn list(
    db: &Connection,
    status: Option<&str>,
    assignee_id: Option<&str>,
    project_id: Option<&str>,
) -> Result<Vec<Task>, String> {
    let mut statement = db
        .prepare(&format!(
            "SELECT {TASK_COLUMNS}
             FROM tasks t
             JOIN chat_sessions s ON s.id = t.session_id
             WHERE (?1 IS NULL OR t.status = ?1)
               AND (?2 IS NULL OR t.agent_id = ?2)
               AND (
                 ?3 IS NULL
                 OR EXISTS (
                   SELECT 1 FROM session_projects sp
                   WHERE sp.session_id=s.id AND sp.project_id=?3
                 )
                 OR (
                   s.project_id=?3
                   AND NOT EXISTS (
                     SELECT 1 FROM session_projects sp WHERE sp.session_id=s.id
                   )
                 )
               )
             ORDER BY t.updated_at DESC"
        ))
        .map_err(|error| error.to_string())?;
    let tasks = statement
        .query_map(params![status, assignee_id, project_id], map_task)
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    Ok(tasks)
}

pub fn update_status(db: &Connection, task_id: &str, status: &str) -> Result<Vec<Task>, String> {
    let legacy_review = status == "in_review";
    let status = parse_task_status(status)?;
    let now = Utc::now().to_rfc3339();
    let updated = db
        .execute(
            "UPDATE tasks SET status=?1, updated_at=?2 WHERE id=?3",
            params![status, now, task_id],
        )
        .map_err(|error| error.to_string())?;
    if updated == 0 {
        return Err(tr!("任务不存在"));
    }
    if legacy_review {
        apply_review_alias(db, task_id)?;
    }
    // 拖到待办只改列，不重新排队。否则 enqueue 会立刻把状态同步回进行中，卡片拖不过去。
    list(db, None, None, None)
}

pub fn set_archived(db: &Connection, task_id: &str, archived: bool) -> Result<Task, String> {
    let now = Utc::now().to_rfc3339();
    let stamp: Option<String> = archived.then(|| now.clone());
    let updated = db
        .execute(
            "UPDATE tasks SET archived_at=?1, updated_at=?2 WHERE id=?3",
            params![stamp, now, task_id],
        )
        .map_err(|error| error.to_string())?;
    if updated == 0 {
        return Err(tr!("任务不存在"));
    }
    get(db, task_id)
}

pub fn acknowledge_review(db: &Connection, task_id: &str) -> Result<Task, String> {
    let now = Utc::now().to_rfc3339();
    let updated = db
        .execute(
            "UPDATE tasks SET review='seen', updated_at=?1
             WHERE id=?2 AND review='pending'",
            params![now, task_id],
        )
        .map_err(|error| error.to_string())?;
    if updated == 0 && get(db, task_id).is_err() {
        return Err(tr!("任务不存在"));
    }
    get(db, task_id)
}

/// 用户在看板把任务挪进「进行中」时真正开跑：会话里没有排队/运行的 run 就按任务描述排一条。
/// 不排队的话，下次打开看板 `settle_finished` 会因为最后一次 run 失败把它弹回待办。
/// 只给 UI 用；智能体在自己的 run 里通过 CLI 改状态时已有活跃 run，不能再叠一条。
pub fn start_if_idle(db: &Connection, task_id: &str) -> Result<bool, String> {
    let (session_id, title, description, agent_id, default_mode): (
        String,
        String,
        String,
        String,
        String,
    ) = db
        .query_row(
            "SELECT session_id, title, description, agent_id, default_mode FROM tasks WHERE id=?1",
            [task_id],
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
        .map_err(|_| tr!("任务不存在"))?;
    // 工作流运行的任务卡由工作流引擎推进，看板拖动不派智能体
    if crate::workflow::is_workflow_session(&session_id) {
        return Ok(false);
    }
    let active: u32 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs
             WHERE session_id=?1 AND status IN ('queued', 'running')",
            [&session_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if active > 0 {
        return Ok(false);
    }
    let assignment = if description.trim().is_empty() {
        title.as_str()
    } else {
        description.as_str()
    };
    let now = Utc::now().to_rfc3339();
    super::run::enqueue(
        db,
        super::run::Enqueue {
            session_id: &session_id,
            turn_id: None,
            agent_id: &agent_id,
            parent_run_id: None,
            assignment,
            status: "queued",
            now: &now,
            mode: default_mode.parse().unwrap_or(RunMode::Auto),
        },
    )?;
    Ok(true)
}

/// 轻量系统同步：
/// - 开跑：待规划 / 待办 / 已完成 / 已阻塞 → 进行中。已取消不动。
/// - 成功结束、没有其它运行、没有未收口子任务、不在等计划：进行中 → 已完成。
/// - 失败或中断，且没有其它运行：进行中 → 待办，并记下结果。
/// - 等计划批准：进行中 → 已阻塞。
pub fn sync_from_run(
    db: &Connection,
    session_id: &str,
    run_status: &str,
    now: &str,
) -> Result<(), String> {
    match run_status {
        "queued" | "running" => {
            // 不清汇总标记：用户在子任务里追问开的轮次跑完不该再叫醒负责人，负责人也看不到追问内容，只会重复上次的汇总。
            db.execute(
                "UPDATE tasks SET status='in_progress', updated_at=?1,
                        result_run_id=NULL, result_kind=NULL, result_reason=''
                 WHERE session_id=?2 AND status IN ('backlog', 'todo', 'done', 'blocked')",
                params![now, session_id],
            )
            .map_err(|error| error.to_string())?;
        }
        "completed" | "failed" | "stopped" => settle_terminal(db, session_id, now)?,
        _ => {}
    }
    Ok(())
}

const INTERRUPT_REASONS: &[&str] = &[
    "Multara 退出时这次运行还没写完，已中断。",
    "Multara quit before this run finished writing, so it was interrupted.",
    "Multara 結束時這次執行還沒寫完，已中斷。",
    "この実行の書き込みが終わる前に Multara が終了したため、中断されました。",
    "이번 실행이 끝나기 전에 Multara가 종료되어 중단되었습니다.",
];

pub(crate) fn settle_terminal(db: &Connection, session_id: &str, now: &str) -> Result<(), String> {
    let active: u32 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_runs
             WHERE session_id=?1 AND status IN ('queued', 'running')",
            [session_id],
            |row| row.get(0),
        )
        .unwrap_or(1);
    if active > 0 {
        return Ok(());
    }
    let Some((task_id, status)) = db
        .query_row(
            "SELECT id, status FROM tasks WHERE session_id=?1",
            [session_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|error| error.to_string())?
    else {
        return Ok(());
    };
    if status != "in_progress" {
        return Ok(());
    }
    let Some((run_id, run_status)) = latest_settled_run(db, session_id)? else {
        return Ok(());
    };
    if run_status == "completed" && crate::plan::latest_awaiting_plan(db, session_id)?.is_some() {
        db.execute(
            "UPDATE tasks SET status='blocked', updated_at=?1 WHERE id=?2 AND status='in_progress'",
            params![now, task_id],
        )
        .map_err(|error| error.to_string())?;
        return Ok(());
    }
    if run_status == "completed" && open_child_count(db, &task_id)? > 0 {
        return Ok(());
    }
    let next = if run_status == "completed" {
        "done"
    } else {
        "todo"
    };
    let reason = run_failure_reason(db, &run_id);
    let kind = if run_status == "stopped" || INTERRUPT_REASONS.contains(&reason.as_str()) {
        "stopped"
    } else if run_status == "completed" {
        "success"
    } else {
        "failed"
    };
    let files = crate::snapshot_db::changed_files_for_run(db, &run_id)?;
    let file_count = files.len() as i64;
    let files_json = encode_changed_files(&files);
    db.execute(
        "UPDATE tasks SET status=?1, updated_at=?2, result_run_id=?3, result_kind=?4,
                result_reason=?5,
                changed_file_count=CASE WHEN ?6 > 0 THEN ?6 ELSE changed_file_count END,
                changed_files_json=CASE WHEN ?6 > 0 THEN ?7 ELSE changed_files_json END,
                review=CASE WHEN ?6 > 0 THEN 'pending' ELSE review END
         WHERE id=?8 AND status='in_progress'",
        params![next, now, run_id, kind, reason, file_count, files_json, task_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn latest_settled_run(
    db: &Connection,
    session_id: &str,
) -> Result<Option<(String, String)>, String> {
    db.query_row(
        "SELECT id, status FROM agent_runs
         WHERE session_id=?1 AND status IN ('completed', 'failed', 'stopped')
         ORDER BY COALESCE(completed_at, created_at) DESC, rowid DESC
         LIMIT 1",
        [session_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(|error| error.to_string())
}

fn run_failure_reason(db: &Connection, run_id: &str) -> String {
    db.query_row(
        "SELECT failure_reason FROM messages
         WHERE run_id=?1 AND failure_reason IS NOT NULL AND trim(failure_reason) != ''
         ORDER BY created_at DESC LIMIT 1",
        [run_id],
        |row| row.get(0),
    )
    .unwrap_or_default()
}

fn open_child_count(db: &Connection, task_id: &str) -> Result<u32, String> {
    db.query_row(
        "SELECT COUNT(*) FROM tasks
         WHERE parent_task_id=?1
           AND status IN ('backlog', 'todo', 'in_progress', 'blocked')",
        [task_id],
        |row| row.get(0),
    )
    .map_err(|error| error.to_string())
}

fn encode_changed_files(files: &[(String, String)]) -> String {
    let items = files
        .iter()
        .map(|(workspace_id, file_path)| crate::models::TaskChangedFile {
            workspace_id: workspace_id.clone(),
            file_path: file_path.clone(),
        })
        .collect::<Vec<_>>();
    serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
}

fn apply_review_alias(db: &Connection, task_id: &str) -> Result<(), String> {
    let session_id: String = db
        .query_row(
            "SELECT session_id FROM tasks WHERE id=?1",
            [task_id],
            |row| row.get(0),
        )
        .map_err(|_| tr!("任务不存在"))?;
    let files = crate::snapshot_db::latest_changed_files_for_session(db, &session_id)?;
    if files.is_empty() {
        return Ok(());
    }
    db.execute(
        "UPDATE tasks SET review='pending', changed_file_count=?1, changed_files_json=?2 WHERE id=?3",
        params![files.len() as i64, encode_changed_files(&files), task_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// 迁移把审核中先标成待检查。这里按快照收掉其实没改文件的，避免猜它是不是代码任务。
pub(crate) fn refine_migrated_reviews(db: &Connection) -> Result<(), String> {
    let mut statement = db
        .prepare(
            "SELECT id, session_id FROM tasks
             WHERE review='pending' AND result_run_id IS NULL AND changed_file_count=0",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    for (task_id, session_id) in rows {
        let files = crate::snapshot_db::latest_changed_files_for_session(db, &session_id)?;
        if files.is_empty() {
            db.execute("UPDATE tasks SET review=NULL WHERE id=?1", [&task_id])
                .map_err(|error| error.to_string())?;
        } else {
            db.execute(
                "UPDATE tasks SET changed_file_count=?1, changed_files_json=?2 WHERE id=?3",
                params![files.len() as i64, encode_changed_files(&files), task_id],
            )
            .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

pub fn assign(db: &Connection, task_id: &str, agent_id: &str) -> Result<Task, String> {
    require_agent(db, agent_id)?;
    let updated = db
        .execute(
            "UPDATE tasks SET agent_id=?1, updated_at=?2 WHERE id=?3",
            params![agent_id, Utc::now().to_rfc3339(), task_id],
        )
        .map_err(|error| error.to_string())?;
    if updated == 0 {
        return Err(tr!("任务不存在"));
    }
    db.execute(
        "UPDATE chat_sessions SET target_type='agent', target_id=?1, updated_at=?2
         WHERE id=(SELECT session_id FROM tasks WHERE id=?3)",
        params![agent_id, Utc::now().to_rfc3339(), task_id],
    )
    .map_err(|error| error.to_string())?;
    get(db, task_id)
}

pub fn comment(
    db: &Connection,
    task_id: &str,
    text: &str,
    author_agent_id: Option<&str>,
) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(tr!("评论不能为空"));
    }
    let session_id: String = db
        .query_row(
            "SELECT session_id FROM tasks WHERE id=?1",
            [task_id],
            |row| row.get(0),
        )
        .map_err(|_| tr!("任务不存在"))?;
    let now = Utc::now().to_rfc3339();
    let author = author_agent_id
        .map(str::trim)
        .filter(|value| !value.is_empty());
    db.execute(
        "INSERT INTO messages
         (id, session_id, role, content, agent_id, message_kind, quick_actions_json, created_at)
         VALUES (?1, ?2, 'system', ?3, ?4, 'message', '[]', ?5)",
        params![Uuid::new_v4().to_string(), session_id, text, author, now],
    )
    .map_err(|error| error.to_string())?;
    db.execute(
        "UPDATE tasks SET updated_at=?1 WHERE id=?2",
        params![now, task_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn runs(db: &Connection, task_id: &str) -> Result<serde_json::Value, String> {
    let session_id: String = db
        .query_row(
            "SELECT session_id FROM tasks WHERE id=?1",
            [task_id],
            |row| row.get(0),
        )
        .map_err(|_| tr!("任务不存在"))?;
    let mut statement = db
        .prepare(
            "SELECT id, agent_id, runtime_id, status, assignment, created_at
             FROM agent_runs WHERE session_id=?1 ORDER BY created_at",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([&session_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "agentId": row.get::<_, String>(1)?,
                "runtimeId": row.get::<_, String>(2)?,
                "status": row.get::<_, String>(3)?,
                "assignment": row.get::<_, String>(4)?,
                "createdAt": row.get::<_, String>(5)?,
            }))
        })
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    Ok(serde_json::Value::Array(rows))
}

pub fn update_meta(
    db: &Connection,
    task_id: &str,
    labels: Option<&[String]>,
    parent_task_id: Option<Option<&str>>,
) -> Result<(), String> {
    get(db, task_id)?;
    let now = Utc::now().to_rfc3339();
    if let Some(labels) = labels {
        let json = serde_json::to_string(labels).unwrap_or_else(|_| "[]".into());
        db.execute(
            "UPDATE tasks SET labels_json=?1, updated_at=?2 WHERE id=?3",
            params![json, now, task_id],
        )
        .map_err(|error| error.to_string())?;
    }
    if let Some(parent) = parent_task_id {
        if parent == Some(task_id) {
            return Err(tr!("任务不能作为自己的子任务"));
        }
        if let Some(parent_id) = parent {
            if parent_chain_contains(db, parent_id, task_id)? {
                return Err(tr!("不能把任务挂到它自己的子任务下"));
            }
        }
        db.execute(
            "UPDATE tasks SET parent_task_id=?1, updated_at=?2 WHERE id=?3",
            params![parent, now, task_id],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn update(
    db: &mut Connection,
    task_id: &str,
    title: Option<&str>,
    description: Option<&str>,
    status: Option<&str>,
    agent_id: Option<&str>,
    comment_text: Option<&str>,
    comment_author: Option<&str>,
) -> Result<Task, String> {
    get(db, task_id)?;
    if let Some(title) = title.map(str::trim).filter(|value| !value.is_empty()) {
        db.execute(
            "UPDATE tasks SET title=?1, updated_at=?2 WHERE id=?3",
            params![title, Utc::now().to_rfc3339(), task_id],
        )
        .map_err(|error| error.to_string())?;
        db.execute(
            "UPDATE chat_sessions SET title=?1, updated_at=?2
             WHERE id=(SELECT session_id FROM tasks WHERE id=?3)",
            params![title, Utc::now().to_rfc3339(), task_id],
        )
        .map_err(|error| error.to_string())?;
    }
    if let Some(description) = description {
        db.execute(
            "UPDATE tasks SET description=?1, updated_at=?2 WHERE id=?3",
            params![description.trim(), Utc::now().to_rfc3339(), task_id],
        )
        .map_err(|error| error.to_string())?;
    }
    if let Some(agent_id) = agent_id {
        assign(db, task_id, agent_id)?;
    }
    if let Some(status) = status {
        update_status(db, task_id, status)?;
    }
    if let Some(comment_text) = comment_text {
        comment(db, task_id, comment_text, comment_author)?;
    }
    get(db, task_id)
}

#[cfg(test)]
mod tests {
    use super::{create, list, CreateTaskInput};
    use crate::models::RunMode;
    use rusqlite::Connection;

    #[test]
    fn creates_and_starts_tasks_while_another_tab_in_the_project_is_running() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO projects (id, name, created_at, opened_at)
             VALUES ('project', 'Project', 'now', 'now');
             INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('agent', 'Agent', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions
               (id, project_id, title, target_type, target_id, created_at, updated_at)
             VALUES ('other', 'project', 'Other', 'agent', 'agent', 'now', 'now');
             INSERT INTO agent_runs
               (id, session_id, agent_id, runtime_id, assignment, status, created_at)
             VALUES ('other-run', 'other', 'agent', 'cursor', 'Work', 'running', 'now');",
        )
        .unwrap();

        let queued = create(
            &mut db,
            CreateTaskInput {
                title: "Parallel task",
                description: "",
                agent_id: "agent",
                project_id: Some("project"),
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("todo"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap();
        assert!(queued.queued);
        assert!(!super::start_if_idle(&db, &queued.task.id).unwrap());

        let backlog = create(
            &mut db,
            CreateTaskInput {
                title: "Start later",
                description: "Task details",
                agent_id: "agent",
                project_id: Some("project"),
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("backlog"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap();
        assert!(!backlog.queued);
        assert!(super::start_if_idle(&db, &backlog.task.id).unwrap());
        assert!(!super::start_if_idle(&db, &backlog.task.id).unwrap());
        let queued_count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE status='queued'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued_count, 2);
    }

    #[test]
    fn creates_multi_project_task_with_compatible_primary_and_filters() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO projects (id, name, created_at, opened_at) VALUES
               ('p1', '需求一', 'now', 'now'),
               ('p2', '需求二', 'now', 'now');
             INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('a1', '智能体', '', '', '', 'cursor', 'auto', 1);",
        )
        .unwrap();

        let created = create(
            &mut db,
            CreateTaskInput {
                title: "跨需求任务",
                description: "",
                agent_id: "a1",
                project_id: None,
                project_ids: &["p1".to_string(), "p2".to_string()],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("backlog"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap();

        let primary: String = db
            .query_row(
                "SELECT project_id FROM chat_sessions WHERE id=?1",
                [&created.task.session_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(primary, "p1");
        let linked = crate::session::linked_project_ids(&db, &created.task.session_id).unwrap();
        assert_eq!(linked, ["p1", "p2"]);
        assert_eq!(list(&db, None, None, Some("p1")).unwrap().len(), 1);
        assert_eq!(list(&db, None, None, Some("p2")).unwrap().len(), 1);
    }

    #[test]
    fn blank_project_selection_does_not_inherit_source_session() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO projects (id, name, created_at, opened_at)
             VALUES ('p1', '需求', 'now', 'now');
             INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('a1', '智能体', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions
               (id, project_id, title, target_type, target_id, created_at, updated_at)
             VALUES ('chat', 'p1', '需求对话', 'agent', 'a1', 'now', 'now');",
        )
        .unwrap();
        let created = create(
            &mut db,
            CreateTaskInput {
                title: "弹窗新建",
                description: "",
                agent_id: "a1",
                project_id: None,
                project_ids: &[],
                source_session_id: Some("chat"),
                origin_agent_id: None,
                status: Some("todo"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap();
        let primary: Option<String> = db
            .query_row(
                "SELECT project_id FROM chat_sessions WHERE id=?1",
                [&created.task.session_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(primary, None);
        assert!(
            crate::session::linked_project_ids(&db, &created.task.session_id)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn plan_task_freezes_mode_on_task_session_and_first_run() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute(
            "INSERT INTO agents
             (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('a1', '智能体', '', '', '', 'claude', 'auto', 1)",
            [],
        )
        .unwrap();
        let created = create(
            &mut db,
            CreateTaskInput {
                title: "先规划",
                description: "给出方案",
                agent_id: "a1",
                project_id: None,
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("todo"),
                parent_task_id: None,
                requested_mode: RunMode::Plan,
            },
        )
        .unwrap();
        let modes: (String, String, String) = db
            .query_row(
                "SELECT t.default_mode, s.default_mode, r.mode
                 FROM tasks t
                 JOIN chat_sessions s ON s.id=t.session_id
                 JOIN agent_runs r ON r.session_id=s.id
                 WHERE t.id=?1",
                [&created.task.id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(modes, ("plan".into(), "plan".into(), "plan".into()));
    }

    #[test]
    fn rejects_parent_cycles_and_settles_only_when_needed() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('a1', '智能体', '', '', '', 'cursor', 'auto', 1);",
        )
        .unwrap();
        let input = |title| CreateTaskInput {
            title,
            description: "",
            agent_id: "a1",
            project_id: None,
            project_ids: &[],
            source_session_id: None,
            origin_agent_id: None,
            status: Some("backlog"),
            parent_task_id: None,
            requested_mode: RunMode::Auto,
        };
        let a = create(&mut db, input("A")).unwrap().task;
        let b = create(&mut db, input("B")).unwrap().task;
        super::update_meta(&db, &b.id, None, Some(Some(&a.id))).unwrap();
        let cycle = super::update_meta(&db, &a.id, None, Some(Some(&b.id)));
        assert!(cycle.is_err());
        assert_eq!(
            super::get(&db, &b.id).unwrap().parent_task_id.as_deref(),
            Some(a.id.as_str())
        );
        assert!(super::get(&db, "missing").is_err());

        super::settle_finished(&db).unwrap();
        db.execute("UPDATE tasks SET status='in_progress' WHERE id=?1", [&a.id])
            .unwrap();
        db.execute(
            "INSERT INTO agent_runs (id, session_id, agent_id, runtime_id, assignment, status, created_at)
             VALUES ('r1', ?1, 'a1', 'cursor', 'A', 'completed', 'now')",
            [&a.session_id],
        )
        .unwrap();
        super::settle_finished(&db).unwrap();
        assert_eq!(super::get(&db, &a.id).unwrap().status, "in_progress");
        db.execute("UPDATE tasks SET status='done' WHERE id=?1", [&b.id])
            .unwrap();
        super::settle_finished(&db).unwrap();
        assert_eq!(super::get(&db, &a.id).unwrap().status, "done");
        assert_eq!(
            super::get(&db, &a.id).unwrap().result_kind.as_deref(),
            Some("success")
        );
    }

    #[test]
    fn reopening_clears_the_previous_result() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute(
            "INSERT INTO agents
             (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('a1', '智能体', '', '', '', 'cursor', 'auto', 1)",
            [],
        )
        .unwrap();
        let task = create(
            &mut db,
            CreateTaskInput {
                title: "再跑一次",
                description: "",
                agent_id: "a1",
                project_id: None,
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("todo"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap()
        .task;
        db.execute(
            "UPDATE tasks SET status='done', result_kind='success', result_reason='ok', result_run_id='old'
             WHERE id=?1",
            [&task.id],
        )
        .unwrap();
        super::sync_from_run(&db, &task.session_id, "running", "later").unwrap();
        let again = super::get(&db, &task.id).unwrap();
        assert_eq!(again.status, "in_progress");
        assert_eq!(again.result_kind, None);
        assert!(again.result_reason.is_empty());
    }

    #[test]
    fn completed_plan_run_waits_for_approval() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute(
            "INSERT INTO agents
             (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('a1', '智能体', '', '', '', 'claude', 'auto', 1)",
            [],
        )
        .unwrap();
        let task = create(
            &mut db,
            CreateTaskInput {
                title: "规划任务",
                description: "先规划",
                agent_id: "a1",
                project_id: None,
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("todo"),
                parent_task_id: None,
                requested_mode: RunMode::Plan,
            },
        )
        .unwrap()
        .task;
        let run_id: String = db
            .query_row(
                "SELECT id FROM agent_runs WHERE session_id=?1",
                [&task.session_id],
                |row| row.get(0),
            )
            .unwrap();
        db.execute(
            "UPDATE agent_runs SET status='completed' WHERE id=?1",
            [&run_id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO run_events
             (id, run_id, session_id, seq, event_type, input_json, created_at)
             VALUES ('plan-event', ?1, ?2, 1, 'plan',
                     '{\"planId\":\"p1\",\"revision\":1,\"title\":\"方案\"}', 'now')",
            rusqlite::params![run_id, task.session_id],
        )
        .unwrap();
        super::sync_from_run(&db, &task.session_id, "completed", "later").unwrap();
        assert_eq!(super::get(&db, &task.id).unwrap().status, "blocked");
        super::settle_finished(&db).unwrap();
        assert_eq!(super::get(&db, &task.id).unwrap().status, "blocked");
    }

    #[test]
    fn bridges_child_reply_into_parent_then_resumes_once() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES
               ('lead', 'Miku', '', '', '', 'cursor', 'auto', 2),
               ('coder', 'Coder', '', '', '', 'cursor', 'auto', 2);",
        )
        .unwrap();
        let parent = create(
            &mut db,
            CreateTaskInput {
                title: "父任务",
                description: "",
                agent_id: "lead",
                project_id: None,
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("backlog"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap()
        .task;
        let child = create(
            &mut db,
            CreateTaskInput {
                title: "子任务实现",
                description: "",
                agent_id: "coder",
                project_id: None,
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("backlog"),
                parent_task_id: Some(&parent.id),
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap()
        .task;
        db.execute(
            "INSERT INTO messages
             (id, session_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
             VALUES ('child-reply', ?1, 'assistant', '补丁已应用，测试通过。', 'coder', 'user', NULL, 'message', 't1')",
            [&child.session_id],
        )
        .unwrap();
        db.execute("UPDATE tasks SET status='done' WHERE id=?1", [&child.id])
            .unwrap();

        let first = super::maybe_resume_parent(&db, &child.session_id, "t2")
            .unwrap()
            .expect("should follow up parent");
        assert_eq!(first.parent_session_id, parent.session_id);
        assert_eq!(first.parent_agent_id, "lead");
        assert!(first.resume_run_id.is_some());

        let bridge_id = format!("bridge:{}", child.id);
        let (agent_id, audience_type, audience_id, content): (String, String, String, String) = db
            .query_row(
                "SELECT agent_id, audience_type, audience_id, content FROM messages WHERE id=?1",
                [&bridge_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(agent_id, "coder");
        assert_eq!(audience_type, "agent");
        assert_eq!(audience_id, "lead");
        assert!(content.contains("补丁已应用"));

        let second = super::maybe_resume_parent(&db, &child.session_id, "t3")
            .unwrap()
            .expect("bridge still reported");
        assert!(
            second.resume_run_id.is_none(),
            "parent already has queued resume"
        );
        let bridge_count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE id=?1",
                [&bridge_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bridge_count, 1);
    }

    #[test]
    fn follow_up_turn_in_child_does_not_resume_parent_again() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute_batch(
            "INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES
               ('lead', 'Miku', '', '', '', 'cursor', 'auto', 2),
               ('coder', 'Coder', '', '', '', 'cursor', 'auto', 2);",
        )
        .unwrap();
        let parent = create(
            &mut db,
            CreateTaskInput {
                title: "父任务",
                description: "",
                agent_id: "lead",
                project_id: None,
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("backlog"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap()
        .task;
        let child = create(
            &mut db,
            CreateTaskInput {
                title: "子任务实现",
                description: "",
                agent_id: "coder",
                project_id: None,
                project_ids: &[],
                source_session_id: None,
                origin_agent_id: None,
                status: Some("backlog"),
                parent_task_id: Some(&parent.id),
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap()
        .task;
        db.execute(
            "INSERT INTO messages
             (id, session_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
             VALUES ('child-reply', ?1, 'assistant', '修好了。', 'coder', 'user', NULL, 'message', 't1')",
            [&child.session_id],
        )
        .unwrap();
        db.execute("UPDATE tasks SET status='done' WHERE id=?1", [&child.id])
            .unwrap();
        let first = super::maybe_resume_parent(&db, &child.session_id, "t2")
            .unwrap()
            .unwrap();
        assert!(first.resume_run_id.is_some());
        db.execute(
            "UPDATE agent_runs SET status='completed' WHERE session_id=?1",
            [&parent.session_id],
        )
        .unwrap();

        // 用户在子任务里追问：开新一轮并跑完
        super::sync_from_run(&db, &child.session_id, "running", "t3").unwrap();
        assert_eq!(super::get(&db, &child.id).unwrap().status, "in_progress");
        db.execute("UPDATE tasks SET status='done' WHERE id=?1", [&child.id])
            .unwrap();
        let again = super::maybe_resume_parent(&db, &child.session_id, "t4")
            .unwrap()
            .unwrap();
        assert!(again.resume_run_id.is_none());
        assert!(
            super::maybe_resume_after_run(&db, &parent.session_id, "lead", "t5")
                .unwrap()
                .is_none()
        );
        let parent_runs: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE session_id=?1",
                [&parent.session_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(parent_runs, 1);
    }

    fn origin_fixture(db: &mut Connection) {
        crate::database::migrate(db).unwrap();
        db.execute_batch(
            "INSERT INTO agents
               (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks)
             VALUES ('lead', '负责人', '', '', '', 'cursor', 'auto', 1),
                    ('delegate', '测试库查询', '', '', '', 'cursor', 'auto', 1);
             INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('chat', '聊天', 'agent', 'lead', 'now', 'now');",
        )
        .unwrap();
    }

    fn origin_task(db: &mut Connection, status: &str) -> super::Task {
        create(
            db,
            CreateTaskInput {
                title: "测试库查询",
                description: "查 SIT 账号",
                agent_id: "delegate",
                project_id: None,
                project_ids: &[],
                source_session_id: Some("chat"),
                origin_agent_id: Some("lead"),
                status: Some(status),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap()
        .task
    }

    #[test]
    fn delegates_from_chat_session_with_visible_assignment_and_resume() {
        let mut db = Connection::open_in_memory().unwrap();
        origin_fixture(&mut db);
        let task = origin_task(&mut db, "backlog");

        let (origin_session, origin_agent): (Option<String>, Option<String>) = db
            .query_row(
                "SELECT origin_session_id, origin_agent_id FROM tasks WHERE id=?1",
                [&task.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(origin_session.as_deref(), Some("chat"));
        assert_eq!(origin_agent.as_deref(), Some("lead"));

        let assignment_id = format!("assign:{}", task.id);
        let (agent_id, audience_type, audience_id, kind): (String, String, String, String) = db
            .query_row(
                "SELECT agent_id, audience_type, audience_id, message_kind FROM messages WHERE id=?1",
                [&assignment_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(agent_id, "lead");
        assert_eq!(audience_type, "agent");
        assert_eq!(audience_id, "delegate");
        assert_eq!(kind, "assignment");

        db.execute(
            "INSERT INTO messages
             (id, session_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
             VALUES ('child-reply', ?1, 'assistant', 'SIT 有可用账号。', 'delegate', 'user', NULL, 'message', 't1')",
            [&task.session_id],
        )
        .unwrap();
        db.execute(
            "UPDATE tasks SET status='done', updated_at='t1' WHERE id=?1",
            [&task.id],
        )
        .unwrap();

        let first = super::maybe_resume_parent(&db, &task.session_id, "t2")
            .unwrap()
            .expect("origin should follow up");
        assert_eq!(first.parent_session_id, "chat");
        assert_eq!(first.parent_agent_id, "lead");
        assert!(first.resume_run_id.is_some());

        let bridge_id = format!("bridge:{}", task.id);
        let (bridge_agent, bridge_audience, bridge_content): (String, String, String) = db
            .query_row(
                "SELECT agent_id, audience_id, content FROM messages WHERE id=?1",
                [&bridge_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(bridge_agent, "delegate");
        assert_eq!(bridge_audience, "lead");
        assert!(bridge_content.contains("SIT 有可用账号"));

        let second = super::maybe_resume_parent(&db, &task.session_id, "t3")
            .unwrap()
            .expect("bridge still reported");
        assert!(second.resume_run_id.is_none(), "summary already queued");

        db.execute(
            "UPDATE agent_runs SET status='completed' WHERE session_id='chat'",
            [],
        )
        .unwrap();
        let third = super::maybe_resume_parent(&db, &task.session_id, "t4")
            .unwrap()
            .expect("bridge still reported");
        assert!(
            third.resume_run_id.is_none(),
            "already reported once, no duplicate summary"
        );
        let summaries: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE session_id='chat'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(summaries, 1, "only one summary run should ever be queued");
    }

    #[test]
    fn creating_a_task_for_yourself_does_not_mention_yourself() {
        let mut db = Connection::open_in_memory().unwrap();
        origin_fixture(&mut db);
        let task = create(
            &mut db,
            CreateTaskInput {
                title: "自己改标题",
                description: "",
                agent_id: "lead",
                project_id: None,
                project_ids: &[],
                source_session_id: Some("chat"),
                origin_agent_id: Some("lead"),
                status: Some("todo"),
                parent_task_id: None,
                requested_mode: RunMode::Auto,
            },
        )
        .unwrap()
        .task;
        let count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE id=?1",
                [format!("assign:{}", task.id)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn origin_summary_waits_until_lead_run_finishes() {
        let mut db = Connection::open_in_memory().unwrap();
        origin_fixture(&mut db);
        let task = origin_task(&mut db, "backlog");
        db.execute(
            "INSERT INTO messages
             (id, session_id, role, content, agent_id, audience_type, audience_id, message_kind, created_at)
             VALUES ('child-reply', ?1, 'assistant', 'SIT 有可用账号。', 'delegate', 'user', NULL, 'message', 't1')",
            [&task.session_id],
        )
        .unwrap();
        db.execute(
            "UPDATE tasks SET status='done', updated_at='t1' WHERE id=?1",
            [&task.id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO agent_runs
             (id, session_id, agent_id, runtime_id, assignment, status, created_at)
             VALUES ('lead-run', 'chat', 'lead', 'cursor', '继续排查', 'running', 't0')",
            [],
        )
        .unwrap();

        let deferred = super::maybe_resume_parent(&db, &task.session_id, "t2")
            .unwrap()
            .expect("bridge should still be written");
        assert!(deferred.resume_run_id.is_none(), "lead is still running");
        let queued: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM agent_runs WHERE session_id='chat' AND status='queued'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 0);

        db.execute(
            "UPDATE agent_runs SET status='completed', completed_at='t3' WHERE id='lead-run'",
            [],
        )
        .unwrap();
        let resumed = super::maybe_resume_after_run(&db, "chat", "lead", "t3")
            .unwrap()
            .expect("origin should resume after lead run ends");
        assert_eq!(resumed.parent_session_id, "chat");
        assert_eq!(resumed.parent_agent_id, "lead");
        assert!(resumed.resume_run_id.is_some());
    }

    #[test]
    fn origin_task_does_not_set_parent_run_for_same_turn_mentions() {
        let mut db = Connection::open_in_memory().unwrap();
        origin_fixture(&mut db);
        let task = origin_task(&mut db, "todo");
        let parent_run: Option<String> = db
            .query_row(
                "SELECT parent_run_id FROM agent_runs WHERE session_id=?1",
                [&task.session_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            parent_run.is_none(),
            "task run must stay a root run so assign_to can open a card"
        );
    }
}

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;

use crate::models::{InboxInput, InboxItem};

/// 这条收件箱挂在「会把结果说回主对话」的任务上：子任务，或从需求/任务对话里派出去的任务。
/// 未读只记主对话，不把这条会话再算一遍。
const DELEGATED_TASK: &str = "
EXISTS (
  SELECT 1 FROM tasks t
  WHERE (t.id = i.task_id OR t.session_id = i.session_id)
    AND (
      (t.parent_task_id IS NOT NULL AND TRIM(t.parent_task_id) != '')
      OR (
        t.origin_session_id IS NOT NULL
        AND TRIM(t.origin_session_id) != ''
        AND t.origin_session_id != t.session_id
      )
    )
)";

const SELECT_ITEM: &str = "
SELECT i.id, i.session_id, i.project_id, i.task_id, i.title, i.preview, i.status,
       CASE WHEN i.read != 0 OR __DELEGATED__ THEN 1 ELSE i.read END,
       i.created_at, i.read_message_id,
       CASE WHEN i.read != 0 OR __DELEGATED__ THEN 0 ELSE (
         SELECT COUNT(*) FROM messages u
         WHERE u.session_id = i.session_id
           AND u.role = 'user'
           AND EXISTS (
             SELECT 1 FROM messages a
             WHERE a.session_id = u.session_id
               AND a.role != 'user'
               AND COALESCE(a.message_kind, 'message') != 'assignment'
               AND a.id NOT LIKE 'bridge:%'
               AND COALESCE(a.audience_type, 'user') != 'agent'
               AND (a.created_at, a.id) > (u.created_at, u.id)
               AND (anchor.id IS NULL OR (a.created_at, a.id) > (anchor.created_at, anchor.id))
               AND NOT EXISTS (
                 SELECT 1 FROM messages mid
                 WHERE mid.session_id = u.session_id
                   AND mid.role = 'user'
                   AND (mid.created_at, mid.id) > (u.created_at, u.id)
                   AND (mid.created_at, mid.id) < (a.created_at, a.id)
               )
           )
       ) END,
       i.archived_at,
       (
         SELECT inst.channel_type
         FROM channel_session_bindings b
         JOIN channel_installations inst ON inst.id = b.installation_id
         WHERE b.session_id = i.session_id
         ORDER BY b.created_at DESC
         LIMIT 1
       ),
       (
         SELECT content FROM messages
         WHERE session_id = i.session_id AND role = 'user'
         ORDER BY created_at DESC, rowid DESC
         LIMIT 1
       ),
       (
         SELECT CASE
           WHEN b.chat_type = 'group' THEN COALESCE(
             NULLIF(TRIM(COALESCE(sender.display_name, json_extract(lm.source_meta_json, '$.senderName'))), ''),
             NULLIF(TRIM(g.display_name), ''),
             NULLIF(TRIM(g.note), ''),
             NULLIF(TRIM(sender.note), '')
           )
           ELSE COALESCE(
             NULLIF(TRIM(COALESCE(person.display_name, json_extract(lm.source_meta_json, '$.senderName'))), ''),
             NULLIF(TRIM(person.note), '')
           )
         END
         FROM channel_session_bindings b
         LEFT JOIN messages lm ON lm.id = (
           SELECT id FROM messages
           WHERE session_id = i.session_id AND role = 'user'
           ORDER BY created_at DESC, rowid DESC
           LIMIT 1
         )
         LEFT JOIN channel_allowed_users sender
           ON sender.installation_id = b.installation_id
          AND sender.channel_user_id = json_extract(lm.source_meta_json, '$.senderId')
         LEFT JOIN channel_allowed_users person
           ON person.installation_id = b.installation_id
          AND person.channel_user_id = b.chat_id
          AND b.chat_type = 'p2p'
         LEFT JOIN channel_groups g
           ON g.installation_id = b.installation_id
          AND g.chat_id = b.chat_id
          AND b.chat_type = 'group'
         WHERE b.session_id = i.session_id
         ORDER BY b.created_at DESC
         LIMIT 1
       )
FROM inbox_items i
LEFT JOIN messages anchor ON anchor.id = i.read_message_id
";

fn map_item(row: &Row) -> rusqlite::Result<InboxItem> {
    Ok(InboxItem {
        id: row.get(0)?,
        session_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        title: row.get(4)?,
        preview: row.get(5)?,
        status: row.get(6)?,
        read: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
        read_message_id: row.get(9)?,
        unread_count: row.get(10)?,
        archived_at: row.get(11)?,
        channel_type: row.get(12)?,
        prompt: row
            .get::<_, Option<String>>(13)?
            .map(|text| question_text(&text))
            .filter(|text| !text.is_empty()),
        channel_label: row
            .get::<_, Option<String>>(14)?
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty()),
    })
}

/// 最近一条用户消息里的提问。权限说明附在末尾，不拿来当标题。
fn question_text(content: &str) -> String {
    let mut text = content.trim();
    if let Some((question, tail)) = text.rsplit_once("\n\n") {
        let note = tail.trim();
        if note.contains("不要调用这些能力")
            || note.contains("不要呼叫這些能力")
            || note.contains("Do not use those capabilities")
            || note.contains("これらの機能は使わないでください")
            || note.contains("이 기능은 사용하지 마세요")
        {
            text = question.trim();
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn select_item() -> String {
    SELECT_ITEM.replace("__DELEGATED__", DELEGATED_TASK)
}

pub fn list(db: &Connection) -> Result<Vec<InboxItem>, String> {
    let mut statement = db
        .prepare(&format!(
            "{} WHERE i.archived_at IS NULL ORDER BY i.created_at DESC",
            select_item()
        ))
        .map_err(|error| error.to_string())?;
    let items = statement
        .query_map([], map_item)
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    Ok(items)
}

pub fn mark_read(db: &Connection, id: &str, message_id: Option<&str>) -> Result<(), String> {
    let message_id = message_id.map(str::trim).filter(|value| !value.is_empty());
    db.execute(
        "UPDATE inbox_items
         SET read=1, read_message_id=COALESCE(?2, read_message_id)
         WHERE id=?1",
        params![id, message_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn mark_unread(db: &Connection, id: &str) -> Result<(), String> {
    db.execute("UPDATE inbox_items SET read=0 WHERE id=?1", [id])
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn mark_all_read(db: &Connection) -> Result<(), String> {
    db.execute(
        "UPDATE inbox_items SET read=1, read_message_id=(
            SELECT m.id FROM messages m
            WHERE m.session_id = inbox_items.session_id
            ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1
         )
         WHERE archived_at IS NULL AND read=0",
        [],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn archive(db: &Connection, id: &str) -> Result<(), String> {
    db.execute(
        "UPDATE inbox_items SET archived_at=?1, read=1 WHERE id=?2",
        params![Utc::now().to_rfc3339(), id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn delete(db: &Connection, id: &str) -> Result<(), String> {
    db.execute("DELETE FROM inbox_items WHERE id=?1", [id])
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn upsert(db: &Connection, input: InboxInput) -> Result<InboxItem, String> {
    if !matches!(
        input.status.as_str(),
        "completed" | "failed" | "stopped" | "needs_input" | "needs_permission"
    ) {
        return Err(tr!("无效的收件箱状态"));
    }
    let title = input.title.trim();
    if title.is_empty() {
        return Err(tr!("收件箱标题不能为空"));
    }
    let preview = shorten_preview(&input.preview);
    let now = Utc::now().to_rfc3339();
    let existing: Option<String> = db
        .query_row(
            "SELECT id FROM inbox_items WHERE session_id=?1",
            [&input.session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    let id = existing.unwrap_or_else(|| Uuid::new_v4().to_string());
    db.execute(
        "INSERT INTO inbox_items
         (id, session_id, project_id, task_id, title, preview, status, read, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)
         ON CONFLICT(session_id) DO UPDATE SET
           project_id=excluded.project_id, task_id=excluded.task_id, title=excluded.title,
           preview=excluded.preview, status=excluded.status, read=0, created_at=excluded.created_at,
           archived_at=NULL",
        params![
            id,
            input.session_id,
            input
                .project_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty()),
            input
                .task_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty()),
            title,
            preview,
            input.status,
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    db.query_row(&format!("{} WHERE i.id=?1", select_item()), [&id], map_item)
        .map_err(|error| error.to_string())
}

/// 渠道消息刚落库时就把收件箱行亮出来。已读游标停在这条用户消息上，未读仍等回答结束后的原逻辑。
pub fn show_sent(
    db: &Connection,
    session_id: &str,
    project_id: Option<&str>,
    title: &str,
    preview: &str,
    user_message_id: Option<&str>,
) -> Result<(), String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(tr!("收件箱标题不能为空"));
    }
    let preview = shorten_preview(preview);
    let now = Utc::now().to_rfc3339();
    let project_id = project_id.map(str::trim).filter(|value| !value.is_empty());
    let existing: Option<String> = db
        .query_row(
            "SELECT id FROM inbox_items WHERE session_id=?1",
            [session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    if let Some(id) = existing {
        db.execute(
            "UPDATE inbox_items
             SET preview=?1, created_at=?2, archived_at=NULL
             WHERE id=?3",
            params![preview, now, id],
        )
        .map_err(|error| error.to_string())?;
        return Ok(());
    }
    db.execute(
        "INSERT INTO inbox_items
         (id, session_id, project_id, task_id, title, preview, status, read, read_message_id, created_at)
         VALUES (?1, ?2, ?3, NULL, ?4, ?5, 'completed', 1, ?6, ?7)",
        params![
            Uuid::new_v4().to_string(),
            session_id,
            project_id,
            title,
            preview,
            user_message_id.map(str::trim).filter(|value| !value.is_empty()),
            now
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn shorten_preview(source: &str) -> String {
    let preview = source
        .replace('\n', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if preview.is_empty() {
        return tr!("对话已结束");
    }
    let shortened: String = preview.chars().take(120).collect();
    if shortened.chars().count() < preview.chars().count() {
        format!("{shortened}…")
    } else {
        shortened
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{list, mark_read, upsert};
    use crate::models::InboxInput;

    fn setup() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute(
            "INSERT INTO chat_sessions
             (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('session-1', '对话', 'agent', 'miku', 't0', 't0')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES ('m1', 'session-1', 'user', '第一问', 't1'),
                    ('m2', 'session-1', 'assistant', '第一答', 't2'),
                    ('m3', 'session-1', 'user', '第二问', 't3')",
            [],
        )
        .unwrap();
        db
    }

    #[test]
    fn unread_count_starts_after_the_read_cursor() {
        let db = setup();
        let created = upsert(
            &db,
            InboxInput {
                session_id: "session-1".to_string(),
                project_id: None,
                task_id: None,
                title: "对话".to_string(),
                preview: "第一答".to_string(),
                status: "completed".to_string(),
            },
        )
        .unwrap();
        // 自己发出的两条不算，只剩助手回复
        assert_eq!(created.unread_count, 1);
        assert!(created.read_message_id.is_none());

        mark_read(&db, &created.id, Some("m1")).unwrap();
        let after_read = list(&db).unwrap();
        assert_eq!(after_read[0].unread_count, 0);
        assert_eq!(after_read[0].read_message_id.as_deref(), Some("m1"));

        let again = upsert(
            &db,
            InboxInput {
                session_id: "session-1".to_string(),
                project_id: None,
                task_id: None,
                title: "对话".to_string(),
                preview: "又有新回复".to_string(),
                status: "completed".to_string(),
            },
        )
        .unwrap();
        assert!(!again.read);
        assert_eq!(again.read_message_id.as_deref(), Some("m1"));
        assert_eq!(again.unread_count, 1);
        assert_eq!(again.prompt.as_deref(), Some("第二问"));
        assert!(again.channel_label.is_none());
    }

    #[test]
    fn one_question_is_one_unread_even_with_extra_replies() {
        let db = setup();
        db.execute(
            "INSERT INTO messages (id, session_id, role, content, message_kind, audience_type, created_at)
             VALUES
               ('m4', 'session-1', 'assistant', '补充一句', 'message', 'user', 't2a'),
               ('m5', 'session-1', 'assistant', '派了子任务', 'assignment', 'agent', 't2b'),
               ('bridge:child', 'session-1', 'assistant', '子任务回来说好了', 'message', 'agent', 't2c')",
            [],
        )
        .unwrap();
        let created = upsert(
            &db,
            InboxInput {
                session_id: "session-1".to_string(),
                project_id: None,
                task_id: None,
                title: "对话".to_string(),
                preview: "补充一句".to_string(),
                status: "completed".to_string(),
            },
        )
        .unwrap();
        assert_eq!(created.unread_count, 1);
    }

    #[test]
    fn delegated_task_sessions_are_not_unread() {
        let db = setup();
        db.execute(
            "INSERT INTO chat_sessions
             (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('child-session', '子任务', 'agent', 'miku', 't0', 't0')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages (id, session_id, role, content, created_at)
             VALUES ('c1', 'child-session', 'user', '去做', 't1'),
                    ('c2', 'child-session', 'assistant', '做好了', 't2')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO tasks
             (id, session_id, title, description, agent_id, status, created_at, updated_at, parent_task_id)
             VALUES ('child', 'child-session', '子任务', '', 'miku', 'done', 't0', 't0', 'parent')",
            [],
        )
        .unwrap();
        let created = upsert(
            &db,
            InboxInput {
                session_id: "child-session".to_string(),
                project_id: Some("project-1".to_string()),
                task_id: Some("child".to_string()),
                title: "子任务".to_string(),
                preview: "做好了".to_string(),
                status: "completed".to_string(),
            },
        )
        .unwrap();
        assert!(created.read);
        assert_eq!(created.unread_count, 0);
    }

    #[test]
    fn channel_list_label_uses_person_then_group_then_note() {
        let db = setup();
        db.execute(
            "INSERT INTO channel_installations
             (id, channel_type, name, target_type, target_id, created_at, updated_at)
             VALUES ('inst', 'feishu', '飞书', 'agent', 'miku', 't0', 't0')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO channel_allowed_users
             (installation_id, channel_user_id, display_name, note, created_at)
             VALUES ('inst', 'ou_a', '小明', '用户备注', 't0')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO channel_groups
             (installation_id, chat_id, display_name, note, created_at, updated_at)
             VALUES ('inst', 'oc_g', '产品群', '群备注', 't0', 't0')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO channel_session_bindings
             (id, installation_id, route_key, chat_id, chat_type, session_id, created_at)
             VALUES ('b1', 'inst', 'oc_g', 'oc_g', 'group', 'session-1', 't0')",
            [],
        )
        .unwrap();
        db.execute(
            "UPDATE messages SET source_meta_json=?1 WHERE id='m3'",
            [r#"{"senderId":"ou_a","senderName":"小明"}"#],
        )
        .unwrap();
        let created = upsert(
            &db,
            InboxInput {
                session_id: "session-1".to_string(),
                project_id: None,
                task_id: None,
                title: "群聊 · 旧标题".to_string(),
                preview: "回复".to_string(),
                status: "completed".to_string(),
            },
        )
        .unwrap();
        assert_eq!(created.prompt.as_deref(), Some("第二问"));
        assert_eq!(created.channel_label.as_deref(), Some("小明"));

        db.execute("UPDATE channel_allowed_users SET display_name=NULL", [])
            .unwrap();
        db.execute(
            "UPDATE messages SET source_meta_json=?1 WHERE id='m3'",
            [r#"{"senderId":"ou_a"}"#],
        )
        .unwrap();
        let group_name = list(&db).unwrap();
        assert_eq!(group_name[0].channel_label.as_deref(), Some("产品群"));

        db.execute("UPDATE channel_groups SET display_name=NULL", [])
            .unwrap();
        let note = list(&db).unwrap();
        assert_eq!(note[0].channel_label.as_deref(), Some("群备注"));
        assert_eq!(note[0].title, "群聊 · 旧标题");
    }
}

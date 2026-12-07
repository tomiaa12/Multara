//! 平台无关的入站管线：去重、白名单、群聊过滤、指令、会话绑定、防抖合并。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use chrono::Utc;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

use crate::database::AppState;
use crate::models::MessageAttachmentInput;

use super::feishu::api_for;
use super::pairing;
use super::store::{self, Binding};
use super::{CardAction, ChatType, InboundEvent, InboundMessage, Installation, MediaRef};

struct PendingBatch {
    installation: Installation,
    binding: Binding,
    message: InboundMessage,
    texts: Vec<String>,
    attachments: Vec<MessageAttachmentInput>,
}

static PENDING: OnceLock<Mutex<HashMap<String, PendingBatch>>> = OnceLock::new();

fn pending() -> &'static Mutex<HashMap<String, PendingBatch>> {
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn handle_event(app: &AppHandle, installation: &Installation, event: InboundEvent) {
    match event {
        InboundEvent::Message(message) => handle_message(app, installation, message),
        InboundEvent::CardAction(action) => handle_card_action(app, installation, action),
    }
}

fn handle_message(app: &AppHandle, installation: &Installation, mut message: InboundMessage) {
    let deduped = {
        let state = app.state::<AppState>();
        let db = state.lock_db();
        match db {
            Ok(db) => store::claim_inbound(&db, &installation.id, &message.message_id),
            Err(_) => return,
        }
    };
    if !deduped {
        return;
    }
    message.installation_id = installation.id.clone();

    if message.chat_type == ChatType::Group {
        if !installation.config.group_enabled {
            crate::diag::write(&format!(
                "CHANNEL {} {} 群消息已忽略，群聊开关是关的",
                installation.channel_type, installation.id
            ));
            return;
        }
        if !message.addressed_to_bot && !is_reply_to_bot(app, installation, &message) {
            return;
        }
        let known = app
            .state::<AppState>()
            .lock_db()
            .ok()
            .and_then(|db| store::get_group(&db, &installation.id, &message.chat_id))
            .and_then(|group| group.display_name)
            .filter(|name| !name.trim().is_empty());
        let name = if known.is_some() {
            None
        } else {
            message
                .chat_name
                .clone()
                .or_else(|| super::commands::lookup_group_name(app, installation, &message.chat_id))
        };
        if let Ok(db) = app.state::<AppState>().lock_db() {
            let _ = store::touch_group(&db, &installation.id, &message.chat_id, name.as_deref());
        }
    }

    let allowed = {
        let state = app.state::<AppState>();
        let db = state.lock_db();
        match db {
            Ok(db) => store::allowed_user(&db, &installation.id, &message.sender_id),
            Err(_) => None,
        }
    };
    let allowed = match allowed {
        Some(user) => Some(user),
        None => {
            if let Some(user) = auto_authorize(app, installation, &message) {
                Some(user)
            } else if try_pair(app, installation, &message) {
                return;
            } else {
                if pairing::allow_notice(&installation.id, &message.sender_id) {
                    send_notice(
                        app,
                        installation,
                        &message,
                        &tr!("你还没有绑定到 Multara。请在 Multara 的「集成」里查看配对码，然后直接发送这串数字。"),
                    );
                }
                return;
            }
        }
    };
    let Some(allowed) = allowed else {
        return;
    };
    if message.sender_name.is_none() {
        message.sender_name = saved_sender_name(Some(&allowed))
            .or_else(|| remember_sender_name(app, installation, &message.sender_id));
    }

    let code = current_pairing_code(app, installation);
    if !code.is_empty() && message.text.trim() == code {
        send_notice(
            app,
            installation,
            &message,
            &tr!("你已经绑定过了。直接说要做的事，不要再发送配对码。"),
        );
        return;
    }

    if handle_command(app, installation, &message) {
        return;
    }

    let group_has_target = message.chat_type == ChatType::Group
        && app
            .state::<AppState>()
            .lock_db()
            .ok()
            .and_then(|db| store::get_group(&db, &installation.id, &message.chat_id))
            .is_some_and(|group| store::group_has_target(&group));
    if !store::user_has_target(&allowed) && !group_has_target {
        if pairing::allow_notice(&installation.id, &message.sender_id) {
            send_notice(
                app,
                installation,
                &message,
                &tr!("还没有为你指定智能体或小队。请打开 Multara →「集成」→「授权用户」，为你的账号选择智能体或小队后再发消息。"),
            );
        }
        return;
    }

    let binding = match ensure_binding(app, installation, &allowed, &message) {
        Ok(binding) => binding,
        Err(error) => {
            send_notice(
                app,
                installation,
                &message,
                &tr!("无法创建会话：{error}", error = error),
            );
            return;
        }
    };

    if session_is_busy(app, &binding.session_id) {
        if is_stop_request(&message.text) {
            stop_session_runs(app, installation, &message, &binding.session_id);
            return;
        }
        send_notice(
            app,
            installation,
            &message,
            &tr!("当前还在处理上一条消息，请稍后再试；需要立刻停下时，发送「停止运行」或 /stop。"),
        );
        return;
    }

    let attachments = download_media(app, installation, &message);
    if message.text.is_empty() && attachments.is_empty() {
        return;
    }

    enqueue(app, installation, binding, message, attachments);
}

fn saved_sender_name(user: Option<&store::AllowedUser>) -> Option<String> {
    user.and_then(|item| item.display_name.clone())
        .filter(|name| !name.trim().is_empty())
}

fn lookup_sender_name(
    app: &AppHandle,
    installation: &Installation,
    sender_id: &str,
) -> Option<String> {
    api_for(app, &installation.id)
        .ok()
        .and_then(|(_, api)| api.user_name(sender_id))
}

fn remember_sender_name(
    app: &AppHandle,
    installation: &Installation,
    sender_id: &str,
) -> Option<String> {
    let name = lookup_sender_name(app, installation, sender_id)?;
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return Some(name);
    };
    if store::set_allowed_user_name(&db, &installation.id, sender_id, &name).is_err() {
        return Some(name);
    }
    Some(name)
}

fn is_reply_to_bot(app: &AppHandle, installation: &Installation, message: &InboundMessage) -> bool {
    let Some(parent) = message.parent_id.as_deref().or(message.root_id.as_deref()) else {
        return false;
    };
    let state = app.state::<AppState>();
    state
        .lock_db()
        .map(|db| store::is_outbound_message(&db, &installation.id, parent))
        .unwrap_or(false)
}

/// 配对码会在每次配对成功后轮换，连接线程里的配置副本可能已经过期，统一现读数据库。
fn auto_authorize(
    app: &AppHandle,
    installation: &Installation,
    message: &InboundMessage,
) -> Option<store::AllowedUser> {
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return None;
    };
    let config = store::get_installation(&db, &installation.id)
        .ok()
        .flatten()
        .map(|item| item.config)
        .unwrap_or_else(|| installation.config.clone());
    if config.pairing_required {
        return None;
    }
    drop(db);
    let name = lookup_sender_name(app, installation, &message.sender_id);
    let Ok(db) = state.lock_db() else {
        return None;
    };
    if store::add_allowed_user(
        &db,
        &installation.id,
        &message.sender_id,
        name.as_deref(),
        "owner",
    )
    .is_err()
    {
        return None;
    }
    let _ = store::apply_pair_defaults(&db, &installation.id, &message.sender_id, &config);
    store::allowed_user(&db, &installation.id, &message.sender_id)
}

fn current_pairing_code(app: &AppHandle, installation: &Installation) -> String {
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return installation.config.pairing_code.trim().to_string();
    };
    store::current_pairing_code(&db, &installation.id)
}

fn try_pair(app: &AppHandle, installation: &Installation, message: &InboundMessage) -> bool {
    let code = current_pairing_code(app, installation);
    let code = code.as_str();
    if code.is_empty() {
        return false;
    }
    let sender = message.sender_id.as_str();
    if pairing::is_locked(&installation.id, sender) {
        if pairing::allow_notice(&installation.id, sender) {
            send_notice(app, installation, message, &pairing::locked_notice());
        }
        return true;
    }
    let text = message.text.trim();
    let candidate = text.strip_prefix("/pair ").map(str::trim).unwrap_or(text);
    if candidate != code {
        // 只把看起来像在输配对码的消息记为失败，正常聊天不会把人锁住
        let attempted =
            text.starts_with("/pair ") || candidate.chars().count() == code.chars().count();
        if attempted && pairing::record_failure(&installation.id, sender) {
            send_notice(app, installation, message, &pairing::locked_notice());
            return true;
        }
        return false;
    }
    pairing::clear(&installation.id, sender);
    let name = lookup_sender_name(app, installation, &message.sender_id);
    // 一个配对码只能配对一个人：校验、加用户、换新码在同一个事务里。
    // 查姓名要走网络，放在拿数据库锁之前。
    let next_code = super::commands::generate_pairing_code();
    let rotated = {
        let state = app.state::<AppState>();
        let Ok(mut db) = state.lock_db() else {
            return false;
        };
        store::consume_pairing_code(
            &mut db,
            &installation.id,
            code,
            &message.sender_id,
            name.as_deref(),
            &next_code,
        )
    };
    let Ok(Some(next_code)) = rotated else {
        return false;
    };
    let _ = app.emit(
        "channel-paired",
        json!({
            "installationId": installation.id,
            "channelUserId": message.sender_id,
            "pairingCode": next_code,
        }),
    );
    send_notice(
        app,
        installation,
        message,
        &tr!("配对成功。请在 Multara 的「集成」→「授权用户」里为你指定智能体或小队，然后就可以发消息了。"),
    );
    true
}

fn handle_command(app: &AppHandle, installation: &Installation, message: &InboundMessage) -> bool {
    let text = message.text.trim();
    if !text.starts_with('/') {
        return false;
    }
    let mut parts = text.splitn(2, char::is_whitespace);
    let command = parts.next().unwrap_or_default().to_lowercase();
    let argument = parts.next().unwrap_or_default().trim();

    if let Some(reply) = crate::workflow::runtime::channel_command(
        app,
        &installation.id,
        &message.chat_id,
        command.as_str(),
        argument,
    ) {
        send_notice(app, installation, message, &reply);
        return true;
    }
    match command.as_str() {
        "/help" => send_notice(
            app,
            installation,
            message,
            &format!(
                "{}\n{}",
                tr!("可用指令：\n/new 开启新会话\n/stop 或「停止运行」中止当前运行\n/status 查看当前会话状态\n/project <需求名> 切换默认需求\n/help 显示这段说明"),
                tr!("/flow <工作流名> <内容> 启动工作流")
            ),
        ),
        "/new" => {
            let route_key = route_key(message);
            let state = app.state::<AppState>();
            if let Ok(db) = state.lock_db() {
                if let Ok(Some(binding)) =
                    store::active_binding(&db, &installation.id, &route_key)
                {
                    let _ = store::retire_binding(&db, &binding.id);
                }
            }
            send_notice(app, installation, message, &tr!("已开启新会话，下一条消息会创建新的对话。"));
        }
        "/stop" => {
            let route_key = route_key(message);
            let session_id = {
                let state = app.state::<AppState>();
                let Ok(db) = state.lock_db() else {
                    return true;
                };
                store::active_binding(&db, &installation.id, &route_key)
                    .ok()
                    .flatten()
                    .map(|binding| binding.session_id)
            };
            let Some(session_id) = session_id else {
                send_notice(app, installation, message, &tr!("当前没有正在运行的会话。"));
                return true;
            };
            stop_session_runs(app, installation, message, &session_id);
        }
        "/status" => {
            let route_key = route_key(message);
            let detail = {
                let state = app.state::<AppState>();
                let Ok(db) = state.lock_db() else {
                    return true;
                };
                store::active_binding(&db, &installation.id, &route_key)
                    .ok()
                    .flatten()
                    .map(|binding| {
                        let running: i64 = db
                            .query_row(
                                "SELECT COUNT(*) FROM agent_runs
                                 WHERE session_id=?1 AND status='running'",
                                [&binding.session_id],
                                |row| row.get(0),
                            )
                            .unwrap_or(0);
                        let queued: i64 = db
                            .query_row(
                                "SELECT COUNT(*) FROM agent_runs
                                 WHERE session_id=?1 AND status='queued'",
                                [&binding.session_id],
                                |row| row.get(0),
                            )
                            .unwrap_or(0);
                        (binding.session_id, running, queued)
                    })
            };
            let user = {
                let state = app.state::<AppState>();
                state
                    .lock_db()
                    .ok()
                    .and_then(|db| store::allowed_user(&db, &installation.id, &message.sender_id))
            };
            match detail {
                Some((session_id, running, queued)) => send_notice(
                    app,
                    installation,
                    message,
                    &tr!(
                        "目标：{target}\n会话：{session}\n运行中 {running} · 排队 {queued}",
                        target = target_label(user.as_ref()),
                        session = &session_id[..session_id.len().min(8)],
                        running = running,
                        queued = queued
                    ),
                ),
                None => send_notice(
                    app,
                    installation,
                    message,
                    &tr!("当前聊天还没有会话，直接发一条消息即可开始。"),
                ),
            }
        }
        "/project" => {
            if argument.is_empty() {
                send_notice(app, installation, message, &tr!("用法：/project 需求名"));
                return true;
            }
            let project = {
                let state = app.state::<AppState>();
                let Ok(db) = state.lock_db() else {
                    return true;
                };
                db.query_row(
                    "SELECT id, name FROM projects WHERE name=?1 AND archived_at IS NULL LIMIT 1",
                    [argument],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                )
                .ok()
            };
            let permitted = project.as_ref().is_some_and(|(project_id, _)| {
                let state = app.state::<AppState>();
                state
                    .lock_db()
                    .ok()
                    .and_then(|db| store::allowed_user(&db, &installation.id, &message.sender_id))
                    .is_none_or(|user| store::user_grant(&user).allows_project(project_id))
            });
            if project.is_some() && !permitted {
                send_notice(app, installation, message, &tr!("你没有这个需求的访问权限。"));
                return true;
            }
            match project {
                Some((project_id, name)) => {
                    let mut updated = installation.clone();
                    updated.project_id = Some(project_id);
                    let state = app.state::<AppState>();
                    if let Ok(db) = state.lock_db() {
                        let _ = store::save_installation(&db, &updated);
                    }
                    send_notice(
                        app,
                        installation,
                        message,
                        &tr!("默认需求已切换为「{name}」。新会话会挂到这个需求下。", name = name),
                    );
                }
                None => send_notice(app, installation, message, &tr!("没有找到这个需求。")),
            }
        }
        _ => send_notice(
            app,
            installation,
            message,
            &tr!("未知指令。发送 /help 查看可用指令。"),
        ),
    }
    true
}

fn target_label(user: Option<&store::AllowedUser>) -> String {
    let Some(user) = user.filter(|item| store::user_has_target(item)) else {
        return tr!("未配置");
    };
    let kind = if user.target_type.as_deref() == Some("squad") {
        tr!("小队")
    } else {
        tr!("智能体")
    };
    let id = user.target_id.as_deref().unwrap_or_default();
    format!("{kind} {id}")
}

fn session_is_busy(app: &AppHandle, session_id: &str) -> bool {
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return false;
    };
    db.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM agent_runs
             WHERE session_id=?1 AND status IN ('queued', 'running')
         )",
        [session_id],
        |row| row.get::<_, bool>(0),
    )
    .unwrap_or(false)
}

fn is_stop_request(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "/stop" | "stop" | "停止运行" | "停止運行" | "停止当前运行" | "停止目前執行"
    )
}

fn stop_session_runs(
    app: &AppHandle,
    installation: &Installation,
    message: &InboundMessage,
    session_id: &str,
) {
    let run_ids: Vec<String> = {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        let mut statement = db
            .prepare(
                "SELECT id FROM agent_runs
                 WHERE session_id=?1 AND status IN ('queued', 'running')",
            )
            .ok();
        statement
            .as_mut()
            .and_then(|statement| {
                statement
                    .query_map([session_id], |row| row.get(0))
                    .ok()
                    .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default()
    };
    if run_ids.is_empty() {
        send_notice(
            app,
            installation,
            message,
            &tr!("当前没有正在运行的智能体。"),
        );
        return;
    }
    for run_id in &run_ids {
        let _ = crate::executor::stop(app, run_id);
    }
    send_notice(app, installation, message, &tr!("已请求停止当前运行。"));
}

fn show_sent_in_inbox(
    app: &AppHandle,
    installation: &Installation,
    session_id: &str,
    preview: &str,
) {
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return;
    };
    let Ok((title, project_id)) = db.query_row(
        "SELECT title, project_id FROM chat_sessions WHERE id=?1",
        [session_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    ) else {
        return;
    };
    let user_message_id: Option<String> = db
        .query_row(
            "SELECT id FROM messages
             WHERE session_id=?1 AND role='user'
             ORDER BY created_at DESC, rowid DESC
             LIMIT 1",
            [session_id],
            |row| row.get(0),
        )
        .ok();
    if crate::ops::inbox::show_sent(
        &db,
        session_id,
        project_id.as_deref().or(installation.project_id.as_deref()),
        &title,
        preview,
        user_message_id.as_deref(),
    )
    .is_err()
    {
        return;
    }
    drop(db);
    let _ = app.emit("inbox-changed", ());
    let _ = app.emit("session-messages-changed", session_id.to_string());
}

fn binding_expired(db: &rusqlite::Connection, session_id: &str) -> bool {
    let last: Option<String> = db
        .query_row(
            "SELECT MAX(created_at) FROM messages WHERE session_id=?1",
            [session_id],
            |row| row.get(0),
        )
        .ok()
        .flatten();
    store::channel_session_expired(last.as_deref(), Utc::now())
}

fn route_key(message: &InboundMessage) -> String {
    match message
        .thread_id
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        Some(thread) => format!("{}:{}", message.chat_id, thread),
        None => message.chat_id.clone(),
    }
}

fn ensure_binding(
    app: &AppHandle,
    installation: &Installation,
    user: &store::AllowedUser,
    message: &InboundMessage,
) -> Result<Binding, String> {
    let key = route_key(message);
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    if let Some(binding) = store::active_binding(&db, &installation.id, &key)? {
        let busy = db
            .query_row(
                "SELECT EXISTS(
                     SELECT 1 FROM agent_runs
                     WHERE session_id=?1 AND status IN ('queued', 'running')
                 )",
                [&binding.session_id],
                |row| row.get::<_, bool>(0),
            )
            .unwrap_or(false);
        if busy || !binding_expired(&db, &binding.session_id) {
            return Ok(binding);
        }
        store::retire_binding(&db, &binding.id)?;
    }
    let group = if message.chat_type == ChatType::Group {
        store::get_group(&db, &installation.id, &message.chat_id)
    } else {
        None
    };
    let (target_type, target_id) =
        if let Some(group) = group.as_ref().filter(|item| store::group_has_target(item)) {
            (
                group.target_type.as_deref().unwrap_or(""),
                group.target_id.as_deref().unwrap_or("").trim(),
            )
        } else {
            (
                user.target_type
                    .as_deref()
                    .filter(|value| matches!(*value, "agent" | "squad"))
                    .ok_or_else(|| tr!("还没有为你指定智能体或小队"))?,
                user.target_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| tr!("还没有为你指定智能体或小队"))?,
            )
        };
    let target_name: String = db
        .query_row(
            if target_type == "squad" {
                "SELECT name FROM squads WHERE id=?1"
            } else {
                "SELECT name FROM agents WHERE id=?1"
            },
            [target_id],
            |row| row.get(0),
        )
        .map_err(|_| tr!("绑定的智能体或小队不存在"))?;
    let now = Utc::now().to_rfc3339();
    let session_id = uuid::Uuid::new_v4().to_string();
    let first_line: String = message
        .text
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(20)
        .collect();
    let chat_label = if message.chat_type == ChatType::P2p {
        tr!("私聊")
    } else {
        tr!("群聊")
    };
    let title = if first_line.trim().is_empty() {
        format!("{chat_label} · {target_name}")
    } else {
        format!("{chat_label} · {first_line}")
    };
    // 关闭「读取工作区文件」或需求不在授权范围内时不挂需求，运行就没有需求工作区。
    let grant = group
        .as_ref()
        .and_then(store::group_grant)
        .unwrap_or_else(|| store::user_grant(user));
    let project_id = installation
        .project_id
        .clone()
        .filter(|id| grant.read_files && grant.allows_project(id));
    db.execute(
        "INSERT INTO chat_sessions
         (id, project_id, title, target_type, target_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        rusqlite::params![session_id, project_id, title, target_type, target_id, now],
    )
    .map_err(|error| error.to_string())?;
    let project_ids: Vec<String> = project_id.into_iter().collect();
    crate::session::replace_linked_projects(&db, &session_id, &project_ids)?;
    store::create_binding(&db, &installation.id, &key, message, &session_id)
}

fn download_media(
    app: &AppHandle,
    installation: &Installation,
    message: &InboundMessage,
) -> Vec<MessageAttachmentInput> {
    if message.media.is_empty() {
        return Vec::new();
    }
    let Ok((_, api)) = api_for(app, &installation.id) else {
        return Vec::new();
    };
    let root = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("channel-media")
        .join(&installation.id)
        .join(&message.message_id);
    message
        .media
        .iter()
        .take(10)
        .filter_map(|media: &MediaRef| {
            let name = sanitize_file_name(&media.name);
            let suffix: String = media
                .file_key
                .chars()
                .rev()
                .take(6)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let dest = root.join(format!("{suffix}-{name}"));
            api.download_resource(&message.message_id, &media.file_key, &media.kind, &dest)
                .ok()?;
            let size = dest.metadata().ok()?.len();
            Some(MessageAttachmentInput {
                name,
                path: dest.to_string_lossy().to_string(),
                mime_type: guess_mime(&media.name),
                size,
            })
        })
        .collect()
}

fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '.' | '-' | '_' | ' ' | '(' | ')') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "attachment".to_string()
    } else {
        cleaned.chars().take(120).collect()
    }
}

fn guess_mime(name: &str) -> String {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or_default();
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain",
        "json" => "application/json",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
    .to_string()
}

fn enqueue(
    app: &AppHandle,
    installation: &Installation,
    binding: Binding,
    message: InboundMessage,
    attachments: Vec<MessageAttachmentInput>,
) {
    let key = format!("{}:{}", installation.id, binding.id);
    let mut guard = match pending().lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    let entry = guard.entry(key.clone()).or_insert_with(|| {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            flush(&app, &key);
        });
        PendingBatch {
            installation: installation.clone(),
            binding: binding.clone(),
            message: message.clone(),
            texts: Vec::new(),
            attachments: Vec::new(),
        }
    });
    if !message.text.trim().is_empty() {
        entry.texts.push(message.text.trim().to_string());
    }
    entry.attachments.extend(attachments);
    if entry.attachments.len() > 10 {
        entry.attachments.truncate(10);
    }
}

fn sender_grant(
    app: &AppHandle,
    installation: &Installation,
    sender_id: &str,
) -> super::grant::ChannelGrant {
    let state = app.state::<AppState>();
    state
        .lock_db()
        .ok()
        .and_then(|db| store::allowed_user(&db, &installation.id, sender_id))
        .map(|user| store::user_grant(&user))
        .unwrap_or_default()
}

/// 没有「修改工作区文件」权限时只能用 Plan 模式。
fn permitted_mode(
    grant: &super::grant::ChannelGrant,
    requested: Option<crate::models::RunMode>,
) -> Option<crate::models::RunMode> {
    if grant.write_files {
        requested
    } else {
        Some(crate::models::RunMode::Plan)
    }
}

fn flush(app: &AppHandle, key: &str) {
    let batch = pending().lock().ok().and_then(|mut map| map.remove(key));
    let Some(mut batch) = batch else {
        return;
    };
    if batch.texts.is_empty() && batch.attachments.is_empty() {
        return;
    }
    // 防抖期间会话可能已有运行；渠道消息不再 steer，直接提示忙，避免打断当前回合。
    if session_is_busy(app, &batch.binding.session_id) {
        let joined = batch.texts.join("\n\n");
        if is_stop_request(&joined) {
            stop_session_runs(
                app,
                &batch.installation,
                &batch.message,
                &batch.binding.session_id,
            );
            return;
        }
        send_notice(
            app,
            &batch.installation,
            &batch.message,
            &tr!("当前还在处理上一条消息，请稍后再试；需要立刻停下时，发送「停止运行」或 /stop。"),
        );
        return;
    }
    let raw_content = batch.texts.join("\n\n");
    let (parsed, requested_mode) = parse_mode_command(&raw_content);
    let grant = sender_grant(app, &batch.installation, &batch.message.sender_id);
    if crate::commands::referenced_requirement_ids(parsed)
        .iter()
        .any(|id| !grant.allows_project(id))
    {
        send_notice(
            app,
            &batch.installation,
            &batch.message,
            &tr!("消息里引用了你没有访问权限的需求。"),
        );
        return;
    }
    let requested_mode = permitted_mode(&grant, requested_mode);
    let note = super::grant::runtime_note(&grant);
    let content = if note.is_empty() {
        parsed.to_string()
    } else {
        format!("{parsed}\n\n{note}")
    };
    let meta = json!({
        "installationId": batch.installation.id,
        "chatId": batch.message.chat_id,
        "messageId": batch.message.message_id,
        "senderId": batch.message.sender_id,
        "senderName": batch.message.sender_name,
    });
    let typing = if super::is_feishu(&batch.installation.channel_type) {
        api_for(app, &batch.installation.id)
            .ok()
            .and_then(|(_, api)| api.add_typing(&batch.message.message_id).ok().flatten())
    } else {
        None
    };
    let result = crate::commands::send_channel_message(
        app,
        &batch.binding.session_id,
        &content,
        std::mem::take(&mut batch.attachments),
        &batch.installation.channel_type,
        meta,
        requested_mode,
    );
    match result {
        Ok(outcome) => {
            show_sent_in_inbox(
                app,
                &batch.installation,
                &batch.binding.session_id,
                &content,
            );
            let state = app.state::<AppState>();
            if let Ok(db) = state.lock_db() {
                for run_id in &outcome.run_ids {
                    let _ = store::insert_delivery(
                        &db,
                        &store::Delivery {
                            run_id: run_id.clone(),
                            session_id: batch.binding.session_id.clone(),
                            binding_id: batch.binding.id.clone(),
                            installation_id: batch.installation.id.clone(),
                            chat_id: batch.message.chat_id.clone(),
                            chat_type: batch.message.chat_type,
                            reply_to_message_id: Some(batch.message.message_id.clone()),
                            thread_id: batch.message.thread_id.clone(),
                            sender_id: Some(batch.message.sender_id.clone()),
                            typing_reaction_id: typing.clone(),
                        },
                    );
                }
            }
            if outcome.steered {
                // 追加进正在跑的 run：把表情挂到已有的 delivery 上，结束时统一删除。
                let state = app.state::<AppState>();
                if let Ok(db) = state.lock_db() {
                    let attached = db
                        .execute(
                            "UPDATE channel_run_deliveries
                             SET typing_reaction_id=COALESCE(typing_reaction_id, ?1)
                             WHERE session_id=?2 AND state='pending'",
                            rusqlite::params![typing, batch.binding.session_id],
                        )
                        .unwrap_or(0);
                    if attached == 0 {
                        if let Some(reaction) = typing.as_deref() {
                            if let Ok((_, api)) = api_for(app, &batch.installation.id) {
                                api.remove_typing(&batch.message.message_id, reaction);
                            }
                        }
                    }
                };
                return;
            }
        }
        Err(error) => {
            if let Some(reaction) = typing.as_deref() {
                if let Ok((_, api)) = api_for(app, &batch.installation.id) {
                    api.remove_typing(&batch.message.message_id, reaction);
                }
            }
            send_notice(
                app,
                &batch.installation,
                &batch.message,
                &tr!("没有把消息交给智能体：{error}", error = error),
            );
        }
    }
}

fn send_notice(app: &AppHandle, installation: &Installation, message: &InboundMessage, text: &str) {
    if !super::is_feishu(&installation.channel_type) {
        let sent = super::link::send_text(
            app,
            installation,
            super::link::TextTarget {
                chat_id: &message.chat_id,
                chat_type: message.chat_type,
                thread_id: message.thread_id.as_deref(),
                reply_to: Some(message.message_id.as_str()),
                sender_id: Some(message.sender_id.as_str()),
                text,
            },
        );
        if let Ok(sent) = sent {
            let state = app.state::<AppState>();
            if let Ok(db) = state.lock_db() {
                store::record_outbound(&db, &installation.id, &sent, None, "notice");
            };
        }
        return;
    }
    let Ok((_, api)) = api_for(app, &installation.id) else {
        return;
    };
    let (msg_type, content) = if looks_like_markdown(text) {
        (
            "interactive",
            crate::channel::feishu::card::markdown_card(text).to_string(),
        )
    } else {
        ("text", json!({ "text": text }).to_string())
    };
    let message_id = if message.chat_type == ChatType::P2p && message.thread_id.is_none() {
        api.send_message_raw(&message.chat_id, msg_type, &content)
    } else {
        api.reply(
            &message.message_id,
            msg_type,
            &content,
            message.thread_id.is_some(),
        )
    };
    if let Ok(sent) = message_id {
        let state = app.state::<AppState>();
        if let Ok(db) = state.lock_db() {
            store::record_outbound(&db, &installation.id, &sent, None, "notice");
        };
    }
}

pub fn looks_like_markdown(text: &str) -> bool {
    let markers = ["```", "**", "## ", "- ", "* ", "[", "`", "|"];
    markers.iter().any(|marker| text.contains(marker))
}

fn handle_card_action(app: &AppHandle, installation: &Installation, action: CardAction) {
    let allowed = {
        let state = app.state::<AppState>();
        is_owner(
            state
                .lock_db()
                .ok()
                .and_then(|db| store::allowed_user(&db, &installation.id, &action.operator_id))
                .as_ref()
                .map(|user| user.role.as_str()),
        )
    };
    if !allowed {
        return;
    }
    let kind = action
        .value
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if kind == "permission" {
        let run_id = action
            .value
            .get("runId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let request_id = action
            .value
            .get("requestId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let option_id = action
            .value
            .get("optionId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if !request_id.is_empty() && !option_id.is_empty() {
            let run = (!run_id.is_empty()).then_some(run_id);
            let _ = crate::executor::resolve_run_permission(app, run, request_id, option_id);
        }
    } else if kind == "question" {
        answer_question(app, installation, &action);
    } else if kind == "plan" {
        handle_plan_action(app, installation, &action);
    }
}

fn is_owner(role: Option<&str>) -> bool {
    role == Some("owner")
}

/// 点击提问卡片 = 发一条普通用户消息，走同一条执行路径。
fn answer_question(app: &AppHandle, installation: &Installation, action: &CardAction) {
    let Some(label) = action
        .value
        .get("label")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
    else {
        return;
    };
    let (run_id, delivery) = {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        let Some(run_id) = store::outbound_run(&db, &installation.id, &action.message_id) else {
            return;
        };
        let Some(delivery) = store::delivery_by_run(&db, &run_id) else {
            return;
        };
        (run_id, delivery)
    };
    let meta = json!({
        "installationId": installation.id,
        "chatId": delivery.chat_id,
        "messageId": action.message_id,
        "senderId": action.operator_id,
        "senderName": null,
        "answerToRunId": run_id,
    });
    let grant = sender_grant(app, installation, &action.operator_id);
    let Ok(outcome) = crate::commands::send_channel_message(
        app,
        &delivery.session_id,
        label,
        Vec::new(),
        &installation.channel_type,
        meta,
        permitted_mode(&grant, None),
    ) else {
        return;
    };
    let state = app.state::<AppState>();
    if let Ok(db) = state.lock_db() {
        for new_run in &outcome.run_ids {
            let _ = store::insert_delivery(
                &db,
                &store::Delivery {
                    run_id: new_run.clone(),
                    session_id: delivery.session_id.clone(),
                    binding_id: delivery.binding_id.clone(),
                    installation_id: installation.id.clone(),
                    chat_id: delivery.chat_id.clone(),
                    chat_type: delivery.chat_type,
                    reply_to_message_id: Some(action.message_id.clone()),
                    thread_id: delivery.thread_id.clone(),
                    sender_id: Some(action.operator_id.clone()),
                    typing_reaction_id: None,
                },
            );
        }
    };
}

fn handle_plan_action(app: &AppHandle, installation: &Installation, action: &CardAction) {
    let run_id = action
        .value
        .get("runId")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let plan_id = action
        .value
        .get("planId")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let revision = action
        .value
        .get("revision")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or_default();
    let plan_action = action
        .value
        .get("action")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let (delivery, locale) = {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        (
            store::delivery_by_run(&db, run_id),
            crate::app_locale::from_db(&db),
        )
    };
    let Some(delivery) = delivery else {
        return;
    };
    if plan_action == "refine" {
        if let Ok((_, api)) = api_for(app, &installation.id) {
            let _ = api.send_message_raw(
                &delivery.chat_id,
                "text",
                &json!({ "text": crate::plan_prompts::plan_card_text(locale).refine_hint })
                    .to_string(),
            );
        }
        return;
    }
    if !sender_grant(app, installation, &action.operator_id).write_files {
        if let Ok((_, api)) = api_for(app, &installation.id) {
            let _ = api.send_message_raw(
                &delivery.chat_id,
                "text",
                &json!({ "text": tr!("你没有修改工作区文件的权限，不能执行计划。") }).to_string(),
            );
        }
        return;
    }
    let source = crate::commands::MessageSource {
        source_type: installation.channel_type.clone(),
        meta: json!({
            "installationId": installation.id,
            "chatId": delivery.chat_id,
            "messageId": action.message_id,
            "senderId": action.operator_id,
            "senderName": null,
        }),
    };
    let result = crate::commands::plan_action_inner(
        app,
        crate::commands::PlanActionInput {
            session_id: delivery.session_id.clone(),
            plan_run_id: run_id.to_string(),
            plan_id: plan_id.to_string(),
            revision,
            action: plan_action.to_string(),
            feedback: None,
        },
        json!({
            "type": "channel",
            "id": action.operator_id,
        }),
        Some(source),
    );
    let Ok(result) = result else {
        return;
    };
    let state = app.state::<AppState>();
    let Ok(db) = state.lock_db() else {
        return;
    };
    for message in result.messages {
        let new_run = match message.turn_id {
            Some(turn_id) => db.query_row(
                "SELECT id FROM agent_runs WHERE turn_id=?1 ORDER BY created_at DESC LIMIT 1",
                [&turn_id],
                |row| row.get::<_, String>(0),
            ),
            None => db.query_row(
                "SELECT id FROM agent_runs
                 WHERE session_id=?1 AND created_at>=?2
                 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                rusqlite::params![delivery.session_id, message.created_at],
                |row| row.get::<_, String>(0),
            ),
        };
        let Ok(new_run) = new_run else {
            continue;
        };
        let _ = store::insert_delivery(
            &db,
            &store::Delivery {
                run_id: new_run,
                session_id: delivery.session_id.clone(),
                binding_id: delivery.binding_id.clone(),
                installation_id: installation.id.clone(),
                chat_id: delivery.chat_id.clone(),
                chat_type: delivery.chat_type,
                reply_to_message_id: Some(action.message_id.clone()),
                thread_id: delivery.thread_id.clone(),
                sender_id: Some(action.operator_id.clone()),
                typing_reaction_id: None,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{is_owner, is_stop_request, parse_mode_command};
    use crate::models::RunMode;

    #[test]
    fn parses_plan_and_agent_commands() {
        assert_eq!(
            parse_mode_command("/plan 先梳理风险"),
            ("先梳理风险", Some(RunMode::Plan))
        );
        assert_eq!(
            parse_mode_command("/agent 开始执行"),
            ("开始执行", Some(RunMode::Agent))
        );
        assert_eq!(parse_mode_command("普通消息"), ("普通消息", None));
    }

    #[test]
    fn card_actions_require_owner_role() {
        assert!(is_owner(Some("owner")));
        assert!(!is_owner(Some("member")));
        assert!(!is_owner(None));
    }

    #[test]
    fn recognizes_stop_phrases() {
        assert!(is_stop_request("/stop"));
        assert!(is_stop_request("停止运行"));
        assert!(is_stop_request(" STOP "));
        assert!(!is_stop_request("不要停止运行啊"));
        assert!(!is_stop_request("帮我写这个"));
    }
}

fn parse_mode_command(content: &str) -> (&str, Option<crate::models::RunMode>) {
    let content = content.trim();
    if let Some(value) = content.strip_prefix("/plan ") {
        return (value.trim(), Some(crate::models::RunMode::Plan));
    }
    if let Some(value) = content.strip_prefix("/agent ") {
        return (value.trim(), Some(crate::models::RunMode::Agent));
    }
    (content, None)
}

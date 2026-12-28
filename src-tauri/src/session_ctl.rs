//! 智能体经 `MULTARA_CTL` 在运行中派单、讨论、取消或留言。

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::{ctl::RunCtx, database::AppState, executor};

#[derive(Debug)]
pub struct SessionCtlError {
    pub code: &'static str,
    pub message: String,
}

impl SessionCtlError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({ "ok": false, "code": self.code, "message": self.message })
    }
}

fn text(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn session_id_of(app: &AppHandle, run_id: &str) -> Option<String> {
    let state = app.state::<AppState>();
    let db = state.lock_db().ok()?;
    db.query_row(
        "SELECT session_id FROM agent_runs WHERE id=?1",
        [run_id],
        |row| row.get(0),
    )
    .ok()
}

fn fail_visible(app: &AppHandle, run_id: &str, message: &str) {
    if let Some(session_id) = session_id_of(app, run_id) {
        if let Ok(db) = app.state::<AppState>().lock_db() {
            crate::ops::delegation::user_visible_error(
                &db,
                &session_id,
                message,
                &chrono::Utc::now().to_rfc3339(),
            );
        }
        let _ = app.emit("session-messages-changed", session_id);
    }
}

pub fn dispatch(
    app: &AppHandle,
    ctx: &RunCtx,
    method: &str,
    args: &Value,
) -> Result<Value, SessionCtlError> {
    let now = chrono::Utc::now().to_rfc3339();
    match method {
        "changed" => {
            let session = text(args, "sessionId").ok_or_else(|| {
                SessionCtlError::new("session.invalid_args", tr!("聊天不存在"))
            })?;
            let _ = app.emit("session-messages-changed", session.clone());
            if let Some(source) = text(args, "sourceSessionId") {
                let _ = app.emit("session-messages-changed", source);
            }
            if let (Some(run), Some(agent)) = (text(args, "runId"), text(args, "agentId")) {
                executor::notify_run(app, &run, &session, &agent, "queued");
            }
            executor::dispatch(app.clone());
            Ok(json!({ "ok": true }))
        }
        "stop-chat" => {
            let session = text(args, "sessionId").ok_or_else(|| {
                SessionCtlError::new("session.invalid_args", tr!("聊天不存在"))
            })?;
            let selected = text(args, "runId");
            let targets = {
                let state = app.state::<AppState>();
                let db = state
                    .lock_db()
                    .map_err(|error| SessionCtlError::new("session.internal", error))?;
                let check = || -> Result<Vec<String>, String> {
                    crate::cli::ensure_session_chat_write(&db, &ctx.run_id, "stop")?;
                    let targets = crate::ops::cli_session::stop_targets(
                        &db,
                        Some(&ctx.run_id),
                        &session,
                        selected.as_deref(),
                    )?;
                    crate::ops::cli_session::ensure_stop_scope(
                        &db,
                        Some(&ctx.run_id),
                        &session,
                        &targets,
                    )?;
                    Ok(targets)
                };
                check().map_err(|error| SessionCtlError::new("session.failed", error))?
            };
            let mut stopped = Vec::new();
            for run in targets {
                let active = {
                    let state = app.state::<AppState>();
                    let db = state
                        .lock_db()
                        .map_err(|error| SessionCtlError::new("session.internal", error))?;
                    db.query_row(
                        "SELECT status IN ('queued','running') FROM agent_runs WHERE id=?1",
                        [&run],
                        |row| row.get::<_, bool>(0),
                    )
                    .unwrap_or(false)
                };
                if active {
                    executor::stop(app, &run)
                        .map_err(|error| SessionCtlError::new("session.failed", error))?;
                }
                stopped.push(run);
            }
            let _ = app.emit("session-messages-changed", session.clone());
            Ok(json!({
                "ok": true,
                "value": { "sessionId": session, "stoppedRunIds": stopped }
            }))
        }
        "reply" => Err(SessionCtlError::new(
            "session.removed",
            tr!("session reply 已废弃。派活用 multara session delegate --to <id> --brief \"…\"；中途留言用 multara session note --text \"…\"。"),
        )),
        "delegate" => {
            let target = text(args, "to")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --to")))?;
            let brief = text(args, "brief")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --brief")))?;
            let after = text(args, "after");
            let sent = {
                let state = app.state::<AppState>();
                let db = state
                    .lock_db()
                    .map_err(|error| SessionCtlError::new("session.internal", error))?;
                crate::ops::delegation::delegate(
                    &db,
                    &ctx.run_id,
                    &target,
                    &brief,
                    after.as_deref(),
                    &now,
                )
                .map_err(|error| {
                    fail_visible(app, &ctx.run_id, &error);
                    SessionCtlError::new("session.failed", error)
                })?
            };
            let _ = app.emit("session-messages-changed", sent.session_id.clone());
            executor::dispatch(app.clone());
            Ok(json!({
                "ok": true,
                "delegationId": sent.id,
                "status": sent.status,
                "hint": "结果回来会叫你，现在可以结束本轮",
            }))
        }
        "reference" => {
            let agent = text(args, "agent")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --agent")))?;
            let reason = text(args, "reason")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --reason")))?;
            let state = app.state::<AppState>();
            let db = state
                .lock_db()
                .map_err(|error| SessionCtlError::new("session.internal", error))?;
            crate::ops::delegation::reference(&db, &ctx.run_id, &agent, &reason, &now).map_err(
                |error| {
                    fail_visible(app, &ctx.run_id, &error);
                    SessionCtlError::new("session.failed", error)
                },
            )?;
            Ok(json!({ "ok": true }))
        }
        "cancel" => {
            let id = text(args, "delegation").ok_or_else(|| {
                SessionCtlError::new("session.invalid_args", tr!("缺少 --delegation"))
            })?;
            let outcome = {
                let state = app.state::<AppState>();
                let db = state
                    .lock_db()
                    .map_err(|error| SessionCtlError::new("session.internal", error))?;
                crate::ops::delegation::cancel(&db, &id, &now).map_err(|error| {
                    fail_visible(app, &ctx.run_id, &error);
                    SessionCtlError::new("session.failed", error)
                })?
            };
            let _ = app.emit("session-messages-changed", outcome.session_id.clone());
            for (run_id, agent_id) in &outcome.queued {
                executor::notify_run(app, run_id, &outcome.session_id, agent_id, "queued");
            }
            executor::dispatch(app.clone());
            Ok(json!({ "ok": true }))
        }
        "discuss" => {
            let with = text(args, "with")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --with")))?;
            let topic = text(args, "topic")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --topic")))?;
            let turns = args.get("turns").and_then(Value::as_i64);
            let sent = {
                let state = app.state::<AppState>();
                let db = state
                    .lock_db()
                    .map_err(|error| SessionCtlError::new("session.internal", error))?;
                crate::ops::delegation::discuss(&db, &ctx.run_id, &with, &topic, turns, &now)
                    .map_err(|error| {
                        fail_visible(app, &ctx.run_id, &error);
                        SessionCtlError::new("session.failed", error)
                    })?
            };
            let _ = app.emit("session-messages-changed", sent.session_id.clone());
            executor::dispatch(app.clone());
            Ok(json!({
                "ok": true,
                "delegationId": sent.id,
                "status": sent.status,
            }))
        }
        "next" => {
            let target = text(args, "to")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --to")))?;
            let state = app.state::<AppState>();
            let db = state
                .lock_db()
                .map_err(|error| SessionCtlError::new("session.internal", error))?;
            crate::ops::delegation::next_speaker(&db, &ctx.run_id, &target).map_err(|error| {
                fail_visible(app, &ctx.run_id, &error);
                SessionCtlError::new("session.failed", error)
            })?;
            Ok(json!({ "ok": true }))
        }
        "note" => {
            let body = text(args, "text")
                .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --text")))?;
            let message_id = {
                let state = app.state::<AppState>();
                let db = state
                    .lock_db()
                    .map_err(|error| SessionCtlError::new("session.internal", error))?;
                crate::ops::delegation::note(&db, &ctx.run_id, &body, &now).map_err(|error| {
                    fail_visible(app, &ctx.run_id, &error);
                    SessionCtlError::new("session.failed", error)
                })?
            };
            if let Some(session_id) = session_id_of(app, &ctx.run_id) {
                let _ = app.emit("session-messages-changed", session_id);
            }
            Ok(json!({ "ok": true, "messageId": message_id }))
        }
        _ => Err(SessionCtlError::new(
            "session.unknown_method",
            tr!(
                "未知命令：multara {resource} {verb}",
                resource = "session",
                verb = method
            ),
        )),
    }
}

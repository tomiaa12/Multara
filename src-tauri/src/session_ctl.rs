//! 智能体经 `MULTARA_CTL` 在运行中回报一条中途进展（`session.reply`）。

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

fn flag_bool(args: &Value, key: &str) -> bool {
    match args.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => value == "true" || value == "1",
        _ => false,
    }
}

fn text(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub fn dispatch(
    app: &AppHandle,
    ctx: &RunCtx,
    method: &str,
    args: &Value,
) -> Result<Value, SessionCtlError> {
    if method != "reply" {
        return Err(SessionCtlError::new(
            "session.unknown_method",
            tr!(
                "未知命令：multara {resource} {verb}",
                resource = "session",
                verb = method
            ),
        ));
    }
    let target = text(args, "to");
    let text = text(args, "text")
        .ok_or_else(|| SessionCtlError::new("session.invalid_args", tr!("缺少 --text")))?;
    let outside = flag_bool(args, "outside");
    let comment = flag_bool(args, "comment");
    let need_reply = flag_bool(args, "needReply") || flag_bool(args, "need-reply");
    if outside && comment {
        return Err(SessionCtlError::new(
            "session.invalid_args",
            tr!("不能同时使用 --outside 和 --comment"),
        ));
    }
    if target.is_some() && (outside || comment) {
        return Err(SessionCtlError::new(
            "session.invalid_args",
            tr!("--to 不能和 --outside 或 --comment 一起用"),
        ));
    }
    if need_reply && target.is_none() {
        return Err(SessionCtlError::new(
            "session.invalid_args",
            tr!("--need-reply 只能和 --to 一起用"),
        ));
    }
    let delivery = if comment {
        crate::ops::session::ReplyDelivery::Comment
    } else if outside {
        crate::ops::session::ReplyDelivery::Outside
    } else {
        crate::ops::session::ReplyDelivery::Notify
    };
    let now = chrono::Utc::now().to_rfc3339();
    if let Some(target) = target {
        let sent = {
            let state = app.state::<AppState>();
            let db = state
                .lock_db()
                .map_err(|error| SessionCtlError::new("session.internal", error))?;
            crate::ops::session::assign_to(&db, &ctx.run_id, &target, &text, need_reply, &now)
                .map_err(|error| SessionCtlError::new("session.failed", error))?
        };
        let _ = app.emit("session-messages-changed", sent.session_id.clone());
        let _ = app.emit("inbox-changed", ());
        executor::notify_run(
            app,
            &sent.run_id,
            &sent.session_id,
            &sent.agent_id,
            "queued",
        );
        executor::dispatch(app.clone());
        return Ok(json!({
            "ok": true,
            "messageId": sent.message_id,
            "runId": sent.run_id,
            "agentId": sent.agent_id,
        }));
    }
    let result = {
        let state = app.state::<AppState>();
        let db = state
            .lock_db()
            .map_err(|error| SessionCtlError::new("session.internal", error))?;
        crate::ops::session::reply(&db, &ctx.run_id, &text, &now, delivery)
            .map_err(|error| SessionCtlError::new("session.failed", error))?
    };
    let _ = app.emit("session-messages-changed", result.session_id.clone());
    let _ = app.emit("inbox-changed", ());
    if result.enqueued {
        if let (Some(run_id), Some(agent_id)) =
            (result.leader_run_id.as_deref(), result.leader_agent_id.as_deref())
        {
            executor::notify_run(app, run_id, &result.session_id, agent_id, "queued");
            executor::dispatch(app.clone());
        }
    }
    Ok(json!({
        "ok": true,
        "messageId": result.message_id,
        "leaderRunId": result.leader_run_id,
    }))
}

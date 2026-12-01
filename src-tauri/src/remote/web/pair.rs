//! `POST /__multara/pair {code, deviceName}`：校验配对码 → 主机确认（长轮询）→ 建设备 → 写 Cookie。

use std::net::SocketAddr;

use serde::Deserialize;
use serde_json::json;
use tauri::Manager;

use super::{
    http::{Request, Response, STATUS_BAD_REQUEST, STATUS_FORBIDDEN, STATUS_OK, STATUS_TOO_MANY},
    session, WebCtx,
};
use crate::database::AppState;
use crate::remote::{
    pairing::{self, CodeError, Denied, PairingRequest},
    server, store,
};

const MAX_DEVICE_NAME_CHARS: usize = 64;
const MAX_USER_AGENT_CHARS: usize = 256;
pub const REASON_REJECTED: &str = "rejected";
pub const REASON_TIMEOUT: &str = "timeout";
pub const REASON_BAD_CODE: &str = "bad_code";
pub const REASON_LOCKED: &str = "locked";
pub const REASON_BUSY: &str = "busy";

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PairBody {
    code: String,
    device_name: String,
}

fn fail(status: u16, reason: &str) -> Response {
    Response::json(status, json!({ "ok": false, "reason": reason }))
}

fn truncate(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

pub fn handle(ctx: &WebCtx, request: &Request, peer: SocketAddr) -> Response {
    let Ok(body) = serde_json::from_slice::<PairBody>(&request.body) else {
        return Response::status(STATUS_BAD_REQUEST);
    };
    let ip = peer.ip().to_canonical().to_string();
    let address = format!("{ip}:{}", peer.port());
    let device_name = Some(truncate(&body.device_name, MAX_DEVICE_NAME_CHARS))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| tr!("未命名设备"));
    let user_agent = truncate(
        request.header("user-agent").unwrap_or_default(),
        MAX_USER_AGENT_CHARS,
    );
    let audit = |outcome: &str, error: &str| {
        if let Ok(db) = ctx.app.state::<AppState>().lock_db() {
            store::insert_audit(
                &db,
                &store::AuditEntry {
                    device_name: device_name.clone(),
                    action: "pair".into(),
                    outcome: outcome.into(),
                    detail: json!({ "address": address, "kind": store::DEVICE_KIND_WEB, "error": error }),
                    ..store::AuditEntry::default()
                },
            );
        }
    };
    if pairing::pending_count_from(&ip) >= server::MAX_UNPAIRED_PER_IP {
        return fail(STATUS_TOO_MANY, REASON_BUSY);
    }
    if let Err(error) = pairing::verify_code(&ip, &body.code) {
        audit("denied", &error.message());
        return match error {
            CodeError::Locked => fail(STATUS_TOO_MANY, REASON_LOCKED),
            CodeError::Invalid => fail(STATUS_FORBIDDEN, REASON_BAD_CODE),
        };
    }
    let token = session::new_token();
    let fingerprint = session::fingerprint(&token);
    let confirmed = pairing::await_confirmation(
        &ctx.app,
        &PairingRequest {
            device_name: &device_name,
            fingerprint: &fingerprint,
            address: &address,
            kind: store::DEVICE_KIND_WEB,
            user_agent: &user_agent,
            transport: if ctx.https {
                server::TRANSPORT_HTTPS
            } else {
                server::TRANSPORT_HTTP
            },
        },
    );
    match confirmed {
        Ok(device) => {
            if let Ok(db) = ctx.app.state::<AppState>().lock_db() {
                store::audit_device(
                    &db,
                    &device.id,
                    "pair",
                    None,
                    None,
                    "ok",
                    json!({ "address": address, "kind": store::DEVICE_KIND_WEB }),
                );
            }
            Response::json(STATUS_OK, json!({ "ok": true }))
                .with_cookie(session::set_cookie(&token, ctx.https))
        }
        Err(denied) => {
            audit("denied", &denied.message());
            let reason = match denied {
                Denied::Timeout => REASON_TIMEOUT,
                Denied::Rejected | Denied::Failed(_) => REASON_REJECTED,
            };
            fail(STATUS_FORBIDDEN, reason)
        }
    }
}

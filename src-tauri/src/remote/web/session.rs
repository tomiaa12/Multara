//! 网页设备凭据：`HttpOnly` Cookie 里的随机令牌；主机只存 `web:<sha256(令牌)>`，
//! 复用 `remote_devices.fingerprint` 列。30 天未使用（`last_seen_at`）失效。

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rusqlite::Connection;
use serde_json::json;
use sha2::{Digest, Sha256};
use tauri::{Emitter, Manager};

use super::{
    http::{Request, Response, STATUS_OK},
    WebCtx,
};
use crate::database::AppState;
use crate::remote::{identity, server, store, terminals};

pub const COOKIE_NAME: &str = "multara_web";
pub const FINGERPRINT_PREFIX: &str = "web:";
pub const SESSION_DAYS: i64 = 30;
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// 32 字节随机（两个 UUID v4），十六进制。
pub fn new_token() -> String {
    crate::ui_host::random_token()
}

pub fn fingerprint(token: &str) -> String {
    let digest: String = Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{FINGERPRINT_PREFIX}{digest}")
}

pub fn token_from_cookie(header: Option<&str>) -> Option<&str> {
    header?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE_NAME)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

pub fn set_cookie(token: &str, https: bool) -> String {
    cookie(token, SESSION_DAYS * SECONDS_PER_DAY, https)
}

pub fn clear_cookie(https: bool) -> String {
    cookie("", 0, https)
}

fn cookie(value: &str, max_age: i64, https: bool) -> String {
    let secure = if https { "; Secure" } else { "" };
    format!("{COOKIE_NAME}={value}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age}{secure}")
}

/// 以最近一次连接为准；从未连过则以配对时间为准；时间解析不了按已过期处理。
pub fn expired(device: &store::Device, now: DateTime<Utc>) -> bool {
    device
        .last_seen_at
        .as_deref()
        .unwrap_or(&device.paired_at)
        .parse::<DateTime<Utc>>()
        .map_or(true, |at| now - at > ChronoDuration::days(SESSION_DAYS))
}

pub enum Session {
    None,
    Paired(store::Device),
    Expired(store::Device),
}

pub fn lookup(db: &Connection, token: Option<&str>) -> Result<Session, String> {
    let Some(token) = token else {
        return Ok(Session::None);
    };
    Ok(
        match store::device_by_fingerprint(db, &fingerprint(token))? {
            None => Session::None,
            Some(device) if expired(&device, Utc::now()) => Session::Expired(device),
            Some(device) => Session::Paired(device),
        },
    )
}

/// 删除设备并断开（过期、退出共用），`action` 写入审计。
pub fn remove_device(ctx: &WebCtx, device_id: &str, action: &str) {
    if let Ok(db) = ctx.app.state::<AppState>().lock_db() {
        store::audit_device(
            &db,
            device_id,
            action,
            None,
            None,
            "ok",
            serde_json::Value::Null,
        );
        let _ = store::delete_device(&db, device_id);
    }
    server::disconnect_device(device_id);
    terminals::close_all(&ctx.app, device_id);
    let _ = ctx.app.emit(server::DEVICES_CHANGED_EVENT, ());
}

/// 读取并校验请求里的会话；过期设备在这里删除。
pub fn current(ctx: &WebCtx, request: &Request) -> Result<Session, String> {
    let token = token_from_cookie(request.header("cookie"));
    let session = {
        let state = ctx.app.state::<AppState>();
        let db = state.lock_db()?;
        lookup(&db, token)?
    };
    if let Session::Expired(device) = &session {
        remove_device(ctx, &device.id, "expired");
    }
    Ok(session)
}

/// `GET /__multara/session`：已配对时重新下发 Cookie 续期。未配对只给主机名与协议（HTTPS 附指纹供核对）。
pub fn handle(ctx: &WebCtx, request: &Request) -> Response {
    let session = current(ctx, request).unwrap_or(Session::None);
    let paired = matches!(session, Session::Paired(_));
    let mut body = json!({
        "paired": paired,
        "hostName": identity::local_device_name(),
        "https": ctx.https,
    });
    if ctx.https {
        body["fingerprint"] = json!(ctx.fingerprint);
    }
    let response = Response::json(STATUS_OK, body);
    match (&session, token_from_cookie(request.header("cookie"))) {
        (Session::Paired(_), Some(token)) => response.with_cookie(set_cookie(token, ctx.https)),
        (Session::Expired(_), _) => response.with_cookie(clear_cookie(ctx.https)),
        _ => response,
    }
}

/// `POST /__multara/logout`：等同主机端「移除」本设备。
pub fn logout(ctx: &WebCtx, request: &Request) -> Response {
    if let Ok(Session::Paired(device)) = current(ctx, request) {
        remove_device(ctx, &device.id, "logout");
    }
    Response::json(STATUS_OK, json!({ "ok": true })).with_cookie(clear_cookie(ctx.https))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(paired_at: &str, last_seen_at: Option<&str>) -> store::Device {
        store::Device {
            id: "d".into(),
            name: "phone".into(),
            owner_note: String::new(),
            fingerprint: String::new(),
            group_id: "g".into(),
            paired_at: paired_at.into(),
            last_seen_at: last_seen_at.map(str::to_string),
            last_address: None,
            kind: store::DEVICE_KIND_WEB.into(),
            user_agent: String::new(),
            avatar: String::new(),
        }
    }

    #[test]
    fn fingerprint_is_prefixed_sha256_of_token() {
        let token = new_token();
        assert_eq!(token.len(), 64);
        let value = fingerprint(&token);
        assert!(value.starts_with("web:"));
        assert_eq!(value.len(), FINGERPRINT_PREFIX.len() + 64);
        assert!(!value.contains(&token));
        assert_eq!(value, fingerprint(&token));
        assert_ne!(value, fingerprint(&new_token()));
        assert_eq!(
            fingerprint("abc"),
            "web:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parses_cookie_header() {
        assert_eq!(
            token_from_cookie(Some("a=1; multara_web=tok; b=2")),
            Some("tok")
        );
        assert_eq!(token_from_cookie(Some("multara_web=tok")), Some("tok"));
        assert_eq!(token_from_cookie(Some("multara_web_x=tok; other=1")), None);
        assert_eq!(token_from_cookie(Some("multara_web=")), None);
        assert_eq!(token_from_cookie(None), None);
    }

    #[test]
    fn cookie_attributes_follow_protocol() {
        let http = set_cookie("t", false);
        assert_eq!(
            http,
            "multara_web=t; HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000"
        );
        assert!(set_cookie("t", true).ends_with("; Secure"));
        assert!(clear_cookie(false).contains("Max-Age=0"));
    }

    #[test]
    fn expires_after_thirty_days_without_use() {
        let now = Utc::now();
        let days_ago = |days: i64| (now - ChronoDuration::days(days)).to_rfc3339();
        assert!(!expired(&device(&days_ago(60), Some(&days_ago(29))), now));
        assert!(expired(&device(&days_ago(60), Some(&days_ago(31))), now));
        assert!(!expired(&device(&days_ago(1), None), now));
        assert!(expired(&device(&days_ago(31), None), now));
        assert!(expired(&device("garbage", None), now));
    }

    #[test]
    fn lookup_distinguishes_paired_expired_and_unknown() {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        let token = new_token();
        let stale = (Utc::now() - ChronoDuration::days(SESSION_DAYS + 1)).to_rfc3339();
        let device = store::insert_device(
            &db,
            &store::NewDevice {
                name: "phone",
                owner_note: "",
                fingerprint: &fingerprint(&token),
                group_id: store::DEFAULT_GROUP_ID,
                address: "192.168.1.30:5000",
                kind: store::DEVICE_KIND_WEB,
                user_agent: "Safari",
            },
        )
        .unwrap();
        assert_eq!(device.kind, store::DEVICE_KIND_WEB);
        assert_eq!(device.user_agent, "Safari");
        assert!(matches!(
            lookup(&db, Some(&token)).unwrap(),
            Session::Paired(_)
        ));
        assert!(matches!(lookup(&db, Some("other")).unwrap(), Session::None));
        assert!(matches!(lookup(&db, None).unwrap(), Session::None));
        db.execute("UPDATE remote_devices SET last_seen_at=?1", [&stale])
            .unwrap();
        assert!(matches!(
            lookup(&db, Some(&token)).unwrap(),
            Session::Expired(_)
        ));
    }
}

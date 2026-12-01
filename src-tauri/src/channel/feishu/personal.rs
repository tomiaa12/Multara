//! 飞书个人智能体：扫码走开放平台的设备授权，拿回 client_id / client_secret。
//!
//! 协议与飞书 `POST /oauth/v1/app/registration` 一致（archetype=PersonalAgent）。
//! 扫码成功后的连接仍走现有长连接，不另开一条收消息的路。

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};

use super::super::{secret, store, supervisor, Installation};

const FEISHU_ACCOUNTS: &str = "https://accounts.feishu.cn";
const LARK_ACCOUNTS: &str = "https://accounts.larksuite.com";
const REGISTRATION_PATH: &str = "/oauth/v1/app/registration";
const DEFAULT_POLL_SECS: u64 = 5;
const DEFAULT_EXPIRE_SECS: u64 = 600;

struct Session {
    device_code: String,
    domain: String,
    region: String,
    qr_svg: String,
    name: String,
    group_enabled: bool,
    interval: Duration,
    expires_at: Instant,
}

fn sessions() -> &'static Mutex<std::collections::HashMap<String, Session>> {
    static SESSIONS: OnceLock<Mutex<std::collections::HashMap<String, Session>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalView {
    pub session_id: String,
    pub status: String,
    pub qr_svg: String,
    pub poll_interval_seconds: u64,
    pub installation_id: Option<String>,
    pub message: Option<String>,
}

pub fn begin(name: &str, region: &str, group_enabled: bool) -> Result<PersonalView, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr!("请填写名称"));
    }
    let region = if region == "lark" { "lark" } else { "feishu" };
    let domain = if region == "lark" {
        LARK_ACCOUNTS
    } else {
        FEISHU_ACCOUNTS
    };
    let form = form_encode(&[
        ("action", "begin"),
        ("archetype", "PersonalAgent"),
        ("auth_method", "client_secret"),
        ("request_user_info", "open_id"),
    ]);
    let value = post_form(domain, &form)?;
    let started = parse_begin(&value)?;
    let qr_url = decorate_qr(&started.verification_uri, name)?;
    let qr_svg = qr_svg(&qr_url)?;
    let session_id = uuid::Uuid::new_v4().to_string();
    let interval = Duration::from_secs(started.interval_secs);
    let view = PersonalView {
        session_id: session_id.clone(),
        status: "pending".to_string(),
        qr_svg: qr_svg.clone(),
        poll_interval_seconds: interval.as_secs(),
        installation_id: None,
        message: None,
    };
    sessions()
        .lock()
        .map_err(|_| tr!("飞书注册状态不可用"))?
        .insert(
            session_id,
            Session {
                device_code: started.device_code,
                domain: domain.to_string(),
                region: region.to_string(),
                qr_svg,
                name: name.to_string(),
                group_enabled,
                interval,
                expires_at: Instant::now() + Duration::from_secs(started.expires_secs),
            },
        );
    Ok(view)
}

pub fn poll(app: &AppHandle, session_id: &str) -> Result<PersonalView, String> {
    let (device_code, mut domain, mut region, qr_svg, name, group_enabled, mut interval) = {
        let sessions = sessions().lock().map_err(|_| tr!("飞书注册状态不可用"))?;
        let session = sessions
            .get(session_id)
            .ok_or_else(|| tr!("二维码已失效，请重新生成"))?;
        if Instant::now() >= session.expires_at {
            let interval = session.interval;
            let qr_svg = session.qr_svg.clone();
            drop(sessions);
            drop_session(session_id);
            return Ok(done(
                session_id,
                "expired",
                &qr_svg,
                interval,
                None,
                Some(tr!("二维码已过期，请重新生成")),
            ));
        }
        (
            session.device_code.clone(),
            session.domain.clone(),
            session.region.clone(),
            session.qr_svg.clone(),
            session.name.clone(),
            session.group_enabled,
            session.interval,
        )
    };
    let mut outcome = classify_poll(
        &domain,
        &post_form(
            &domain,
            &form_encode(&[("action", "poll"), ("device_code", &device_code)]),
        )?,
    );
    if let PollOutcome::Switch {
        domain: next,
        region: next_region,
    } = &outcome
    {
        domain = (*next).to_string();
        region = (*next_region).to_string();
        outcome = classify_poll(
            &domain,
            &post_form(
                &domain,
                &form_encode(&[("action", "poll"), ("device_code", &device_code)]),
            )?,
        );
    }
    match outcome {
        PollOutcome::Pending { slow_down } => {
            if slow_down {
                interval = (interval + Duration::from_secs(5)).min(Duration::from_secs(60));
            }
            if let Ok(mut sessions) = sessions().lock() {
                if let Some(session) = sessions.get_mut(session_id) {
                    session.domain = domain;
                    session.region = region;
                    session.interval = interval;
                }
            }
            Ok(done(session_id, "pending", &qr_svg, interval, None, None))
        }
        PollOutcome::Switch { .. } => {
            Ok(done(session_id, "pending", &qr_svg, interval, None, None))
        }
        PollOutcome::Denied => {
            drop_session(session_id);
            Ok(done(
                session_id,
                "denied",
                &qr_svg,
                interval,
                None,
                Some(tr!("已取消授权")),
            ))
        }
        PollOutcome::Expired => {
            drop_session(session_id);
            Ok(done(
                session_id,
                "expired",
                &qr_svg,
                interval,
                None,
                Some(tr!("二维码已过期，请重新生成")),
            ))
        }
        PollOutcome::Failed(message) => {
            drop_session(session_id);
            Err(message)
        }
        PollOutcome::Success {
            client_id,
            client_secret,
            open_id,
        } => {
            let installation_id = save_bot(
                app,
                &name,
                &region,
                group_enabled,
                &client_id,
                &client_secret,
                &open_id,
            )?;
            drop_session(session_id);
            supervisor::reload(app);
            Ok(done(
                session_id,
                "confirmed",
                &qr_svg,
                interval,
                Some(installation_id),
                None,
            ))
        }
    }
}

fn done(
    session_id: &str,
    status: &str,
    qr_svg: &str,
    interval: Duration,
    installation_id: Option<String>,
    message: Option<String>,
) -> PersonalView {
    PersonalView {
        session_id: session_id.to_string(),
        status: status.to_string(),
        qr_svg: qr_svg.to_string(),
        poll_interval_seconds: interval.as_secs().max(1),
        installation_id,
        message,
    }
}

fn drop_session(session_id: &str) {
    if let Ok(mut sessions) = sessions().lock() {
        sessions.remove(session_id);
    }
}

fn save_bot(
    app: &AppHandle,
    name: &str,
    region: &str,
    group_enabled: bool,
    client_id: &str,
    client_secret: &str,
    open_id: &str,
) -> Result<String, String> {
    let state = app.state::<crate::database::AppState>();
    let db = state.lock_db()?;
    let existing: Option<String> = db
        .query_row(
            "SELECT id FROM channel_installations
             WHERE channel_type IN ('feishu', 'lark')
               AND json_extract(config_json, '$.appId')=?1",
            [client_id],
            |row| row.get(0),
        )
        .ok();
    let id = existing.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let previous = store::get_installation(&db, &id)?;
    let mut config = previous
        .as_ref()
        .map(|item| item.config.clone())
        .unwrap_or_default();
    config.app_id = client_id.to_string();
    config.region = region.to_string();
    config.group_enabled = if previous.is_some() {
        config.group_enabled
    } else {
        group_enabled
    };
    config.credential_rev = config.credential_rev.saturating_add(1);
    if config.pairing_code.is_empty() {
        config.pairing_code = super::super::commands::generate_pairing_code();
    }
    if previous.is_none() {
        config.pairing_required = true;
    }
    let installation = Installation {
        id: id.clone(),
        channel_type: region.to_string(),
        name: name.to_string(),
        target_type: previous
            .as_ref()
            .map(|item| item.target_type.clone())
            .unwrap_or_else(|| "agent".to_string()),
        target_id: previous
            .as_ref()
            .map(|item| item.target_id.clone())
            .unwrap_or_default(),
        project_id: previous.as_ref().and_then(|item| item.project_id.clone()),
        config,
        enabled: previous.as_ref().map(|item| item.enabled).unwrap_or(true),
        status: "disconnected".to_string(),
        last_error: None,
    };
    drop(db);
    secret::store(app, &id, client_secret)?;
    let db = state.lock_db()?;
    store::save_installation(&db, &installation)?;
    if !open_id.is_empty() {
        store::add_allowed_user(&db, &id, open_id, None, "owner")?;
    }
    Ok(id)
}

fn post_form(domain: &str, form: &str) -> Result<Value, String> {
    let url = format!("{}{}", domain.trim_end_matches('/'), REGISTRATION_PATH);
    let response = crate::http_client::request(
        "POST",
        &url,
        &[(
            "Content-Type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        )],
        Some(form),
        30,
    )?;
    if response.body.trim().is_empty() {
        return Err(tr!("飞书没有返回注册结果"));
    }
    serde_json::from_str(&response.body).map_err(|_| tr!("飞书注册返回无法解析"))
}

struct BeginParsed {
    device_code: String,
    verification_uri: String,
    interval_secs: u64,
    expires_secs: u64,
}

fn parse_begin(value: &Value) -> Result<BeginParsed, String> {
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        if !error.is_empty() {
            return Err(protocol_error(
                error,
                value
                    .get("error_description")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ));
        }
    }
    let device_code = value
        .get("device_code")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let verification_uri = value
        .get("verification_uri_complete")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if device_code.is_empty() || verification_uri.is_empty() {
        return Err(tr!("飞书没有返回二维码"));
    }
    let interval_secs = value
        .get("interval")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_POLL_SECS);
    let expires_secs = value
        .get("expires_in")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
        .or_else(|| {
            value
                .get("expire_in")
                .and_then(Value::as_u64)
                .filter(|value| *value > 0)
        })
        .unwrap_or(DEFAULT_EXPIRE_SECS);
    Ok(BeginParsed {
        device_code,
        verification_uri,
        interval_secs,
        expires_secs,
    })
}

enum PollOutcome {
    Pending {
        slow_down: bool,
    },
    Switch {
        domain: &'static str,
        region: &'static str,
    },
    Success {
        client_id: String,
        client_secret: String,
        open_id: String,
    },
    Denied,
    Expired,
    Failed(String),
}

fn classify_poll(domain: &str, value: &Value) -> PollOutcome {
    if let Some(brand) = value
        .pointer("/user_info/tenant_brand")
        .and_then(Value::as_str)
    {
        if let Some(switched) = switched_domain(domain, brand) {
            return PollOutcome::Switch {
                domain: switched.0,
                region: switched.1,
            };
        }
    }
    let client_id = value.get("client_id").and_then(Value::as_str).unwrap_or("");
    let client_secret = value
        .get("client_secret")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !client_id.is_empty() && !client_secret.is_empty() {
        let open_id = value
            .pointer("/user_info/open_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        if open_id.is_empty() {
            return PollOutcome::Failed(tr!("飞书没有返回授权账号"));
        }
        return PollOutcome::Success {
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
            open_id: open_id.to_string(),
        };
    }
    match value.get("error").and_then(Value::as_str).unwrap_or("") {
        "" | "authorization_pending" => PollOutcome::Pending { slow_down: false },
        "slow_down" => PollOutcome::Pending { slow_down: true },
        "access_denied" => PollOutcome::Denied,
        "expired_token" => PollOutcome::Expired,
        other => PollOutcome::Failed(protocol_error(
            other,
            value
                .get("error_description")
                .and_then(Value::as_str)
                .unwrap_or(""),
        )),
    }
}

fn switched_domain(domain: &str, brand: &str) -> Option<(&'static str, &'static str)> {
    match brand {
        "lark" if !domain.starts_with(LARK_ACCOUNTS) => Some((LARK_ACCOUNTS, "lark")),
        "feishu" if !domain.starts_with(FEISHU_ACCOUNTS) => Some((FEISHU_ACCOUNTS, "feishu")),
        _ => None,
    }
}

fn decorate_qr(raw: &str, name: &str) -> Result<String, String> {
    let mut parsed = url::Url::parse(raw).map_err(|_| tr!("飞书没有返回二维码"))?;
    {
        let mut query = parsed.query_pairs_mut();
        query.append_pair("from", "sdk");
        query.append_pair("tp", "sdk");
        query.append_pair("source", "multara");
        if !name.is_empty() {
            query.append_pair("name", name);
        }
    }
    Ok(parsed.to_string())
}

fn protocol_error(error: &str, description: &str) -> String {
    let detail = if description.is_empty() {
        error
    } else {
        description
    };
    tr!("飞书注册失败：{detail}", detail = detail)
}

fn qr_svg(text: &str) -> Result<String, String> {
    qrcode::QrCode::new(text.as_bytes())
        .map(|qr| {
            qr.render::<qrcode::render::svg::Color>()
                .min_dimensions(180, 180)
                .build()
        })
        .map_err(|error| error.to_string())
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in pairs {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn begin_response_keeps_the_real_window() {
        let parsed = parse_begin(&json!({
            "device_code": "dev",
            "verification_uri_complete": "https://accounts.feishu.cn/oauth/v1/qrcode?code=abc",
            "interval": 5,
            "expires_in": 3600
        }))
        .unwrap();
        assert_eq!(parsed.device_code, "dev");
        assert_eq!(parsed.interval_secs, 5);
        assert_eq!(parsed.expires_secs, 3600);
    }

    #[test]
    fn begin_accepts_the_sdk_expiry_spelling() {
        let parsed = parse_begin(&json!({
            "device_code": "dev",
            "verification_uri_complete": "https://accounts.feishu.cn/oauth/v1/qrcode",
            "expire_in": 120
        }))
        .unwrap();
        assert_eq!(parsed.expires_secs, 120);
    }

    #[test]
    fn qr_url_carries_the_name_preset() {
        let url = decorate_qr(
            "https://accounts.feishu.cn/oauth/v1/qrcode?code=abc",
            "前端助手",
        )
        .unwrap();
        assert!(url.contains("source=multara"));
        assert!(url.contains("from=sdk"));
        assert!(url.contains("name=%E5%89%8D%E7%AB%AF%E5%8A%A9%E6%89%8B") || url.contains("name="));
    }

    #[test]
    fn poll_waits_until_credentials_arrive() {
        assert!(matches!(
            classify_poll(FEISHU_ACCOUNTS, &json!({"error": "authorization_pending"})),
            PollOutcome::Pending { slow_down: false }
        ));
        assert!(matches!(
            classify_poll(FEISHU_ACCOUNTS, &json!({"error": "slow_down"})),
            PollOutcome::Pending { slow_down: true }
        ));
        assert!(matches!(
            classify_poll(FEISHU_ACCOUNTS, &json!({})),
            PollOutcome::Pending { slow_down: false }
        ));
    }

    #[test]
    fn poll_switches_cloud_when_the_account_does_not_match() {
        match classify_poll(
            FEISHU_ACCOUNTS,
            &json!({"user_info": {"tenant_brand": "lark"}}),
        ) {
            PollOutcome::Switch { domain, region } => {
                assert_eq!(domain, LARK_ACCOUNTS);
                assert_eq!(region, "lark");
            }
            _ => panic!("expected a domain switch"),
        }
        assert!(matches!(
            classify_poll(
                LARK_ACCOUNTS,
                &json!({"user_info": {"tenant_brand": "lark"}})
            ),
            PollOutcome::Pending { .. }
        ));
    }

    #[test]
    fn poll_success_requires_the_installer() {
        match classify_poll(
            FEISHU_ACCOUNTS,
            &json!({
                "client_id": "cli_x",
                "client_secret": "secret",
                "user_info": {"open_id": "ou_me"}
            }),
        ) {
            PollOutcome::Success {
                client_id, open_id, ..
            } => {
                assert_eq!(client_id, "cli_x");
                assert_eq!(open_id, "ou_me");
            }
            _ => panic!("expected success"),
        }
        assert!(matches!(
            classify_poll(
                FEISHU_ACCOUNTS,
                &json!({"client_id": "cli_x", "client_secret": "secret"}),
            ),
            PollOutcome::Failed(_)
        ));
    }

    #[test]
    fn poll_maps_terminal_errors() {
        assert!(matches!(
            classify_poll(FEISHU_ACCOUNTS, &json!({"error": "access_denied"})),
            PollOutcome::Denied
        ));
        assert!(matches!(
            classify_poll(FEISHU_ACCOUNTS, &json!({"error": "expired_token"})),
            PollOutcome::Expired
        ));
    }
}

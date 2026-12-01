use std::{
    collections::HashMap,
    sync::{mpsc, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use sha2::Sha256;
use tauri::{AppHandle, Emitter, Manager};

use super::{identity, store};
use crate::database::AppState;

const CODE_TTL: Duration = Duration::from_secs(10 * 60);
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(2 * 60);
const CODE_LENGTH: usize = 8;
/// 去掉了易混淆的 0/O、1/I/L。
const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
const LOCK_SCOPE: &str = "remote-pairing";
pub const PAIRING_REQUEST_EVENT: &str = "remote-pairing-request";
pub const PAIRING_CHANGED_EVENT: &str = "remote-pairing-changed";

struct ActiveCode {
    code: String,
    expires_at: Instant,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub code: String,
    pub expires_in_secs: u64,
    pub link: String,
    pub qr_svg: String,
    pub fingerprint: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPairing {
    pub id: String,
    pub device_name: String,
    pub fingerprint: String,
    pub fingerprint_short: String,
    pub address: String,
    /// `store::DEVICE_KIND_APP` / `store::DEVICE_KIND_WEB`
    pub kind: String,
    pub user_agent: String,
    /// `server::TRANSPORT_*`，确认框据此标出明文 HTTP
    pub transport: String,
    /// 来源地址命中的已知网段
    pub network: Option<String>,
}

/// 等待主机确认的一次配对。
pub struct PairingRequest<'a> {
    pub device_name: &'a str,
    pub fingerprint: &'a str,
    pub address: &'a str,
    pub kind: &'a str,
    pub user_agent: &'a str,
    pub transport: &'a str,
}

/// 配对没有被放行的原因。
#[derive(Debug)]
pub enum Denied {
    Rejected,
    Timeout,
    Failed(String),
}

impl Denied {
    pub fn message(&self) -> String {
        match self {
            Denied::Rejected => tr!("主机端拒绝了配对"),
            Denied::Timeout => tr!("主机端没有确认，配对已取消"),
            Denied::Failed(message) => message.clone(),
        }
    }
}

/// 配对码校验失败的原因。
#[derive(Debug, PartialEq, Eq)]
pub enum CodeError {
    Locked,
    Invalid,
}

impl CodeError {
    pub fn message(&self) -> String {
        match self {
            CodeError::Locked => tr!("配对失败次数过多，请 10 分钟后再试"),
            CodeError::Invalid => tr!("配对码错误或已过期"),
        }
    }
}

struct Pending {
    info: PendingPairing,
    reply: mpsc::Sender<Result<store::Device, Denied>>,
}

static CODE: OnceLock<Mutex<Option<ActiveCode>>> = OnceLock::new();
static PENDING: OnceLock<Mutex<HashMap<String, Pending>>> = OnceLock::new();

fn code_slot() -> std::sync::MutexGuard<'static, Option<ActiveCode>> {
    CODE.get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn pending() -> std::sync::MutexGuard<'static, HashMap<String, Pending>> {
    PENDING
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn random_code() -> String {
    // UUID v4 的第 6、8 字节含固定的版本位，跳过。
    uuid::Uuid::new_v4()
        .as_bytes()
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 6 && *index != 8)
        .take(CODE_LENGTH)
        .map(|(_, byte)| CODE_ALPHABET[*byte as usize % CODE_ALPHABET.len()] as char)
        .collect()
}

pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase())
        .collect()
}

pub fn create_code(
    host_fingerprint: &str,
    addresses: &[String],
    port: u16,
) -> Result<PairingCode, String> {
    let code = random_code();
    *code_slot() = Some(ActiveCode {
        code: code.clone(),
        expires_at: Instant::now() + CODE_TTL,
    });
    let address = addresses.first().cloned().unwrap_or_default();
    let link =
        format!("multara://pair?addr={address}&port={port}&fp={host_fingerprint}&code={code}");
    let qr_svg = qr_svg(&link)?;
    Ok(PairingCode {
        code,
        expires_in_secs: CODE_TTL.as_secs(),
        link,
        qr_svg,
        fingerprint: host_fingerprint.to_string(),
    })
}

pub fn qr_svg(text: &str) -> Result<String, String> {
    qrcode::QrCode::new(text.as_bytes())
        .map(|qr| {
            qr.render::<qrcode::render::svg::Color>()
                .min_dimensions(180, 180)
                .build()
        })
        .map_err(|error| error.to_string())
}

pub fn cancel_code() {
    *code_slot() = None;
}

/// 当前未过期的配对码，网页访问的二维码带上它。
pub fn active_code() -> Option<String> {
    code_slot()
        .as_ref()
        .filter(|active| active.expires_at > Instant::now())
        .map(|active| active.code.clone())
}

/// 配对码槽位与失败锁定的唯一入口：`check` 返回 Some 即视为通过并消耗配对码。
fn consume_code<T>(ip: &str, check: impl FnOnce(&ActiveCode) -> Option<T>) -> Result<T, CodeError> {
    if crate::channel::pairing::is_locked(LOCK_SCOPE, ip) {
        return Err(CodeError::Locked);
    }
    let mut slot = code_slot();
    let matched = slot
        .as_ref()
        .filter(|active| active.expires_at > Instant::now())
        .and_then(check);
    let Some(value) = matched else {
        drop(slot);
        crate::channel::pairing::record_failure(LOCK_SCOPE, ip);
        return Err(CodeError::Invalid);
    };
    *slot = None;
    crate::channel::pairing::clear(LOCK_SCOPE, ip);
    Ok(value)
}

/// 网页设备：没有证书指纹可绑定，只比对配对码；与 `verify` 共用槽位与锁定。
pub fn verify_code(ip: &str, code: &str) -> Result<(), CodeError> {
    let code = normalize_code(code);
    consume_code(ip, |active| {
        (!code.is_empty() && active.code == code).then_some(())
    })
}

/// 证明双方看到的是同一对证书：中间人转发时两端看到的指纹不同，HMAC 一定对不上。
pub fn proof(code: &str, host_fingerprint: &str, client_fingerprint: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(normalize_code(code).as_bytes())
        .expect("hmac accepts any key length");
    mac.update(host_fingerprint.to_ascii_lowercase().as_bytes());
    mac.update(b":");
    mac.update(client_fingerprint.to_ascii_lowercase().as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 主机反向证明自己也知道配对码，防止手输配对码（没有二维码指纹）时被假主机冒充。
pub fn host_proof(code: &str, host_fingerprint: &str, client_fingerprint: &str) -> String {
    proof(
        code,
        &format!("host-{host_fingerprint}"),
        client_fingerprint,
    )
}

/// 校验配对证明并消耗配对码（一次性），返回主机的反向证明。
pub fn verify(
    address: &str,
    host_fingerprint: &str,
    client_fingerprint: &str,
    client_proof: &str,
) -> Result<String, String> {
    let ip = address.split(':').next().unwrap_or(address);
    consume_code(ip, |active| {
        proof(&active.code, host_fingerprint, client_fingerprint)
            .eq_ignore_ascii_case(client_proof.trim())
            .then(|| host_proof(&active.code, host_fingerprint, client_fingerprint))
    })
    .map_err(|error| error.message())
}

fn request_network(app: &AppHandle, address: &str) -> Option<String> {
    let ip = address.parse::<std::net::SocketAddr>().ok()?.ip();
    let state = app.state::<crate::database::AppState>();
    let db = state.lock_db().ok()?;
    super::network::check(&db, ip).1
}

/// 配对码校验通过后：在主机界面弹出确认（在线的远程管理设备经事件转发也会收到），
/// 阻塞等待决定或超时。
pub fn await_confirmation(
    app: &AppHandle,
    request: &PairingRequest<'_>,
) -> Result<store::Device, Denied> {
    let id = uuid::Uuid::new_v4().to_string();
    let (reply, receive) = mpsc::channel();
    let info = PendingPairing {
        id: id.clone(),
        device_name: request.device_name.to_string(),
        fingerprint: request.fingerprint.to_string(),
        fingerprint_short: identity::short_fingerprint(request.fingerprint),
        address: request.address.to_string(),
        kind: request.kind.to_string(),
        user_agent: request.user_agent.to_string(),
        transport: request.transport.to_string(),
        network: request_network(app, request.address),
    };
    pending().insert(
        id.clone(),
        Pending {
            info: info.clone(),
            reply,
        },
    );
    let _ = app.emit(PAIRING_REQUEST_EVENT, &info);
    let outcome = receive
        .recv_timeout(CONFIRM_TIMEOUT)
        .unwrap_or(Err(Denied::Timeout));
    pending().remove(&id);
    let _ = app.emit(PAIRING_CHANGED_EVENT, ());
    outcome
}

pub fn list_pending() -> Vec<PendingPairing> {
    pending().values().map(|item| item.info.clone()).collect()
}

pub fn pending_info(id: &str) -> Option<PendingPairing> {
    pending().get(id).map(|item| item.info.clone())
}

/// 同一 IP 上还在等主机确认的配对数，用来限制未配对请求。
pub fn pending_count_from(ip: &str) -> usize {
    pending()
        .values()
        .filter(|item| {
            item.info
                .address
                .rsplit_once(':')
                .map_or(item.info.address.as_str(), |(host, _)| host)
                == ip
        })
        .count()
}

pub fn confirm(
    app: &AppHandle,
    id: &str,
    accept: bool,
    name: &str,
    owner_note: &str,
    group_id: &str,
) -> Result<Option<store::Device>, String> {
    let Some(item) = pending().remove(id) else {
        return Err(tr!("配对请求已过期"));
    };
    if !accept {
        let _ = item.reply.send(Err(Denied::Rejected));
        return Ok(None);
    }
    let state = app.state::<AppState>();
    let db = state.lock_db()?;
    let group_id = resolve_group_id(&db, group_id)?;
    if store::get_group(&db, &group_id)?.is_none() {
        let _ = item.reply.send(Err(Denied::Failed(tr!("角色不存在"))));
        return Err(tr!("角色不存在"));
    }
    let name = if name.trim().is_empty() {
        item.info.device_name.as_str()
    } else {
        name.trim()
    };
    let device = store::insert_device(
        &db,
        &store::NewDevice {
            name,
            owner_note: owner_note.trim(),
            fingerprint: &item.info.fingerprint,
            group_id: &group_id,
            address: &item.info.address,
            kind: &item.info.kind,
            user_agent: &item.info.user_agent,
        },
    )?;
    let _ = item.reply.send(Ok(device.clone()));
    Ok(Some(device))
}

/// 确认框不选分组时进默认分组。
pub fn resolve_group_id(db: &rusqlite::Connection, group_id: &str) -> Result<String, String> {
    if group_id.trim().is_empty() {
        store::default_group_id(db)
    } else {
        Ok(group_id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proof_binds_both_fingerprints() {
        let good = proof("ab-cd 1234", "HOST", "client");
        assert_eq!(good, proof("ABCD1234", "host", "CLIENT"));
        assert_ne!(good, proof("ABCD1234", "mitm", "client"));
        assert_ne!(good, proof("ABCD1234", "host", "mitm"));
        assert_ne!(good, proof("ABCD1235", "host", "client"));
    }

    fn set_code(code: &str) {
        *code_slot() = Some(ActiveCode {
            code: code.to_string(),
            expires_at: Instant::now() + CODE_TTL,
        });
    }

    /// 配对码槽位是全局的，所有涉及它的断言放在同一个测试里，避免并行测试互相消耗。
    #[test]
    fn verify_code_is_one_time_shared_with_verify_and_counts_toward_lockout() {
        let ip = "198.51.100.7";
        set_code("ABCD2345");
        assert_eq!(verify_code(ip, "WRONG000"), Err(CodeError::Invalid));
        assert_eq!(verify_code(ip, "abcd-2345"), Ok(()));
        assert_eq!(
            verify_code(ip, "ABCD2345"),
            Err(CodeError::Invalid),
            "配对码只能用一次"
        );

        set_code("ABCD2345");
        assert_eq!(verify_code(ip, "ABCD2345"), Ok(()));
        let app_proof = proof("ABCD2345", "host", "client");
        assert!(
            verify(ip, "host", "client", &app_proof).is_err(),
            "网页用掉后控制端不能再用"
        );

        set_code("ABCD2345");
        assert!(verify(ip, "host", "client", &app_proof).is_ok());
        assert_eq!(
            verify_code(ip, "ABCD2345"),
            Err(CodeError::Invalid),
            "控制端用掉后网页不能再用"
        );

        let locked_ip = "198.51.100.8";
        set_code("ABCD2345");
        for _ in 0..5 {
            assert_eq!(verify_code(locked_ip, "WRONG000"), Err(CodeError::Invalid));
        }
        assert_eq!(verify_code(locked_ip, "ABCD2345"), Err(CodeError::Locked));
        assert!(
            verify(locked_ip, "host", "client", &app_proof).is_err(),
            "两条路径共用一把锁"
        );
        assert_eq!(
            active_code().as_deref(),
            Some("ABCD2345"),
            "锁定时不消耗配对码"
        );
        cancel_code();
        assert!(active_code().is_none());
    }

    #[test]
    fn codes_use_unambiguous_alphabet() {
        let code = random_code();
        assert_eq!(code.len(), CODE_LENGTH);
        assert!(code.bytes().all(|byte| CODE_ALPHABET.contains(&byte)));
    }
}

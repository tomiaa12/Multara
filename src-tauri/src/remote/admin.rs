//! 配对确认、单次审批、权限申请：主机本机界面与远程管理设备（`remoteAdmin`）共用同一套处理。
//!
//! 远程处理的边界（docs/响应式布局.md 2.6）：不能把设备放进含 `remoteAdmin` 的分组，
//! 不能批准权限申请（批准会改分组权限，只能本机做），不能审批自己发起的操作。

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use super::{
    frame::RemoteError,
    gateway, pairing,
    permission::{DeviceCtx, Perm},
    server, store,
};
use crate::database::AppState;

/// 远程管理设备处理后通知主机本机界面（toast）。
pub const ADMIN_ACTION_EVENT: &str = "remote-admin-action";
pub const REQUEST_REJECT: &str = "reject";
pub const REQUEST_DEFER: &str = "defer";
pub const REQUEST_APPROVE: &str = "approve";
const REQUEST_REJECTED_STATUS: &str = "rejected";

#[derive(Clone, Copy)]
pub enum Actor<'a> {
    Local,
    Device(&'a DeviceCtx),
}

fn internal(error: impl ToString) -> RemoteError {
    RemoteError::new("internal", error.to_string())
}

fn failed(error: String) -> RemoteError {
    RemoteError::new("failed", error)
}

fn audit_admin(app: &AppHandle, ctx: &DeviceCtx, action: &str, target: (&str, &str), detail: Value) {
    if let Ok(db) = app.state::<AppState>().lock_db() {
        store::audit_device(&db, &ctx.device.id, action, None, Some(target), "ok", detail);
    }
}

fn notify_host(app: &AppHandle, ctx: &DeviceCtx, action: &str, target: Value) {
    let _ = app.emit(
        ADMIN_ACTION_EVENT,
        json!({
            "device": { "id": ctx.device.id, "name": ctx.device.name },
            "action": action,
            "target": target,
        }),
    );
}

/// 远程管理命令的统一门槛。
pub fn require_admin(ctx: &DeviceCtx) -> Result<(), RemoteError> {
    if ctx.can(Perm::RemoteAdmin) {
        Ok(())
    } else {
        Err(super::rules::forbidden(ctx, Perm::RemoteAdmin))
    }
}

/// 远程能做的权限申请处理：批准只能本机。
pub fn check_request_action(action: &str) -> Result<(), RemoteError> {
    match action {
        REQUEST_REJECT | REQUEST_DEFER => Ok(()),
        REQUEST_APPROVE => Err(RemoteError::new("local_only", tr!("批准权限申请只能在主机本机处理"))),
        _ => Err(RemoteError::new("bad_args", tr!("缺少参数：{key}", key = "action"))),
    }
}

/// 远程确认前的分组校验；本机不受限。
fn check_remote_group(db: &rusqlite::Connection, group_id: &str) -> Result<store::Group, RemoteError> {
    let resolved = pairing::resolve_group_id(db, group_id).map_err(internal)?;
    let group = store::get_group(db, &resolved)
        .map_err(internal)?
        .ok_or_else(|| RemoteError::new("bad_args", tr!("角色不存在")))?;
    if group.perms.contains(&Perm::RemoteAdmin) {
        return Err(RemoteError::new(
            "forbidden",
            tr!("不能远程把设备加入带「远程管理」权限的角色，请在主机本机操作"),
        ));
    }
    Ok(group)
}

pub fn pairing_confirm(
    app: &AppHandle,
    actor: Actor<'_>,
    id: &str,
    accept: bool,
    name: &str,
    owner_note: &str,
    group_id: &str,
) -> Result<Option<store::Device>, RemoteError> {
    let remote = match actor {
        Actor::Local => None,
        Actor::Device(ctx) => {
            let info = pairing::pending_info(id).ok_or_else(|| RemoteError::new("not_found", tr!("配对请求已过期")))?;
            let group = if accept {
                let state = app.state::<AppState>();
                let db = state.lock_db().map_err(internal)?;
                Some(check_remote_group(&db, group_id)?)
            } else {
                None
            };
            Some((ctx, info, group))
        }
    };
    let group_id = remote
        .as_ref()
        .and_then(|(_, _, group)| group.as_ref())
        .map_or(group_id, |group| group.id.as_str());
    let device = pairing::confirm(app, id, accept, name, owner_note, group_id).map_err(failed)?;
    let _ = app.emit(server::DEVICES_CHANGED_EVENT, ());
    if let Some((ctx, info, group)) = remote {
        let target = json!({
            "accept": accept,
            "deviceName": device.as_ref().map_or(info.device_name.as_str(), |device| device.name.as_str()),
            "deviceId": device.as_ref().map(|device| device.id.as_str()),
            "kind": info.kind,
            "groupId": group.as_ref().map(|group| group.id.as_str()),
            "groupName": group.as_ref().map(|group| group.name.as_str()),
        });
        audit_admin(app, ctx, "admin.pair_confirm", ("pairing", id), target.clone());
        notify_host(app, ctx, "pair_confirm", target);
    }
    Ok(device)
}

pub fn approval_decide(app: &AppHandle, actor: Actor<'_>, id: &str, approve: bool) -> Result<(), RemoteError> {
    let approval = {
        let state = app.state::<AppState>();
        let db = state.lock_db().map_err(internal)?;
        if let Actor::Device(ctx) = actor {
            let existing = store::get_approval(&db, id)
                .map_err(internal)?
                .ok_or_else(|| RemoteError::new("not_found", tr!("审批不存在")))?;
            if existing.device_id == ctx.device.id {
                return Err(RemoteError::new("forbidden", tr!("不能审批自己发起的操作")));
            }
        }
        let approval = store::decide_approval(&db, id, approve).map_err(failed)?;
        store::audit_device(
            &db,
            &approval.device_id,
            "approval_decided",
            Some(&approval.cmd),
            None,
            "ok",
            json!({ "approved": approve }),
        );
        approval
    };
    gateway::notify_approval(&approval.device_id, &approval);
    let _ = app.emit(gateway::APPROVALS_CHANGED_EVENT, ());
    if let Actor::Device(ctx) = actor {
        let target = json!({
            "approve": approve,
            "cmd": approval.cmd,
            "summary": approval.summary,
            "deviceName": approval.device_name,
        });
        audit_admin(app, ctx, "admin.approval_decide", ("approval", id), target.clone());
        notify_host(app, ctx, "approval_decide", target);
    }
    Ok(())
}

pub fn requests_list(app: &AppHandle) -> Result<Vec<store::PermissionRequest>, RemoteError> {
    let state = app.state::<AppState>();
    let db = state.lock_db().map_err(internal)?;
    store::list_requests(&db, None).map_err(internal)
}

/// 远程只能拒绝或留给本机处理（不改状态，只记审计并通知主机）。
pub fn request_decide(app: &AppHandle, ctx: &DeviceCtx, id: &str, action: &str) -> Result<(), RemoteError> {
    check_request_action(action)?;
    let request = {
        let state = app.state::<AppState>();
        let db = state.lock_db().map_err(internal)?;
        let request = store::get_request(&db, id)
            .map_err(internal)?
            .ok_or_else(|| RemoteError::new("not_found", tr!("申请不存在")))?;
        if action == REQUEST_REJECT {
            store::set_request_status(&db, id, REQUEST_REJECTED_STATUS).map_err(failed)?;
        }
        request
    };
    let target = json!({
        "action": action,
        "permission": request.permission,
        "projectId": request.project_id,
        "deviceName": request.device_name,
    });
    audit_admin(app, ctx, "admin.request_decide", ("permission_request", id), target.clone());
    notify_host(app, ctx, "request_decide", target);
    let _ = app.emit(gateway::APPROVALS_CHANGED_EVENT, ());
    if action == REQUEST_REJECT {
        gateway::notify_permissions_changed(&[request.device_id]);
    }
    Ok(())
}

/// 供远程确认配对时选分组：只给名称与是否含远程管理，不暴露权限细节。
pub fn groups_brief(app: &AppHandle) -> Result<Value, RemoteError> {
    let state = app.state::<AppState>();
    let db = state.lock_db().map_err(internal)?;
    let groups = store::list_groups(&db).map_err(internal)?;
    Ok(Value::Array(
        groups
            .into_iter()
            .map(|group| {
                json!({
                    "id": group.id,
                    "name": group.name,
                    "isDefault": group.is_default,
                    "remoteAdmin": group.perms.contains(&Perm::RemoteAdmin),
                })
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::permission::{Role, ALL_PERMS};
    use rusqlite::Connection;

    fn ctx(perms: Vec<Perm>) -> DeviceCtx {
        DeviceCtx {
            device: store::Device {
                id: "d1".into(),
                name: "phone".into(),
                owner_note: String::new(),
                fingerprint: "web:abc".into(),
                group_id: "g".into(),
                paired_at: String::new(),
                last_seen_at: None,
                last_address: None,
                kind: store::DEVICE_KIND_WEB.into(),
                user_agent: String::new(),
            },
            group: store::Group {
                id: "g".into(),
                name: "g".into(),
                perms,
                builtin: false,
                all_projects: true,
                all_agents: true,
                share_in_group: false,
                require_approval: false,
                max_running: 2,
                is_default: false,
                project_ids: Vec::new(),
                agent_ids: Vec::new(),
                device_count: 1,
                pages: Vec::new(),
            },
        }
    }

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db
    }

    #[test]
    fn admin_commands_need_remote_admin() {
        let developer: Vec<Perm> = ALL_PERMS.iter().copied().filter(|perm| Role::Developer.allows(*perm)).collect();
        assert_eq!(require_admin(&ctx(developer)).unwrap_err().code, "forbidden");
        let mut owner_without_admin: Vec<Perm> = ALL_PERMS.iter().copied().filter(|perm| Role::Owner.allows(*perm)).collect();
        owner_without_admin.retain(|perm| *perm != Perm::RemoteAdmin);
        assert_eq!(require_admin(&ctx(owner_without_admin)).unwrap_err().perm.as_deref(), Some("remoteAdmin"));
        assert!(require_admin(&ctx(vec![Perm::RemoteAdmin])).is_ok());
        assert!(!Perm::RemoteAdmin.high_risk());
        assert!(!Role::Developer.allows(Perm::RemoteAdmin));
    }

    #[test]
    fn remote_pairing_cannot_target_groups_with_remote_admin() {
        let db = database();
        let owner = store::get_group(&db, OWNER_GROUP).unwrap().unwrap();
        assert!(owner.perms.contains(&Perm::RemoteAdmin), "内置管理员默认带远程管理");
        assert_eq!(check_remote_group(&db, OWNER_GROUP).unwrap_err().code, "forbidden");
        assert_eq!(check_remote_group(&db, "").unwrap().id, store::DEFAULT_GROUP_ID);
        assert_eq!(check_remote_group(&db, "missing").unwrap_err().code, "bad_args");
        let mut custom = owner.clone();
        custom.id = String::new();
        custom.name = "custom".into();
        let custom = store::save_group(&db, &custom).unwrap();
        assert_eq!(check_remote_group(&db, &custom.id).unwrap_err().code, "forbidden");
        let mut stripped = custom.clone();
        stripped.perms.retain(|perm| *perm != Perm::RemoteAdmin);
        store::save_group(&db, &stripped).unwrap();
        assert!(check_remote_group(&db, &custom.id).is_ok());
    }

    #[test]
    fn remote_cannot_approve_permission_requests() {
        assert_eq!(check_request_action(REQUEST_APPROVE).unwrap_err().code, "local_only");
        assert!(check_request_action(REQUEST_REJECT).is_ok());
        assert!(check_request_action(REQUEST_DEFER).is_ok());
        assert_eq!(check_request_action("grant").unwrap_err().code, "bad_args");
    }

    const OWNER_GROUP: &str = "remote-preset-owner";
}

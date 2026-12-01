use std::{
    collections::HashMap,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use tauri::{AppHandle, Listener, Manager};

use super::{
    frame::Frame,
    gateway, pairing,
    permission::{DeviceCtx, Perm},
    rules::arg,
    scope::{self, Access},
    server, store, terminals,
};
use crate::database::AppState;

/// 转发给远程设备的主机事件。其余事件（菜单、LSP、Canvas、工作流）只对本机界面有意义。
const FORWARDED: &[&str] = &[
    "run-event",
    "session-messages-changed",
    "inbox-changed",
    "terminal-data",
    "terminal-exit",
    "explorer-fs-changed",
    "workflow-run-changed",
    "workflow-node-changed",
    "workflow-node-log",
    pairing::PAIRING_REQUEST_EVENT,
    pairing::PAIRING_CHANGED_EVENT,
    gateway::APPROVALS_CHANGED_EVENT,
];
/// 只推给带 remoteAdmin 的设备：配对确认与单次审批的待办变化。
const ADMIN_EVENTS: &[&str] = &[
    pairing::PAIRING_REQUEST_EVENT,
    pairing::PAIRING_CHANGED_EVENT,
    gateway::APPROVALS_CHANGED_EVENT,
];
/// 可见性判定的缓存时长：流式输出时 run-event 很密，不能每条都查库；权限变更最多延迟这么久生效。
const ACCESS_TTL: Duration = Duration::from_secs(5);
/// 这些表变化时通知远程界面重新拉取列表。消息和运行过程不在内：它们有 run-event / session-messages-changed，
/// 放进来会在 Agent 输出时反复整页刷新。
const WATCHED_TABLES: &[&str] = &[
    "projects",
    "workspaces",
    "agents",
    "squads",
    "squad_members",
    "chat_sessions",
    "session_projects",
    "session_workspaces",
    "tasks",
    "inbox_items",
    "merge_sessions",
    "automations",
    "automation_triggers",
];
const DATA_DEBOUNCE: Duration = Duration::from_millis(300);
const DATA_CHANGED_EVENT: &str = "remote-data-changed";

#[derive(Hash, PartialEq, Eq)]
enum Key {
    Session(String, String),
    Workspace(String, String),
}

#[derive(Default)]
struct Cache {
    access: HashMap<Key, (bool, Instant)>,
    devices: HashMap<String, (Option<DeviceCtx>, Instant)>,
}

impl Cache {
    fn device(&mut self, app: &AppHandle, device_id: &str) -> Option<DeviceCtx> {
        if let Some((ctx, at)) = self.devices.get(device_id) {
            if at.elapsed() < ACCESS_TTL {
                return ctx.clone();
            }
        }
        let ctx = app
            .state::<AppState>()
            .lock_db()
            .ok()
            .and_then(|db| DeviceCtx::load(&db, device_id).ok().flatten());
        self.devices
            .insert(device_id.to_string(), (ctx.clone(), Instant::now()));
        ctx
    }

    fn visible(&mut self, app: &AppHandle, ctx: &DeviceCtx, key: Key) -> bool {
        if let Some((visible, at)) = self.access.get(&key) {
            if at.elapsed() < ACCESS_TTL {
                return *visible;
            }
        }
        let visible = app
            .state::<AppState>()
            .lock_db()
            .ok()
            .and_then(|db| match &key {
                Key::Session(_, id) => scope::session_access(&db, ctx, id).ok(),
                Key::Workspace(_, id) => scope::workspace_access(&db, ctx, id).ok(),
            })
            .is_some_and(|access| access != Access::Hidden);
        self.access.insert(key, (visible, Instant::now()));
        visible
    }
}

pub fn install(app: &AppHandle) {
    let (sender, receiver) = mpsc::channel::<(&'static str, String)>();
    for name in FORWARDED.iter().copied() {
        let sender = sender.clone();
        app.listen_any(name, move |event| {
            if !server::paired_connections().is_empty() {
                let _ = sender.send((name, event.payload().to_string()));
            }
        });
    }
    let forward_app = app.clone();
    let _ = thread::Builder::new()
        .name("multara-remote-events".into())
        .spawn(move || forward(&forward_app, receiver));
    watch_data(app);
}

/// 所有写库都走同一个连接，挂 update_hook 就能覆盖本机界面、远程、CLI、IM 渠道等全部来源。
/// 钩子在持有数据库锁时同步执行，只发信号，不做别的。
fn watch_data(app: &AppHandle) {
    let (sender, receiver) = mpsc::channel::<()>();
    {
        let state = app.state::<AppState>();
        let Ok(db) = state.lock_db() else {
            return;
        };
        db.update_hook(Some(
            move |_: rusqlite::hooks::Action, _: &str, table: &str, _: i64| {
                if WATCHED_TABLES.contains(&table) {
                    let _ = sender.send(());
                }
            },
        ));
    }
    let _ = thread::Builder::new()
        .name("multara-remote-data".into())
        .spawn(move || {
            while receiver.recv().is_ok() {
                thread::sleep(DATA_DEBOUNCE);
                while receiver.try_recv().is_ok() {}
                for (_, conn) in server::paired_connections() {
                    conn.send(Frame::Evt {
                        event: DATA_CHANGED_EVENT.to_string(),
                        payload: Value::Null,
                    });
                }
            }
        });
}

fn forward(app: &AppHandle, receiver: mpsc::Receiver<(&'static str, String)>) {
    let mut cache = Cache::default();
    while let Ok((name, raw)) = receiver.recv() {
        let payload: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        for (device_id, conn) in server::paired_connections() {
            let Some(ctx) = cache.device(app, &device_id) else {
                continue;
            };
            let allowed = match name {
                name if ADMIN_EVENTS.contains(&name) => ctx.can(Perm::RemoteAdmin),
                "terminal-data" | "terminal-exit" => arg(&payload, "id")
                    .and_then(terminals::owner)
                    .is_some_and(|owner| owner == device_id),
                "inbox-changed" => true,
                "workflow-run-changed" | "workflow-node-changed" | "workflow-node-log" => {
                    ctx.group.page_visible(store::PAGE_WORKFLOWS)
                }
                "explorer-fs-changed" => arg(&payload, "workspaceId").is_some_and(|id| {
                    cache.visible(app, &ctx, Key::Workspace(device_id.clone(), id.to_string()))
                }),
                _ => payload
                    .as_str()
                    .or_else(|| arg(&payload, "sessionId"))
                    .is_some_and(|id| {
                        cache.visible(app, &ctx, Key::Session(device_id.clone(), id.to_string()))
                    }),
            };
            if !allowed {
                continue;
            }
            // inbox-changed 只是"请刷新"信号，不带具体会话。
            let payload = if name == "inbox-changed" {
                Value::Null
            } else {
                payload.clone()
            };
            conn.send(Frame::Evt {
                event: name.to_string(),
                payload,
            });
        }
    }
}

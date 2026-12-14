//! 能力表。扩展页面和进程只能走这里，并且先过已授予的权限。
//! 还没接到具体实现的能力会返回明确错误，不会静默当成成功。

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

use super::Loaded;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cap {
    pub id: &'static str,
    pub permission: &'static str,
    pub confirm: bool,
    pub wired: bool,
}

pub const CAPS: &[Cap] = &[
    Cap {
        id: "task.list",
        permission: "task.read",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "task.get",
        permission: "task.read",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "task.create",
        permission: "task.write",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "task.update",
        permission: "task.write",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "agent.list",
        permission: "agent.read",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "agent.get",
        permission: "agent.read",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "project.list",
        permission: "project.read",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "session.fillComposer",
        permission: "session.fillComposer",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "session.context",
        permission: "session.context",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "settings.get",
        permission: "settings.read",
        confirm: false,
        wired: true,
    },
    Cap {
        id: "settings.set",
        permission: "settings.write",
        confirm: false,
        wired: true,
    },
    Cap {
        id: "surface.open",
        permission: "surface.open",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "file.read",
        permission: "file.read",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "file.write",
        permission: "file.write",
        confirm: true,
        wired: false,
    },
    Cap {
        id: "git.status",
        permission: "git.read",
        confirm: false,
        wired: false,
    },
    Cap {
        id: "git.commit",
        permission: "git.write",
        confirm: true,
        wired: false,
    },
    Cap {
        id: "git.push",
        permission: "git.push",
        confirm: true,
        wired: false,
    },
    Cap {
        id: "secrets.get",
        permission: "secrets",
        confirm: true,
        wired: true,
    },
    Cap {
        id: "secrets.set",
        permission: "secrets",
        confirm: true,
        wired: true,
    },
];

pub fn find(id: &str) -> Option<&'static Cap> {
    CAPS.iter().find(|cap| cap.id == id)
}

pub fn invoke(db: &Connection, loaded: &Loaded, id: &str, args: &Value) -> Result<Value, String> {
    let Some(cap) = find(id) else {
        return Err(tr!("没有能力 {id}", id = id));
    };
    if !loaded.granted(cap.permission) {
        return Err(tr!("扩展没有权限 {name}", name = cap.permission));
    }
    if !cap.wired {
        return Err(tr!("能力 {id} 还没有接到宿主", id = id));
    }
    match id {
        "settings.get" => {
            let key = args.get("key").and_then(Value::as_str);
            let settings = loaded
                .manifest
                .as_ref()
                .map(|manifest| &manifest.contributes.settings);
            if let Some(key) = key {
                return Ok(json!({ "value": super::setting_value(db, loaded, key) }));
            }
            let mut values = serde_json::Map::new();
            if let Some(settings) = settings {
                for key in settings.keys() {
                    values.insert(key.clone(), super::setting_value(db, loaded, key));
                }
            }
            Ok(json!({ "values": values }))
        }
        "settings.set" => {
            let key = args
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| tr!("缺少 key"))?;
            let value = args.get("value").cloned().unwrap_or(Value::Null);
            super::overrides::set(
                db,
                &loaded.row.id,
                "setting",
                key,
                &json!({ "value": value }),
            )?;
            super::invalidate();
            Ok(json!({ "ok": true }))
        }
        "secrets.get" => {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| tr!("缺少 name"))?;
            Ok(json!({ "value": super::host::secret_get(&loaded.row.id, name)? }))
        }
        "secrets.set" => {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| tr!("缺少 name"))?;
            let value = args.get("value").and_then(Value::as_str).unwrap_or("");
            super::host::secret_set(&loaded.row.id, name, value)?;
            Ok(json!({ "ok": true }))
        }
        _ => Err(tr!("能力 {id} 还没有接到宿主", id = id)),
    }
}

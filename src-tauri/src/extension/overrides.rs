//! 覆盖层：用户对已安装扩展的修改，存在扩展目录之外（方案 §4.2）。
//! 只允许白名单字段；合并顺序是扩展原始 → 覆盖层。

use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{Map, Value};

pub const KINDS: &[&str] = &[
    "agent", "skill", "mcp", "setting", "view", "command", "hook",
];

/// 每种贡献物允许覆盖的字段
fn allowed(kind: &str) -> &'static [&'static str] {
    match kind {
        "agent" => &[
            "name",
            "avatar",
            "runtimeId",
            "model",
            "enabled",
            "userInstructions",
            "maxConcurrentTasks",
        ],
        "skill" => &["enabled", "userInstructions"],
        "mcp" => &["enabled", "env", "args"],
        "setting" => &["value"],
        "view" | "command" | "hook" => &["enabled", "hiddenMenus"],
        _ => &[],
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    pub ext_id: String,
    pub item_kind: String,
    pub item_id: String,
    pub patch: Value,
    pub stale: bool,
    pub updated_at: String,
}

/// 去掉不允许的字段；有不允许的字段时报错，告诉用户先分离
pub fn sanitize(kind: &str, patch: &Value) -> Result<Value, String> {
    if !KINDS.contains(&kind) {
        return Err(tr!("不支持覆盖 {kind}", kind = kind));
    }
    let Some(object) = patch.as_object() else {
        return Err(tr!("覆盖内容应为对象"));
    };
    let fields = allowed(kind);
    let mut out = Map::new();
    for (key, value) in object {
        if !fields.contains(&key.as_str()) {
            return Err(tr!(
                "字段 {field} 不能在覆盖层修改；需要改它请先「复制为我的扩展」",
                field = key
            ));
        }
        if kind == "mcp" && key == "env" {
            let Some(env) = value.as_object() else {
                return Err(tr!("env 应为对象"));
            };
            for (name, value) in env {
                if !value.is_string() {
                    return Err(tr!("env.{name} 应为字符串", name = name));
                }
            }
        }
        out.insert(key.clone(), value.clone());
    }
    Ok(Value::Object(out))
}

pub fn list(db: &Connection, ext_id: &str) -> Result<Vec<Override>, String> {
    let mut statement = db
        .prepare(
            "SELECT ext_id, item_kind, item_id, patch_json, stale, updated_at
             FROM extension_overrides WHERE ext_id = ?1 ORDER BY item_kind, item_id",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([ext_id], |row| {
            Ok(Override {
                ext_id: row.get(0)?,
                item_kind: row.get(1)?,
                item_id: row.get(2)?,
                patch: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or(Value::Null),
                stale: row.get::<_, i64>(4)? != 0,
                updated_at: row.get(5)?,
            })
        })
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string());
    rows
}

pub fn get(db: &Connection, ext_id: &str, kind: &str, item_id: &str) -> Value {
    db.query_row(
        "SELECT patch_json FROM extension_overrides WHERE ext_id = ?1 AND item_kind = ?2 AND item_id = ?3",
        params![ext_id, kind, item_id],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|text| serde_json::from_str(&text).ok())
    .unwrap_or(Value::Null)
}

/// 合并写入：新 patch 的字段覆盖旧字段，值为 null 表示删掉该字段
pub fn set(
    db: &Connection,
    ext_id: &str,
    kind: &str,
    item_id: &str,
    patch: &Value,
) -> Result<Value, String> {
    let patch = sanitize(kind, patch)?;
    let mut merged = get(db, ext_id, kind, item_id)
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (key, value) in patch.as_object().into_iter().flatten() {
        if value.is_null() {
            merged.remove(key);
        } else {
            merged.insert(key.clone(), value.clone());
        }
    }
    if merged.is_empty() {
        reset(db, ext_id, kind, item_id)?;
        return Ok(Value::Object(merged));
    }
    let merged = Value::Object(merged);
    db.execute(
        "INSERT INTO extension_overrides (ext_id, item_kind, item_id, patch_json, stale, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, ?5)
         ON CONFLICT(ext_id, item_kind, item_id) DO UPDATE SET patch_json = excluded.patch_json,
           stale = 0, updated_at = excluded.updated_at",
        params![
            ext_id,
            kind,
            item_id,
            merged.to_string(),
            chrono::Utc::now().to_rfc3339()
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(merged)
}

pub fn reset(db: &Connection, ext_id: &str, kind: &str, item_id: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM extension_overrides WHERE ext_id = ?1 AND item_kind = ?2 AND item_id = ?3",
        params![ext_id, kind, item_id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// 升级后对不上的项标成失效，不删、不报错
pub fn mark_stale(db: &Connection, ext_id: &str, live: &[(String, String)]) -> Result<(), String> {
    for item in list(db, ext_id)? {
        let alive = live
            .iter()
            .any(|(kind, id)| kind == &item.item_kind && id == &item.item_id);
        db.execute(
            "UPDATE extension_overrides SET stale = ?4 WHERE ext_id = ?1 AND item_kind = ?2 AND item_id = ?3",
            params![ext_id, item.item_kind, item.item_id, (!alive) as i64],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// 把覆盖层叠到一个 JSON 对象上（只叠白名单字段，`userInstructions` 由调用方拼）
pub fn apply(base: &Value, patch: &Value) -> Value {
    let mut out = base.clone();
    if let (Some(target), Some(patch)) = (out.as_object_mut(), patch.as_object()) {
        for (key, value) in patch {
            if key == "env" {
                let env = target
                    .entry("env")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let (Some(env), Some(patch_env)) = (env.as_object_mut(), value.as_object()) {
                    for (name, value) in patch_env {
                        env.insert(name.clone(), value.clone());
                    }
                }
            } else {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db
    }

    #[test]
    fn rejects_fields_outside_whitelist() {
        assert!(sanitize("skill", &json!({ "body": "x" })).is_err());
        assert!(sanitize("mcp", &json!({ "command": "rm" })).is_err());
        assert!(sanitize("agent", &json!({ "instructions": "x" })).is_err());
        assert!(sanitize("agent", &json!({ "userInstructions": "x", "model": "m" })).is_ok());
    }

    #[test]
    fn set_merges_and_null_removes() {
        let db = db();
        set(
            &db,
            "a.b",
            "agent",
            "bot",
            &json!({ "name": "A", "model": "m" }),
        )
        .unwrap();
        let merged = set(&db, "a.b", "agent", "bot", &json!({ "model": null })).unwrap();
        assert_eq!(merged, json!({ "name": "A" }));
        set(&db, "a.b", "agent", "bot", &json!({ "name": null })).unwrap();
        assert!(list(&db, "a.b").unwrap().is_empty());
    }

    #[test]
    fn stale_marks_missing_items() {
        let db = db();
        set(&db, "a.b", "skill", "s1", &json!({ "enabled": false })).unwrap();
        set(&db, "a.b", "skill", "s2", &json!({ "enabled": false })).unwrap();
        mark_stale(&db, "a.b", &[("skill".into(), "s1".into())]).unwrap();
        let rows = list(&db, "a.b").unwrap();
        assert!(!rows.iter().find(|r| r.item_id == "s1").unwrap().stale);
        assert!(rows.iter().find(|r| r.item_id == "s2").unwrap().stale);
    }

    #[test]
    fn apply_merges_env() {
        let base = json!({ "command": "node", "env": { "A": "1", "B": "2" } });
        let out = apply(&base, &json!({ "env": { "B": "3" } }));
        assert_eq!(
            out,
            json!({ "command": "node", "env": { "A": "1", "B": "3" } })
        );
    }
}

//! 界面状态（打开的标签、布局、偏好）存在数据库里，开发包和安装包共用一份。

use std::collections::HashMap;

use rusqlite::{params, Connection};
use tauri::AppHandle;

use crate::commands::off_main;

const MIGRATED_KEY: &str = "migratedUiState";

/// 第一次读取时把调用方浏览器里的旧值搬进来，之后只认数据库。
fn load(
    db: &Connection,
    legacy: HashMap<String, String>,
) -> rusqlite::Result<HashMap<String, String>> {
    let tx = db.unchecked_transaction()?;
    let first = tx.execute(
        "INSERT OR IGNORE INTO app_settings (key, value) VALUES (?1, '1')",
        [MIGRATED_KEY],
    )? > 0;
    if first {
        for (key, value) in legacy {
            tx.execute(
                "INSERT OR IGNORE INTO ui_state (key, value) VALUES (?1, ?2)",
                params![key, value],
            )?;
        }
    }
    tx.commit()?;
    let mut statement = db.prepare("SELECT key, value FROM ui_state")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

fn save(db: &Connection, changes: HashMap<String, Option<String>>) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    for (key, value) in changes {
        match value {
            Some(value) => tx.execute(
                "INSERT INTO ui_state (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )?,
            None => tx.execute("DELETE FROM ui_state WHERE key=?1", [key])?,
        };
    }
    tx.commit()
}

#[tauri::command]
pub async fn load_ui_state(
    legacy: HashMap<String, String>,
    app: AppHandle,
) -> Result<HashMap<String, String>, String> {
    off_main(app, move |state| {
        load(&*state.lock_db()?, legacy).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn save_ui_state(
    changes: HashMap<String, Option<String>>,
    app: AppHandle,
) -> Result<(), String> {
    off_main(app, move |state| {
        save(&*state.lock_db()?, changes).map_err(|error| error.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_once_and_keeps_later_changes() {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        let legacy = |value: &str| HashMap::from([("multara.a".to_string(), value.to_string())]);

        assert_eq!(load(&db, legacy("dev")).unwrap(), legacy("dev"));
        save(
            &db,
            HashMap::from([("multara.a".to_string(), Some("new".to_string()))]),
        )
        .unwrap();
        assert_eq!(load(&db, legacy("prod")).unwrap(), legacy("new"));

        save(&db, HashMap::from([("multara.a".to_string(), None)])).unwrap();
        assert!(load(&db, legacy("prod")).unwrap().is_empty());
    }
}

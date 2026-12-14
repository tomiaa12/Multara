//! 扩展表 `extensions` 的读写。

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Installed,
    Dev,
    Forked,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Dev => "dev",
            Self::Forked => "forked",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "dev" => Self::Dev,
            "forked" => Self::Forked,
            _ => Self::Installed,
        }
    }

    pub fn writable(self) -> bool {
        self != Self::Installed
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub version: String,
    pub state: State,
    pub dir: String,
    pub enabled: bool,
    pub source_url: Option<String>,
    pub r#ref: Option<String>,
    pub resolved_commit: Option<String>,
    pub sha256: Option<String>,
    pub pinned: bool,
    pub previous_dir: Option<String>,
    pub previous_version: Option<String>,
    pub granted_permissions: Vec<String>,
    pub disabled_items: Vec<String>,
    pub installed_at: String,
    pub updated_at: String,
}

const COLUMNS: &str =
    "id, version, state, dir, enabled, source_url, ref, resolved_commit, sha256, \
     pinned, previous_dir, previous_version, granted_permissions_json, disabled_items_json, \
     installed_at, updated_at";

fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    let list = |text: String| serde_json::from_str::<Vec<String>>(&text).unwrap_or_default();
    Ok(Row {
        id: row.get(0)?,
        version: row.get(1)?,
        state: State::parse(&row.get::<_, String>(2)?),
        dir: row.get(3)?,
        enabled: row.get::<_, i64>(4)? != 0,
        source_url: row.get(5)?,
        r#ref: row.get(6)?,
        resolved_commit: row.get(7)?,
        sha256: row.get(8)?,
        pinned: row.get::<_, i64>(9)? != 0,
        previous_dir: row.get(10)?,
        previous_version: row.get(11)?,
        granted_permissions: list(row.get(12)?),
        disabled_items: list(row.get(13)?),
        installed_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

pub fn list(db: &Connection) -> Result<Vec<Row>, String> {
    let mut statement = db
        .prepare(&format!("SELECT {COLUMNS} FROM extensions ORDER BY id"))
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], from_row)
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string());
    rows
}

pub fn get(db: &Connection, id: &str) -> Result<Option<Row>, String> {
    db.query_row(
        &format!("SELECT {COLUMNS} FROM extensions WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()
    .map_err(|error| error.to_string())
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn upsert(db: &Connection, row: &Row) -> Result<(), String> {
    let json = |list: &Vec<String>| serde_json::to_string(list).unwrap_or_else(|_| "[]".into());
    db.execute(
        &format!(
            "INSERT INTO extensions ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET version = excluded.version, state = excluded.state, dir = excluded.dir,
               enabled = excluded.enabled, source_url = excluded.source_url, ref = excluded.ref,
               resolved_commit = excluded.resolved_commit, sha256 = excluded.sha256, pinned = excluded.pinned,
               previous_dir = excluded.previous_dir, previous_version = excluded.previous_version,
               granted_permissions_json = excluded.granted_permissions_json,
               disabled_items_json = excluded.disabled_items_json, updated_at = excluded.updated_at"
        ),
        params![
            row.id,
            row.version,
            row.state.as_str(),
            row.dir,
            row.enabled as i64,
            row.source_url,
            row.r#ref,
            row.resolved_commit,
            row.sha256,
            row.pinned as i64,
            row.previous_dir,
            row.previous_version,
            json(&row.granted_permissions),
            json(&row.disabled_items),
            row.installed_at,
            now(),
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn new_row(id: &str, version: &str, state: State, dir: &str) -> Row {
    let at = now();
    Row {
        id: id.to_string(),
        version: version.to_string(),
        state,
        dir: dir.to_string(),
        enabled: true,
        source_url: None,
        r#ref: None,
        resolved_commit: None,
        sha256: None,
        pinned: true,
        previous_dir: None,
        previous_version: None,
        granted_permissions: Vec::new(),
        disabled_items: Vec::new(),
        installed_at: at.clone(),
        updated_at: at,
    }
}

pub fn set_enabled(db: &Connection, id: &str, enabled: bool) -> Result<(), String> {
    db.execute(
        "UPDATE extensions SET enabled = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, enabled as i64, now()],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn set_item_disabled(
    db: &Connection,
    id: &str,
    item: &str,
    disabled: bool,
) -> Result<(), String> {
    let Some(mut row) = get(db, id)? else {
        return Err(tr!("扩展不存在"));
    };
    row.disabled_items.retain(|value| value != item);
    if disabled {
        row.disabled_items.push(item.to_string());
    }
    upsert(db, &row)
}

pub fn delete(db: &Connection, id: &str) -> Result<(), String> {
    db.execute("DELETE FROM extensions WHERE id = ?1", [id])
        .map_err(|error| error.to_string())?;
    Ok(())
}

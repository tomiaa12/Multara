use crate::models::RunMode;
use rusqlite::{params, Connection};
use uuid::Uuid;

pub struct Enqueue<'a> {
    pub session_id: &'a str,
    pub turn_id: Option<&'a str>,
    pub agent_id: &'a str,
    pub parent_run_id: Option<&'a str>,
    pub assignment: &'a str,
    pub status: &'a str,
    pub now: &'a str,
    pub mode: RunMode,
    pub kind: &'a str,
    pub delegation_id: Option<&'a str>,
    pub root_run_id: Option<&'a str>,
    pub batch_id: Option<&'a str>,
}

impl<'a> Enqueue<'a> {
    pub fn user(
        session_id: &'a str,
        turn_id: Option<&'a str>,
        agent_id: &'a str,
        assignment: &'a str,
        status: &'a str,
        now: &'a str,
        mode: RunMode,
    ) -> Self {
        Self {
            session_id,
            turn_id,
            agent_id,
            parent_run_id: None,
            assignment,
            status,
            now,
            mode,
            kind: "user",
            delegation_id: None,
            root_run_id: None,
            batch_id: None,
        }
    }
}

pub fn enqueue(db: &Connection, run: Enqueue<'_>) -> Result<String, String> {
    let runtime_id: String = db
        .query_row(
            "SELECT runtime_id FROM agents WHERE id = ?1",
            [run.agent_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let id = Uuid::new_v4().to_string();
    let root = run.root_run_id.unwrap_or(id.as_str());
    let batch = run.batch_id.unwrap_or(id.as_str());
    let kind = if run.kind.is_empty() {
        "user"
    } else {
        run.kind
    };
    db.execute(
        "INSERT INTO agent_runs
         (id, session_id, turn_id, agent_id, runtime_id, parent_run_id, assignment, status, created_at, mode,
          kind, delegation_id, root_run_id, batch_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            id,
            run.session_id,
            run.turn_id,
            run.agent_id,
            runtime_id,
            run.parent_run_id,
            run.assignment,
            run.status,
            run.now,
            run.mode.as_str(),
            kind,
            run.delegation_id,
            root,
            batch
        ],
    )
    .map_err(|error| error.to_string())?;
    let _ = crate::ops::task::sync_from_run(db, run.session_id, "queued", run.now);
    Ok(id)
}

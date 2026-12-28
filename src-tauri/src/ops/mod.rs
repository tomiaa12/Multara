pub mod agent;
pub mod automation;
pub mod canvas;
pub mod chat;
pub mod cli_session;
pub mod delegation;
pub mod inbox;
pub mod message_queue;
pub mod project;
pub mod run;
pub mod session;
pub mod skill;
pub mod squad;
pub mod task;

use rusqlite::Connection;

pub fn json<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|error| error.to_string())
}

pub fn require_agent(db: &Connection, agent_id: &str) -> Result<(), String> {
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)",
            [agent_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if exists {
        Ok(())
    } else {
        Err(tr!("指定的智能体不存在"))
    }
}

pub fn require_project(db: &Connection, project_id: &str) -> Result<(), String> {
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [project_id],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if exists {
        Ok(())
    } else {
        Err(tr!("需求不存在"))
    }
}

pub const TASK_STATUSES: &[&str] = &[
    "backlog",
    "todo",
    "in_progress",
    "done",
    "blocked",
    "cancelled",
];

pub fn parse_task_status(status: &str) -> Result<&'static str, String> {
    // 旧写法保留一版：审核中写成已完成。有文件改动时由 update_status 再标待检查。
    if status == "in_review" {
        return Ok("done");
    }
    TASK_STATUSES
        .iter()
        .copied()
        .find(|item| *item == status)
        .ok_or_else(|| tr!("任务状态无效"))
}

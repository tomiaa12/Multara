use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::Serialize;
use tauri::{AppHandle, Manager};

const MAX_BYTES: u64 = 64 * 1024;
const EXCERPT_CHARS: usize = 4000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFile {
    pub name: String,
    pub updated_at: String,
    pub bytes: u64,
}

pub fn root(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("agent-memories")
}

pub fn ensure(root: &Path, agent_id: &str) -> Result<PathBuf, String> {
    let dir = store_dir(root, agent_id)?;
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

pub fn remove(root: &Path, agent_id: &str) -> Result<(), String> {
    let dir = store_dir(root, agent_id)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn list(root: &Path, agent_id: &str) -> Result<Vec<MemoryFile>, String> {
    let dir = store_dir(root, agent_id)?;
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name().to_string_lossy().to_string();
        if file_name(&name).is_err() {
            continue;
        }
        let meta = entry.metadata().map_err(|error| error.to_string())?;
        if !meta.is_file() {
            continue;
        }
        files.push(MemoryFile {
            name,
            updated_at: stamp(meta.modified().ok()),
            bytes: meta.len(),
        });
    }
    files.sort_by(
        |left, right| match (left.name.as_str(), right.name.as_str()) {
            ("MEMORY.md", _) => std::cmp::Ordering::Less,
            (_, "MEMORY.md") => std::cmp::Ordering::Greater,
            _ => left.name.cmp(&right.name),
        },
    );
    Ok(files)
}

pub fn read(root: &Path, agent_id: &str, name: &str) -> Result<String, String> {
    let path = file_path(root, agent_id, name)?;
    if !path.exists() {
        return Ok(String::new());
    }
    fs::read_to_string(&path).map_err(|error| error.to_string())
}

pub fn write(root: &Path, agent_id: &str, name: &str, content: &str) -> Result<(), String> {
    if content.len() as u64 > MAX_BYTES {
        return Err(crate::tr!("记忆文件不能超过 64KB"));
    }
    let path = file_path(root, agent_id, name)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(&path, content).map_err(|error| error.to_string())
}

/// 运行简报里带上现有 MEMORY.md，过长则截断。文件不存在时返回空。
pub fn excerpt(dir: &Path) -> String {
    let path = dir.join("MEMORY.md");
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= EXCERPT_CHARS {
        return trimmed.to_string();
    }
    format!("{}…", chars[..EXCERPT_CHARS].iter().collect::<String>())
}

fn store_dir(root: &Path, agent_id: &str) -> Result<PathBuf, String> {
    Ok(root.join(agent_segment(agent_id)?))
}

fn file_path(root: &Path, agent_id: &str, name: &str) -> Result<PathBuf, String> {
    let name = file_name(name)?;
    Ok(store_dir(root, agent_id)?.join(name))
}

fn agent_segment(agent_id: &str) -> Result<String, String> {
    let id = agent_id.trim();
    if id.is_empty()
        || id.len() > 80
        || !id
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || char == '-' || char == '_')
    {
        return Err(crate::tr!("无效的智能体"));
    }
    Ok(id.to_string())
}

fn file_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let ok = name.len() <= 84
        && name.ends_with(".md")
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || matches!(char, '.' | '_' | '-'));
    if !ok {
        return Err(crate::tr!("记忆文件名只能是英文、数字和 .md"));
    }
    Ok(name)
}

fn stamp(modified: Option<SystemTime>) -> String {
    modified
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .and_then(|duration| DateTime::<Utc>::from_timestamp(duration.as_secs() as i64, 0))
        .map(|time| time.to_rfc3339())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_isolated_per_agent_and_rejects_path_escape() {
        let root = std::env::temp_dir().join(format!("multara-memory-{}", uuid::Uuid::new_v4()));
        let dir = ensure(&root, "agent-a").unwrap();
        write(&root, "agent-a", "MEMORY.md", "prefers tabs\n").unwrap();
        write(&root, "agent-a", "notes.md", "side note").unwrap();
        assert_eq!(
            read(&root, "agent-a", "MEMORY.md").unwrap(),
            "prefers tabs\n"
        );
        assert!(read(&root, "agent-b", "MEMORY.md").unwrap().is_empty());
        let names: Vec<_> = list(&root, "agent-a")
            .unwrap()
            .into_iter()
            .map(|file| file.name)
            .collect();
        assert_eq!(names, vec!["MEMORY.md", "notes.md"]);
        assert!(file_name("../MEMORY.md").is_err());
        assert!(file_name("nested/MEMORY.md").is_err());
        assert!(write(&root, "agent-a", "../MEMORY.md", "nope").is_err());
        assert!(excerpt(&dir).contains("prefers tabs"));
        let _ = fs::remove_dir_all(root);
    }
}

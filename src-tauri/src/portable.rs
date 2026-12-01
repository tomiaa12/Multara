//! 智能体、小队、Skill、MCP 的主机间搬运。
//! 记忆、环境变量和 OAuth 令牌不在包里。MCP 的配置原文（可能含请求头里的密钥）只在
//! 调用方已通过「修改文件」权限后才出现在导出结果里。

use std::fs;
use std::path::{Component, Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{Agent, AgentInput, GlobalResource, Squad, SquadInput};
use crate::ops;
use crate::resources::{self, McpPut};
use crate::runtime;

const MAX_FILE_BYTES: usize = 1024 * 1024;
const MAX_SKILL_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Conflict {
    Skip,
    Rename,
    Overwrite,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSnapshot {
    pub kind: String,
    pub agents: Vec<Agent>,
    pub squads: Vec<Squad>,
    pub skills: Vec<SkillBundle>,
    pub mcps: Vec<McpBundle>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillBundle {
    #[serde(flatten)]
    pub resource: GlobalResource,
    pub files: Vec<TextFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpBundle {
    #[serde(flatten)]
    pub resource: GlobalResource,
    pub entry: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_error: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFile {
    pub path: String,
    pub content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub kind: String,
    pub on_conflict: String,
    #[serde(default)]
    pub host_id: String,
    #[serde(default)]
    pub agents: Vec<IncomingAgent>,
    #[serde(default)]
    pub squads: Vec<IncomingSquad>,
    #[serde(default)]
    pub skills: Vec<IncomingSkill>,
    #[serde(default)]
    pub mcps: Vec<IncomingMcp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingAgent {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub runtime_id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_concurrency")]
    pub max_concurrent_tasks: u8,
    #[serde(default)]
    pub skill_ids: Vec<String>,
    #[serde(default)]
    pub mcp_ids: Vec<String>,
    #[serde(default)]
    pub system_key: Option<String>,
}

fn default_concurrency() -> u8 {
    1
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingSquad {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub instructions: String,
    pub leader_agent_id: String,
    #[serde(default)]
    pub member_agent_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingSkill {
    pub owner: String,
    pub name: String,
    pub files: Vec<TextFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingMcp {
    pub owner: String,
    pub name: String,
    pub entry: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: Vec<String>,
    pub skipped: Vec<Skipped>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

pub fn export(db: &Connection, kind: &str) -> Result<CatalogSnapshot, String> {
    match kind {
        "agents" | "squads" | "skills" | "mcp" => {}
        _ => return Err(tr!("导出类型无效")),
    }
    let agents = ops::agent::list(db)?
        .into_iter()
        .filter(|agent| agent.system_key.is_none())
        .collect();
    let squads = if kind == "squads" {
        ops::squad::list(db)?
    } else {
        Vec::new()
    };
    let resources = resources::scan();
    let skills = if kind == "skills" {
        resources
            .iter()
            .filter(|item| item.kind == "skill" && !item.owner.starts_with("ws/"))
            .map(skill_bundle)
            .collect()
    } else {
        Vec::new()
    };
    let mcps = if kind == "mcp" {
        resources
            .iter()
            .filter(|item| item.kind == "mcp" && !item.owner.starts_with("ws/"))
            .map(mcp_bundle)
            .collect()
    } else {
        Vec::new()
    };
    Ok(CatalogSnapshot {
        kind: kind.to_string(),
        agents,
        squads,
        skills,
        mcps,
    })
}

fn skill_bundle(resource: &GlobalResource) -> SkillBundle {
    match read_skill_tree(Path::new(&resource.source_path)) {
        Ok(files) => SkillBundle {
            resource: resource.clone(),
            files,
            export_error: None,
        },
        Err(error) => SkillBundle {
            resource: resource.clone(),
            files: Vec::new(),
            export_error: Some(error),
        },
    }
}

fn mcp_bundle(resource: &GlobalResource) -> McpBundle {
    match resources::read_mcp_entry(&resource.owner, &resource.name) {
        Ok(entry) => McpBundle {
            resource: resource.clone(),
            entry,
            export_error: None,
        },
        Err(error) => McpBundle {
            resource: resource.clone(),
            entry: Value::Null,
            export_error: Some(error),
        },
    }
}

pub fn import(db: &mut Connection, request: &ImportRequest) -> Result<ImportReport, String> {
    let conflict = parse_conflict(&request.on_conflict)?;
    let mut imported = Vec::new();
    let mut skipped = Vec::new();
    match request.kind.as_str() {
        "agents" => import_agents(db, request, conflict, &mut imported, &mut skipped)?,
        "squads" => import_squads(db, request, conflict, &mut imported, &mut skipped)?,
        "skills" => import_skills(request, conflict, &mut imported, &mut skipped)?,
        "mcp" => import_mcps(request, conflict, &mut imported, &mut skipped)?,
        _ => return Err(tr!("导入类型无效")),
    }
    Ok(ImportReport { imported, skipped })
}

fn import_agents(
    db: &mut Connection,
    request: &ImportRequest,
    conflict: Conflict,
    imported: &mut Vec<String>,
    skipped: &mut Vec<Skipped>,
) -> Result<(), String> {
    let resources = resources::scan();
    for agent in &request.agents {
        if agent.system_key.is_some() {
            skipped.push(Skipped {
                name: agent.name.clone(),
                reason: tr!("系统智能体不能导入"),
            });
            continue;
        }
        let name = agent.name.trim();
        if name.is_empty() {
            continue;
        }
        if !runtime_available(db, &agent.runtime_id) {
            skipped.push(Skipped {
                name: name.to_string(),
                reason: tr!("本机没有运行时 {runtime}", runtime = agent.runtime_id),
            });
            continue;
        }
        let locals = ops::agent::list(db)?;
        let matches: Vec<&Agent> = locals
            .iter()
            .filter(|item| item.system_key.is_none() && item.name == name)
            .collect();
        let (id, saved_name) = match resolve_named(
            matches.len(),
            name,
            conflict,
            matches.first().map(|item| item.id.clone()),
        ) {
            NameAction::Skip(reason) => {
                skipped.push(Skipped {
                    name: name.to_string(),
                    reason,
                });
                continue;
            }
            NameAction::Write { id, name } => (id, name),
        };
        let skill_ids = remap_ids(&resources, "skill", &agent.skill_ids, name, skipped);
        let mcp_ids = remap_ids(&resources, "mcp", &agent.mcp_ids, name, skipped);
        ops::agent::save(
            db,
            AgentInput {
                id,
                name: saved_name,
                avatar: agent.avatar.clone(),
                description: agent.description.clone(),
                instructions: agent.instructions.clone(),
                runtime_id: agent.runtime_id.clone(),
                model: agent.model.clone(),
                max_concurrent_tasks: agent.max_concurrent_tasks.clamp(1, 6),
                skill_ids,
                mcp_ids,
            },
            false,
        )?;
        imported.push(name.to_string());
    }
    Ok(())
}

fn import_squads(
    db: &mut Connection,
    request: &ImportRequest,
    conflict: Conflict,
    imported: &mut Vec<String>,
    skipped: &mut Vec<Skipped>,
) -> Result<(), String> {
    let roster: std::collections::HashMap<&str, &str> = request
        .agents
        .iter()
        .map(|agent| (agent.id.as_str(), agent.name.as_str()))
        .collect();
    for squad in &request.squads {
        let name = squad.name.trim();
        if name.is_empty() {
            continue;
        }
        let locals = ops::squad::list(db)?;
        let matches: Vec<&Squad> = locals.iter().filter(|item| item.name == name).collect();
        let (id, saved_name) = match resolve_named(
            matches.len(),
            name,
            conflict,
            matches.first().map(|item| item.id.clone()),
        ) {
            NameAction::Skip(reason) => {
                skipped.push(Skipped {
                    name: name.to_string(),
                    reason,
                });
                continue;
            }
            NameAction::Write { id, name } => (id, name),
        };
        let agents = ops::agent::list(db)?;
        let map_member = |remote_id: &str| -> Result<String, String> {
            let remote_name = roster.get(remote_id).copied().unwrap_or("");
            if remote_name.is_empty() {
                return Err(tr!("找不到成员名称"));
            }
            let found: Vec<&Agent> = agents
                .iter()
                .filter(|agent| agent.system_key.is_none() && agent.name == remote_name)
                .collect();
            match found.as_slice() {
                [one] => Ok(one.id.clone()),
                [] => Err(tr!("本机没有同名智能体：{name}", name = remote_name)),
                _ => Err(tr!("本机有多个同名智能体：{name}", name = remote_name)),
            }
        };
        let leader = match map_member(&squad.leader_agent_id) {
            Ok(id) => id,
            Err(reason) => {
                skipped.push(Skipped {
                    name: name.to_string(),
                    reason,
                });
                continue;
            }
        };
        let mut members = Vec::new();
        let mut member_failed = false;
        for remote_id in &squad.member_agent_ids {
            match map_member(remote_id) {
                Ok(id) => {
                    if !members.contains(&id) {
                        members.push(id);
                    }
                }
                Err(reason) => {
                    skipped.push(Skipped {
                        name: name.to_string(),
                        reason,
                    });
                    member_failed = true;
                    break;
                }
            }
        }
        if member_failed {
            continue;
        }
        if !members.contains(&leader) {
            members.push(leader.clone());
        }
        ops::squad::save(
            db,
            SquadInput {
                id,
                name: saved_name,
                description: squad.description.clone(),
                instructions: squad.instructions.clone(),
                leader_agent_id: leader,
                member_agent_ids: members,
            },
        )?;
        imported.push(name.to_string());
    }
    Ok(())
}

fn import_skills(
    request: &ImportRequest,
    conflict: Conflict,
    imported: &mut Vec<String>,
    skipped: &mut Vec<Skipped>,
) -> Result<(), String> {
    for skill in &request.skills {
        let owner = skill.owner.trim();
        let name = skill.name.trim();
        if plain_name(owner).is_err() || plain_name(name).is_err() {
            skipped.push(Skipped {
                name: name.to_string(),
                reason: tr!("名称无效"),
            });
            continue;
        }
        if owner.is_empty() || name.is_empty() {
            continue;
        }
        let Some(root) = resources::skill_root(owner) else {
            skipped.push(Skipped {
                name: name.to_string(),
                reason: tr!("本机不支持这个来源"),
            });
            continue;
        };
        fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        match write_skill_folder(&root, name, &skill.files, conflict) {
            Ok(folder) => imported.push(folder),
            Err(reason) if reason == SKIPPED => skipped.push(Skipped {
                name: name.to_string(),
                reason: tr!("已存在同名 Skill"),
            }),
            Err(reason) => skipped.push(Skipped {
                name: name.to_string(),
                reason,
            }),
        }
    }
    Ok(())
}

fn import_mcps(
    request: &ImportRequest,
    conflict: Conflict,
    imported: &mut Vec<String>,
    skipped: &mut Vec<Skipped>,
) -> Result<(), String> {
    let conflict_name = match conflict {
        Conflict::Skip => "skip",
        Conflict::Rename => "rename",
        Conflict::Overwrite => "overwrite",
    };
    for item in &request.mcps {
        let owner = item.owner.trim();
        let name = item.name.trim();
        if plain_name(owner).is_err() || plain_name(name).is_err() || !item.entry.is_object() {
            skipped.push(Skipped {
                name: name.to_string(),
                reason: tr!("MCP 配置无效"),
            });
            continue;
        }
        match resources::put_mcp_entry(owner, name, item.entry.clone(), conflict_name) {
            Ok(McpPut::Wrote(written)) => imported.push(written),
            Ok(McpPut::Exists) => skipped.push(Skipped {
                name: name.to_string(),
                reason: tr!("已存在同名 MCP"),
            }),
            Err(reason) => skipped.push(Skipped {
                name: name.to_string(),
                reason,
            }),
        }
    }
    Ok(())
}

const SKIPPED: &str = "skip";

fn remap_ids(
    resources: &[GlobalResource],
    kind: &str,
    remote_ids: &[String],
    agent_name: &str,
    skipped: &mut Vec<Skipped>,
) -> Vec<String> {
    let mut ids = Vec::new();
    for remote_id in remote_ids {
        let Some((owner, name)) = resource_owner_name(kind, remote_id) else {
            continue;
        };
        match resources
            .iter()
            .find(|item| item.kind == kind && item.owner == owner && item.name == name)
        {
            Some(item) => ids.push(item.id.clone()),
            None => skipped.push(Skipped {
                name: agent_name.to_string(),
                reason: tr!(
                    "本机没有同名{kind}：{name}",
                    kind = kind_label(kind),
                    name = name
                ),
            }),
        }
    }
    ids
}

fn kind_label(kind: &str) -> &'static str {
    if kind == "mcp" {
        " MCP"
    } else {
        " Skill"
    }
}

fn resource_owner_name<'a>(kind: &str, id: &'a str) -> Option<(&'a str, &'a str)> {
    let rest = id.strip_prefix(kind)?.strip_prefix(':')?;
    let (owner, name) = rest.split_once(':')?;
    if owner.is_empty() || name.is_empty() {
        None
    } else {
        Some((owner, name))
    }
}

enum NameAction {
    Skip(String),
    Write { id: Option<String>, name: String },
}

fn resolve_named(
    count: usize,
    name: &str,
    conflict: Conflict,
    existing_id: Option<String>,
) -> NameAction {
    if count == 0 {
        return NameAction::Write {
            id: None,
            name: name.to_string(),
        };
    }
    match conflict {
        Conflict::Skip => NameAction::Skip(tr!("已存在同名项")),
        Conflict::Overwrite if count == 1 => NameAction::Write {
            id: existing_id,
            name: name.to_string(),
        },
        Conflict::Overwrite => NameAction::Skip(tr!("有多个同名项，不能覆盖")),
        Conflict::Rename => match suffixed_name(name, count) {
            Ok(next) => NameAction::Write {
                id: None,
                name: next,
            },
            Err(reason) => NameAction::Skip(reason),
        },
    }
}

fn suffixed_name(name: &str, _count: usize) -> Result<String, String> {
    Ok(format!("{name} 副本"))
}

fn runtime_available(db: &Connection, runtime_id: &str) -> bool {
    if runtime_id.is_empty() {
        return false;
    }
    if runtime::detect()
        .iter()
        .any(|runtime| runtime.id == runtime_id)
    {
        return true;
    }
    if !runtime_id.starts_with("custom:") {
        return false;
    }
    db.query_row(
        "SELECT 1 FROM custom_runtimes WHERE id=?1",
        [runtime_id],
        |_| Ok(()),
    )
    .is_ok()
}

fn plain_name(value: &str) -> Result<&str, String> {
    if value.is_empty()
        || value.contains('/')
        || value.contains('\\')
        || value.contains("..")
        || value.contains(':')
    {
        return Err(tr!("名称无效"));
    }
    Ok(value)
}

fn parse_conflict(value: &str) -> Result<Conflict, String> {
    match value {
        "skip" => Ok(Conflict::Skip),
        "rename" => Ok(Conflict::Rename),
        "overwrite" => Ok(Conflict::Overwrite),
        _ => Err(tr!("同名处理方式无效")),
    }
}

/// 审计里只留名称，不留指令、文件和 MCP 配置。
pub fn exported_names(value: &Value) -> Vec<String> {
    let kind = value.get("kind").and_then(Value::as_str).unwrap_or("");
    let key = match kind {
        "agents" => "agents",
        "squads" => "squads",
        "skills" => "skills",
        "mcp" => "mcps",
        _ => return Vec::new(),
    };
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(Value::as_str).map(str::to_string))
                .filter(|name| !name.is_empty())
                .take(40)
                .collect()
        })
        .unwrap_or_default()
}

fn read_skill_tree(root: &Path) -> Result<Vec<TextFile>, String> {
    if !root.is_dir() {
        return Err(tr!("Skill 目录不存在"));
    }
    let mut files = Vec::new();
    let mut total = 0usize;
    walk_skill(root, root, &mut files, &mut total, 0)?;
    if !files.iter().any(|file| file.path == "SKILL.md") {
        return Err(tr!("缺少 SKILL.md"));
    }
    Ok(files)
}

fn walk_skill(
    root: &Path,
    dir: &Path,
    files: &mut Vec<TextFile>,
    total: &mut usize,
    depth: usize,
) -> Result<(), String> {
    if depth > 8 {
        return Err(tr!("Skill 目录层级过深"));
    }
    for entry in fs::read_dir(dir).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        let rel = safe_relative(root, &path)?;
        let rel_text = rel.to_string_lossy().replace('\\', "/");
        if meta.file_type().is_symlink() {
            return Err(tr!("不导出符号链接：{path}", path = rel_text));
        }
        if meta.is_dir() {
            walk_skill(root, &path, files, total, depth + 1)?;
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        if files.len() >= MAX_FILES {
            return Err(tr!("Skill 文件过多"));
        }
        let bytes = fs::read(&path).map_err(|error| error.to_string())?;
        if bytes.len() > MAX_FILE_BYTES || bytes.len() + *total > MAX_SKILL_BYTES {
            return Err(tr!("Skill 体积超过限制"));
        }
        let content = String::from_utf8(bytes)
            .map_err(|_| tr!("包含无法导出的二进制文件：{path}", path = rel_text.clone()))?;
        *total += content.len();
        files.push(TextFile {
            path: rel_text,
            content,
        });
    }
    Ok(())
}

fn write_skill_folder(
    root: &Path,
    name: &str,
    files: &[TextFile],
    conflict: Conflict,
) -> Result<String, String> {
    if !files.iter().any(|file| file.path == "SKILL.md") {
        return Err(tr!("缺少 SKILL.md"));
    }
    let folder = match conflict {
        Conflict::Skip if root.join(name).exists() => return Err(SKIPPED.to_string()),
        Conflict::Overwrite => name.to_string(),
        Conflict::Skip | Conflict::Rename => resources::unique_skill_folder(root, name)?,
    };
    let target = root.join(&folder);
    let temporary = root.join(format!(".{folder}.multara-import"));
    if temporary.exists() {
        fs::remove_dir_all(&temporary).map_err(|error| error.to_string())?;
    }
    fs::create_dir_all(&temporary).map_err(|error| error.to_string())?;
    if let Err(error) = write_files(&temporary, files) {
        let _ = fs::remove_dir_all(&temporary);
        return Err(error);
    }
    if target.exists() {
        fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary, &target).map_err(|error| {
        let _ = fs::remove_dir_all(&temporary);
        error.to_string()
    })?;
    Ok(folder)
}

fn write_files(dir: &Path, files: &[TextFile]) -> Result<(), String> {
    let mut total = 0usize;
    for file in files {
        if file.content.len() > MAX_FILE_BYTES {
            return Err(tr!("Skill 体积超过限制"));
        }
        total += file.content.len();
        if total > MAX_SKILL_BYTES {
            return Err(tr!("Skill 体积超过限制"));
        }
        let relative = safe_rel_text(&file.path)?;
        let target = dir.join(&relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&target, &file.content).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn safe_relative(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let relative = path.strip_prefix(root).map_err(|_| tr!("Skill 路径无效"))?;
    safe_rel_text(&relative.to_string_lossy())
}

fn safe_rel_text(value: &str) -> Result<PathBuf, String> {
    if value.is_empty() || value.contains(':') {
        return Err(tr!("Skill 路径无效"));
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return Err(tr!("Skill 路径无效"));
    }
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(tr!("Skill 路径无效"));
        }
    }
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_and_skip_follow_the_conflict() {
        assert!(matches!(
            resolve_named(0, "审查", Conflict::Skip, None),
            NameAction::Write { id: None, .. }
        ));
        assert!(matches!(
            resolve_named(1, "审查", Conflict::Skip, Some("a".into())),
            NameAction::Skip(_)
        ));
        match resolve_named(1, "审查", Conflict::Overwrite, Some("a".into())) {
            NameAction::Write { id, name } => {
                assert_eq!(id.as_deref(), Some("a"));
                assert_eq!(name, "审查");
            }
            NameAction::Skip(_) => panic!("overwrite one"),
        }
        assert!(matches!(
            resolve_named(2, "审查", Conflict::Overwrite, Some("a".into())),
            NameAction::Skip(_)
        ));
        match resolve_named(1, "审查", Conflict::Rename, None) {
            NameAction::Write { id, name } => {
                assert!(id.is_none());
                assert_ne!(name, "审查");
            }
            NameAction::Skip(_) => panic!("rename"),
        }
    }

    #[test]
    fn skill_folder_rejects_escape_and_keeps_skill_md() {
        let root = std::env::temp_dir().join(format!("multara-portable-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let err = write_skill_folder(
            &root,
            "demo",
            &[TextFile {
                path: "../SKILL.md".into(),
                content: "x".into(),
            }],
            Conflict::Skip,
        );
        assert!(err.is_err());
        let folder = write_skill_folder(
            &root,
            "demo",
            &[TextFile {
                path: "SKILL.md".into(),
                content: "---\nname: demo\n---\n".into(),
            }],
            Conflict::Skip,
        )
        .unwrap();
        assert_eq!(folder, "demo");
        let again = write_skill_folder(
            &root,
            "demo",
            &[TextFile {
                path: "SKILL.md".into(),
                content: "next".into(),
            }],
            Conflict::Skip,
        );
        assert!(again.is_err());
        let renamed = write_skill_folder(
            &root,
            "demo",
            &[TextFile {
                path: "SKILL.md".into(),
                content: "copy".into(),
            }],
            Conflict::Rename,
        )
        .unwrap();
        assert_eq!(renamed, "demo-2");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn exported_names_ignore_file_bodies() {
        let value = serde_json::json!({
            "kind": "skills",
            "skills": [{ "name": "review", "files": [{ "path": "SKILL.md", "content": "secret steps" }] }]
        });
        assert_eq!(exported_names(&value), vec!["review".to_string()]);
    }
}

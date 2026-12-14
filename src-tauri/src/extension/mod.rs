//! 用户级扩展（方案 `docs-文档/扩展系统技术方案.md`）。
//!
//! - `~/.multara/extensions/<id>@<version>/`：已安装，只读，升级整体替换
//! - `~/.multara/extensions-dev/<name>/`：开发中 / 已分离，可写 git 仓库
//! - `~/.multara/extension-data/<id>/`：覆盖层以外的数据：storage、logs、secrets
//!
//! 「有效贡献」快照由表 `extensions` + 清单 + 覆盖层合成，缓存到下次写操作或文件变化。

pub mod caps;
pub mod cli;
pub mod commands;
pub mod example;
pub mod export;
pub mod host;
pub mod install;
pub mod manifest;
pub mod overrides;
pub mod scaffold;
pub mod site;
pub mod store;
pub mod watch;

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        RwLock,
    },
};

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

pub use manifest::Manifest;
pub use store::{Row, State};

pub fn root() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("MULTARA_EXTENSIONS_ROOT") {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(".multara"))
}

pub fn installed_root() -> Option<PathBuf> {
    root().map(|root| root.join("extensions"))
}

pub fn dev_root() -> Option<PathBuf> {
    root().map(|root| root.join("extensions-dev"))
}

pub fn data_dir(id: &str) -> Option<PathBuf> {
    root().map(|root| root.join("extension-data").join(id))
}

/// 已安装目录下的任何路径都不允许写（覆盖层、AI 编辑、CLI 共用这一道检查）
pub fn assert_writable(path: &Path) -> Result<(), String> {
    let Some(installed) = installed_root() else {
        return Ok(());
    };
    let canonical_root = installed.canonicalize().unwrap_or(installed.clone());
    let target = path
        .canonicalize()
        .or_else(|_| {
            path.parent()
                .map(|parent| {
                    parent
                        .canonicalize()
                        .map(|p| p.join(path.file_name().unwrap_or_default()))
                })
                .unwrap_or_else(|| Ok(path.to_path_buf()))
        })
        .unwrap_or_else(|_| path.to_path_buf());
    if target.starts_with(&canonical_root) || path.starts_with(&installed) {
        return Err(tr!(
            "已安装的扩展是只读的。改设置请用覆盖层，改代码请先「复制为我的扩展」"
        ));
    }
    Ok(())
}

static GENERATION: AtomicU64 = AtomicU64::new(1);
static SNAPSHOT: RwLock<Option<(u64, Vec<Loaded>)>> = RwLock::new(None);

pub fn invalidate() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    crate::resources::invalidate_scan_cache();
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// 一个已加载的扩展：表里的行 + 清单 + 校验问题
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    #[serde(flatten)]
    pub row: Row,
    pub manifest: Option<Manifest>,
    pub problems: Vec<manifest::Problem>,
    pub overridden: bool,
}

impl Loaded {
    pub fn dir(&self) -> PathBuf {
        PathBuf::from(&self.row.dir)
    }

    /// 生效：已启用、清单可读、没有校验问题
    pub fn active(&self) -> bool {
        self.row.enabled && self.manifest.is_some() && self.problems.is_empty()
    }

    pub fn item_enabled(&self, item: &str) -> bool {
        !self.row.disabled_items.iter().any(|value| value == item)
    }

    pub fn granted(&self, permission: &str) -> bool {
        self.row
            .granted_permissions
            .iter()
            .any(|value| value == permission)
            || (permission.starts_with("net:")
                && self
                    .row
                    .granted_permissions
                    .iter()
                    .any(|value| value == permission))
    }
}

pub fn load_all(db: &Connection) -> Vec<Loaded> {
    let generation = generation();
    if let Ok(cache) = SNAPSHOT.read() {
        if let Some((at, list)) = cache.as_ref() {
            if *at == generation {
                return list.clone();
            }
        }
    }
    let list = store::list(db)
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let dir = PathBuf::from(&row.dir);
            let (manifest, problems) = match manifest::read(&dir) {
                Ok(manifest) => {
                    let mut problems = manifest::validate(&manifest, &dir);
                    if manifest.id != row.id {
                        problems.push(manifest::Problem {
                            path: "id".into(),
                            message: tr!("清单 id 与安装记录不一致"),
                        });
                    }
                    (Some(manifest), problems)
                }
                Err(message) => (
                    None,
                    vec![manifest::Problem {
                        path: manifest::MANIFEST_FILE.into(),
                        message,
                    }],
                ),
            };
            let overridden = !overrides::list(db, &row.id).unwrap_or_default().is_empty();
            Loaded {
                row,
                manifest,
                problems,
                overridden,
            }
        })
        .collect::<Vec<_>>();
    if let Ok(mut cache) = SNAPSHOT.write() {
        if generation == self::generation() {
            *cache = Some((generation, list.clone()));
        }
    }
    list
}

pub fn active(db: &Connection) -> Vec<Loaded> {
    load_all(db).into_iter().filter(Loaded::active).collect()
}

pub fn find(db: &Connection, id: &str) -> Result<Loaded, String> {
    load_all(db)
        .into_iter()
        .find(|item| item.row.id == id)
        .ok_or_else(|| tr!("扩展 {id} 不存在", id = id))
}

/// 扩展所在的数据库（CLI 子进程和 MCP 启动器也要读，不依赖 AppState）
pub fn open_db() -> Result<Connection, String> {
    let path = crate::cli::db_path()?;
    crate::database::open_file_light(&path)
}

/// 前端 / CLI 用的列表视图：每个扩展的贡献逐项展开，带启停与覆盖状态
pub fn describe(db: &Connection, loaded: &Loaded) -> Value {
    let overrides = overrides::list(db, &loaded.row.id).unwrap_or_default();
    let items = loaded
        .manifest
        .as_ref()
        .map(|manifest| contribution_items(&loaded.dir(), manifest))
        .unwrap_or_default()
        .into_iter()
        .map(|(kind, id, label)| {
            let key = format!("{kind}:{id}");
            json!({
                "kind": kind,
                "id": id,
                "label": label,
                "enabled": loaded.item_enabled(&key),
                "overridden": overrides.iter().any(|o| o.item_kind == kind && o.item_id == id),
            })
        })
        .collect::<Vec<_>>();
    let requested = loaded
        .manifest
        .as_ref()
        .map(|manifest| manifest.permissions.clone())
        .unwrap_or_default();
    let pending = requested
        .iter()
        .filter(|permission| !loaded.granted(permission))
        .cloned()
        .collect::<Vec<_>>();
    json!({
        "row": loaded.row,
        "name": loaded.manifest.as_ref().map(|m| if m.name.is_empty() { m.id.clone() } else { m.name.clone() }),
        "description": loaded.manifest.as_ref().map(|m| m.description.clone()),
        "manifest": loaded.manifest,
        "problems": loaded.problems,
        "active": loaded.active(),
        "items": items,
        "overrides": overrides,
        "requestedPermissions": requested,
        "pendingPermissions": pending,
        "runsProcesses": loaded.manifest.as_ref().is_some_and(Manifest::runs_processes),
        "builtinExample": example::is_example(&loaded.row.id),
        "dataDir": data_dir(&loaded.row.id).map(|p| p.to_string_lossy().to_string()),
    })
}

/// 清单里的贡献逐项列成 (kind, id, label)
pub fn contribution_items(dir: &Path, manifest: &Manifest) -> Vec<(String, String, String)> {
    let c = &manifest.contributes;
    let mut out = Vec::new();
    for path in &c.agents {
        if let Some(agent) = read_json(dir, path) {
            let id = agent_item_id(path, &agent);
            let label = agent["name"].as_str().unwrap_or(&id).to_string();
            out.push(("agent".into(), id, label));
        }
    }
    for path in &c.squads {
        if let Some(squad) = read_json(dir, path) {
            let id = agent_item_id(path, &squad);
            let label = squad["name"].as_str().unwrap_or(&id).to_string();
            out.push(("squad".into(), id, label));
        }
    }
    for path in &c.skills {
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        out.push(("skill".into(), name.clone(), name));
    }
    for name in c.mcp_servers.keys() {
        out.push(("mcp".into(), name.clone(), name.clone()));
    }
    for runtime in &c.runtimes {
        let label = if runtime.name.is_empty() {
            runtime.id.clone()
        } else {
            runtime.name.clone()
        };
        out.push(("runtime".into(), runtime.id.clone(), label));
    }
    for view in &c.views {
        let label = if view.title.is_empty() {
            view.id.clone()
        } else {
            view.title.clone()
        };
        out.push(("view".into(), view.id.clone(), label));
    }
    for renderer in &c.chat_renderers {
        out.push((
            "renderer".into(),
            renderer.fence.clone(),
            renderer.fence.clone(),
        ));
    }
    for command in &c.commands {
        out.push(("command".into(), command.id.clone(), command.title.clone()));
    }
    for item in &c.context_providers {
        out.push(("context".into(), item.id.clone(), item.title.clone()));
    }
    for (index, hook) in c.hooks.iter().enumerate() {
        out.push((
            "hook".into(),
            format!("{}#{index}", hook.on),
            hook.on.clone(),
        ));
    }
    for path in &c.workflow_nodes {
        if let Some(node) = read_json(dir, path) {
            let id = agent_item_id(path, &node);
            out.push((
                "workflowNode".into(),
                id.clone(),
                node["title"].as_str().unwrap_or(&id).to_string(),
            ));
        }
    }
    for path in &c.workflow_templates {
        if let Some(template) = read_json(dir, path) {
            let id = agent_item_id(path, &template);
            out.push((
                "workflowTemplate".into(),
                id.clone(),
                template["name"].as_str().unwrap_or(&id).to_string(),
            ));
        }
    }
    for item in &c.automation_triggers {
        out.push(("trigger".into(), item.id.clone(), item.title.clone()));
    }
    for item in &c.status_items {
        out.push(("status".into(), item.id.clone(), item.id.clone()));
    }
    for key in c.settings.keys() {
        out.push(("setting".into(), key.clone(), key.clone()));
    }
    for path in &c.themes {
        if let Some(theme) = read_json(dir, path) {
            let id = agent_item_id(path, &theme);
            out.push((
                "theme".into(),
                id.clone(),
                theme["name"].as_str().unwrap_or(&id).to_string(),
            ));
        }
    }
    out
}

/// JSON 贡献文件的 id：文件里写了 `id` 就用它，否则取文件名
pub fn agent_item_id(path: &str, value: &Value) -> String {
    value["id"].as_str().map(str::to_string).unwrap_or_else(|| {
        Path::new(path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string())
    })
}

pub fn read_json(dir: &Path, relative: &str) -> Option<Value> {
    let path = manifest::relative_path(dir, relative)?;
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// 扩展设置的当前值：覆盖层 → schema 默认
pub fn setting_value(db: &Connection, loaded: &Loaded, key: &str) -> Value {
    let patch = overrides::get(db, &loaded.row.id, "setting", key);
    if let Some(value) = patch.get("value") {
        return value.clone();
    }
    loaded
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.contributes.settings.get(key))
        .and_then(|schema| schema.get("default"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// 新安装 / 升级后同步智能体等写进数据库的贡献，并刷新覆盖层的失效标记
pub fn after_change(db: &Connection) {
    invalidate();
    for loaded in load_all(db) {
        let live = loaded
            .manifest
            .as_ref()
            .map(|manifest| contribution_items(&loaded.dir(), manifest))
            .unwrap_or_default()
            .into_iter()
            .map(|(kind, id, _)| (kind, id))
            .collect::<Vec<_>>();
        let _ = overrides::mark_stale(db, &loaded.row.id, &live);
    }
    let _ = crate::ops::agent::sync_extension_agents(db);
    invalidate();
}

pub fn set_enabled(db: &Connection, id: &str, enabled: bool) -> Result<(), String> {
    find(db, id)?;
    store::set_enabled(db, id, enabled)?;
    after_change(db);
    if !enabled {
        host::stop_extension(id);
        site::stop(id);
    }
    Ok(())
}

pub fn set_item_enabled(
    db: &Connection,
    id: &str,
    kind: &str,
    item: &str,
    enabled: bool,
) -> Result<(), String> {
    find(db, id)?;
    store::set_item_disabled(db, id, &format!("{kind}:{item}"), !enabled)?;
    after_change(db);
    Ok(())
}

/// 已授予权限：安装 / 升级确认时写入。去重后整体替换。
pub fn grant(db: &Connection, id: &str, permissions: &[String]) -> Result<(), String> {
    let Some(mut row) = store::get(db, id)? else {
        return Err(tr!("扩展 {id} 不存在", id = id));
    };
    let mut list = permissions.to_vec();
    list.sort();
    list.dedup();
    row.granted_permissions = list;
    store::upsert(db, &row)?;
    invalidate();
    Ok(())
}

/// 在开发目录登记一个扩展（`ext dev` / `scaffold` / `fork` 用）
pub fn register_dev(db: &Connection, dir: &Path, state: State) -> Result<Loaded, String> {
    let dir = dir
        .canonicalize()
        .map_err(|_| tr!("目录不存在：{path}", path = dir.display()))?;
    if state == State::Installed {
        return Err(tr!("开发目录不能登记为已安装"));
    }
    if let Some(installed) = installed_root().and_then(|p| p.canonicalize().ok()) {
        if dir.starts_with(installed) {
            return Err(tr!("开发目录不能在已安装目录下"));
        }
    }
    let manifest = manifest::read(&dir)?;
    if !manifest::valid_id(&manifest.id) {
        return Err(tr!("id 应为 publisher.name，只含小写字母、数字、- 和 ."));
    }
    if let Some(existing) = store::get(db, &manifest.id)? {
        if existing.state == State::Installed {
            return Err(tr!(
                "已安装同 id 的扩展 {id}；先卸载，或给开发版换一个 id",
                id = manifest.id
            ));
        }
    }
    let mut row = store::get(db, &manifest.id)?.unwrap_or_else(|| {
        store::new_row(
            &manifest.id,
            &manifest.version,
            state,
            &dir.to_string_lossy(),
        )
    });
    row.version = manifest.version.clone();
    row.dir = dir.to_string_lossy().to_string();
    row.state = state;
    // 自己写的扩展：权限随清单走，不再弹确认
    row.granted_permissions = manifest.permissions.clone();
    store::upsert(db, &row)?;
    after_change(db);
    watch::watch(&dir);
    find(db, &manifest.id)
}

pub fn extension_agent_id(ext_id: &str, item: &str) -> String {
    format!("extension:{ext_id}:{item}")
}

pub fn is_extension_agent(id: &str) -> bool {
    id.starts_with("extension:")
}

/// 扩展提供的智能体不入库。原始指令保留，用户补充说明接在后面。
pub fn contributed_agents(db: &Connection) -> Vec<crate::models::Agent> {
    let mut out = Vec::new();
    for loaded in active(db) {
        let Some(manifest) = loaded.manifest.as_ref() else {
            continue;
        };
        for path in &manifest.contributes.agents {
            let Some(value) = read_json(&loaded.dir(), path) else {
                continue;
            };
            let item = agent_item_id(path, &value);
            if !loaded.item_enabled(&format!("agent:{item}")) {
                continue;
            }
            let patch = overrides::get(db, &loaded.row.id, "agent", &item);
            let merged = overrides::apply(&value, &patch);
            let base = merged["instructions"].as_str().unwrap_or("").trim();
            let extra = patch["userInstructions"].as_str().unwrap_or("").trim();
            let instructions = if extra.is_empty() {
                base.to_string()
            } else if base.is_empty() {
                extra.to_string()
            } else {
                format!("{base}\n\n{extra}")
            };
            out.push(crate::models::Agent {
                id: extension_agent_id(&loaded.row.id, &item),
                name: merged["name"].as_str().unwrap_or(&item).to_string(),
                avatar: merged["avatar"].as_str().unwrap_or("").to_string(),
                description: format!("来自扩展 {}", loaded.row.id),
                instructions,
                runtime_id: merged["runtimeId"].as_str().unwrap_or("cursor").to_string(),
                model: merged["model"].as_str().unwrap_or("").to_string(),
                max_concurrent_tasks: merged["maxConcurrentTasks"]
                    .as_u64()
                    .unwrap_or(1)
                    .clamp(1, 6) as u8,
                skill_ids: Vec::new(),
                mcp_ids: Vec::new(),
                system_key: None,
                system_instructions: None,
            });
        }
    }
    out
}

fn cli_program() -> String {
    if let Ok(path) = std::env::var("MULTARA_CLI") {
        if Path::new(&path).is_file() {
            return path;
        }
    }
    crate::cli::sidecar_path()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| "multara".into())
}

pub fn contributed_resources(db: &Connection) -> Vec<crate::models::GlobalResource> {
    let mut out = Vec::new();
    for loaded in active(db) {
        let Some(manifest) = loaded.manifest.as_ref() else {
            continue;
        };
        for path in &manifest.contributes.skills {
            let name = Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            if !loaded.item_enabled(&format!("skill:{name}")) {
                continue;
            }
            let dir = manifest::relative_path(&loaded.dir(), path);
            let description = dir
                .as_ref()
                .and_then(|dir| std::fs::read_to_string(dir.join("SKILL.md")).ok())
                .and_then(|text| {
                    text.lines()
                        .find(|line| !line.trim().is_empty() && !line.starts_with('#'))
                        .map(|line| line.trim().to_string())
                })
                .unwrap_or_default();
            out.push(crate::models::GlobalResource {
                id: format!("skill:extension:{}/{name}", loaded.row.id),
                kind: "skill",
                owner: "extension".into(),
                scope: "global",
                source_label: format!("扩展 {}", loaded.row.id),
                name: name.clone(),
                description,
                source_path: dir
                    .map(|dir| dir.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                enabled: true,
                updated_at: String::new(),
                transport: String::new(),
                summary: String::new(),
                needs_auth: false,
                config_status: String::new(),
            });
        }
        for (name, server) in &manifest.contributes.mcp_servers {
            if !loaded.item_enabled(&format!("mcp:{name}")) {
                continue;
            }
            let patch = overrides::get(db, &loaded.row.id, "mcp", name);
            if patch.get("enabled").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let (program, args) = (
                cli_program(),
                vec![
                    "ext".into(),
                    "mcp-launch".into(),
                    "--id".into(),
                    loaded.row.id.clone(),
                    "--name".into(),
                    name.clone(),
                ],
            );
            out.push(crate::models::GlobalResource {
                id: format!("mcp:extension:{}/{}", loaded.row.id, name),
                kind: "mcp",
                owner: "extension".into(),
                scope: "global",
                source_label: format!("扩展 {}", loaded.row.id),
                name: name.clone(),
                description: String::new(),
                source_path: loaded.row.dir.clone(),
                enabled: true,
                updated_at: String::new(),
                transport: if server.get("url").is_some() {
                    "http".into()
                } else {
                    "stdio".into()
                },
                summary: format!("{program} {}", args.join(" ")),
                needs_auth: false,
                config_status: "ready".into(),
            });
        }
    }
    out
}

pub fn mcp_launch_entry(db: &Connection, ext_id: &str, name: &str) -> Result<Value, String> {
    let _ = (db, ext_id, name);
    let program = cli_program();
    Ok(json!({
        "command": program,
        "args": ["ext", "mcp-launch", "--id", ext_id, "--name", name],
    }))
}

fn env_pairs(
    db: &Connection,
    loaded: &Loaded,
    value: &Value,
) -> Result<Vec<(String, String)>, String> {
    let mut pairs = Vec::new();
    let Some(env) = value.get("env").and_then(Value::as_object) else {
        return Ok(pairs);
    };
    for (key, raw) in env {
        let text = match raw {
            Value::String(text) => host::resolve_env_value(db, loaded, text)?,
            other => other.to_string(),
        };
        pairs.push((key.clone(), text));
    }
    Ok(pairs)
}

/// `ext mcp-launch` / `ext runtime-launch`：清掉环境后再启动清单里的命令。
pub fn launch(db: &Connection, kind: &str, id: &str, name: &str) -> Result<i32, String> {
    let loaded = find(db, id)?;
    if !loaded.active() {
        return Err(tr!("扩展 {id} 未启用", id = id));
    }
    if !loaded.granted("process") {
        return Err(tr!("扩展没有 process 权限"));
    }
    let manifest = loaded.manifest.as_ref().ok_or_else(|| tr!("清单不可用"))?;
    let (command, args, env) = if kind == "mcp" {
        if !loaded.item_enabled(&format!("mcp:{name}")) {
            return Err(tr!("MCP {name} 已停用", name = name));
        }
        let server = manifest
            .contributes
            .mcp_servers
            .get(name)
            .ok_or_else(|| tr!("没有 MCP {name}", name = name))?;
        let merged = overrides::apply(server, &overrides::get(db, id, "mcp", name));
        let command = merged["command"]
            .as_str()
            .ok_or_else(|| tr!("MCP {name} 没有 command", name = name))?
            .to_string();
        let args = merged["args"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        (command, args, env_pairs(db, &loaded, &merged)?)
    } else {
        let runtime = manifest
            .contributes
            .runtimes
            .iter()
            .find(|item| item.id == name)
            .ok_or_else(|| tr!("没有运行时 {name}", name = name))?;
        let args = runtime.args.clone();
        (runtime.command.clone(), args, Vec::new())
    };
    host::run_inherit(id, &command, &args, &loaded.dir(), &env)
}

pub fn contributed_runtimes(db: &Connection) -> Vec<crate::models::Runtime> {
    let mut out = Vec::new();
    for loaded in active(db) {
        let Some(manifest) = loaded.manifest.as_ref() else {
            continue;
        };
        for runtime in &manifest.contributes.runtimes {
            if !loaded.item_enabled(&format!("runtime:{}", runtime.id)) {
                continue;
            }
            let program = cli_program();
            out.push(crate::runtime::detect_custom(
                format!("ext.{}.{}", loaded.row.id, runtime.id),
                if runtime.name.is_empty() {
                    runtime.id.clone()
                } else {
                    runtime.name.clone()
                },
                program,
                vec![
                    "ext".into(),
                    "runtime-launch".into(),
                    "--id".into(),
                    loaded.row.id.clone(),
                    "--name".into(),
                    runtime.id.clone(),
                ],
                1,
                "extension".into(),
                runtime.protocol.clone(),
                String::new(),
                Vec::new(),
                "cli".into(),
                format!("来自扩展 {}", loaded.row.id),
            ));
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Mutex;

    /// 测试改 `MULTARA_EXTENSIONS_ROOT` 时串行化
    pub static ENV_LOCK: Mutex<()> = Mutex::new(());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_dir_is_read_only() {
        let _guard = test_support::ENV_LOCK.lock().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("MULTARA_EXTENSIONS_ROOT", tmp.path());
        let installed = tmp.path().join("extensions/a.b@1.0.0");
        std::fs::create_dir_all(&installed).unwrap();
        assert!(assert_writable(&installed.join("x.txt")).is_err());
        assert!(assert_writable(&installed).is_err());
        let dev = tmp.path().join("extensions-dev/x");
        std::fs::create_dir_all(&dev).unwrap();
        assert!(assert_writable(&dev.join("x.txt")).is_ok());
        std::env::remove_var("MULTARA_EXTENSIONS_ROOT");
    }
}

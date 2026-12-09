use std::{
    collections::HashSet,
    fs,
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use serde_json::{Map, Value};

use crate::cli_catalog;
use crate::models::{GlobalResource, McpForm, McpInput, PromptFile, ResourceSource};

/// 资源页的 Skill 只扫用户目录，不扫工作区。对话里的项目技能另按工作区根目录收集。
/// MCP 仍可挂工作区配置。
/// 全局 CLI / 路径见 `shared/cli-catalog.json`。
const WORKSPACE_MCP_KEYS: &[(&str, &str)] = &[
    ("mcp", ".mcp.json"),
    ("cursor", ".cursor/mcp.json"),
    ("vscode", ".vscode/mcp.json"),
];

#[derive(PartialEq)]
struct WorkspaceRoot {
    id: String,
    name: String,
    path: PathBuf,
}

static WORKSPACES: Mutex<Vec<WorkspaceRoot>> = Mutex::new(Vec::new());

/// CLI 可能在外部改配置，缓存只挡住短时间内的重复扫描；本模块的写操作会主动失效。
const SCAN_CACHE_TTL: Duration = Duration::from_secs(2);
static SCAN_CACHE: Mutex<Option<(Instant, Vec<GlobalResource>)>> = Mutex::new(None);
static SCAN_GENERATION: AtomicU64 = AtomicU64::new(0);

/// 配置在读和写之间被别的程序改了，就基于新内容重做，最多重做这么多次。
const UPDATE_SERVERS_ATTEMPTS: usize = 3;

/// 导入 / 迁移 Skill 时复制目录的上限，防止误选仓库根目录把几 GB 复制进来。
const SKILL_COPY_SKIP_DIRS: &[&str] = &[".git", "node_modules"];
const SKILL_COPY_MAX_FILES: usize = 2_000;
const SKILL_COPY_MAX_BYTES: u64 = 100 * 1024 * 1024;

const GIT_CLONE_TIMEOUT: Duration = Duration::from_secs(120);

pub fn invalidate_scan_cache() {
    SCAN_GENERATION.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut cache) = SCAN_CACHE.lock() {
        *cache = None;
    }
}

/// 工作区来源的 owner 写成 `ws/<workspaceId>/<key>`，不含冒号，资源 ID 仍可按冒号拆分。
pub fn set_workspace_roots(roots: Vec<(String, String, PathBuf)>) {
    let mut seen = HashSet::new();
    let list: Vec<WorkspaceRoot> = roots
        .into_iter()
        .filter(|(_, _, path)| path.is_dir() && seen.insert(path.clone()))
        .map(|(id, name, path)| WorkspaceRoot { id, name, path })
        .collect();
    let Ok(mut current) = WORKSPACES.lock() else {
        return;
    };
    if *current != list {
        *current = list;
        invalidate_scan_cache();
    }
}

fn workspace_owners(keys: &[(&str, &str)]) -> Vec<String> {
    let Ok(list) = WORKSPACES.lock() else {
        return Vec::new();
    };
    list.iter()
        .flat_map(|root| {
            keys.iter()
                .map(move |(key, _)| format!("ws/{}/{key}", root.id))
        })
        .collect()
}

fn skill_owners() -> Vec<String> {
    cli_catalog::skill_owners()
        .into_iter()
        .map(str::to_string)
        .collect()
}

fn mcp_owners() -> Vec<String> {
    let mut owners: Vec<String> = cli_catalog::mcp_owners()
        .into_iter()
        .map(str::to_string)
        .collect();
    owners.extend(workspace_owners(WORKSPACE_MCP_KEYS));
    owners
}

/// 解析 `ws/<id>/<key>`，返回工作区名称、根目录和 key。
fn workspace_part(owner: &str) -> Option<(String, PathBuf, String)> {
    let rest = owner.strip_prefix("ws/")?;
    let (id, key) = rest.split_once('/')?;
    let list = WORKSPACES.lock().ok()?;
    let root = list.iter().find(|root| root.id == id)?;
    Some((root.name.clone(), root.path.clone(), key.to_string()))
}

fn owner_label(owner: &str, _kind: &str) -> String {
    if let Some((name, _, key)) = workspace_part(owner) {
        let relative = WORKSPACE_MCP_KEYS
            .iter()
            .find(|(item, _)| *item == key)
            .map(|(_, path)| *path)
            .unwrap_or("");
        return format!("{name} · {relative}");
    }
    cli_catalog::label(owner).unwrap_or(owner).to_string()
}

fn owner_scope(owner: &str) -> &'static str {
    if owner.starts_with("ws/") {
        "workspace"
    } else {
        "global"
    }
}

pub fn sources() -> Vec<ResourceSource> {
    let mut output = Vec::new();
    for (kind, owners) in [("skill", skill_owners()), ("mcp", mcp_owners())] {
        for owner in owners {
            let path = if kind == "skill" {
                skill_root(&owner)
            } else {
                mcp_path(&owner)
            };
            let Some(path) = path else { continue };
            output.push(ResourceSource {
                kind,
                label: owner_label(&owner, kind),
                scope: owner_scope(&owner),
                exists: path.exists(),
                path: path.to_string_lossy().to_string(),
                owner,
            });
        }
    }
    output
}

pub fn scan() -> Vec<GlobalResource> {
    if let Some((_, resources)) = SCAN_CACHE
        .lock()
        .ok()
        .and_then(|cache| cache.clone())
        .filter(|(at, _)| at.elapsed() < SCAN_CACHE_TTL)
    {
        return resources;
    }
    let generation = SCAN_GENERATION.load(Ordering::Acquire);
    let resources = scan_uncached();
    if let Ok(mut cache) = SCAN_CACHE.lock() {
        // 扫描期间有写操作时这份结果可能已过期，不放进缓存
        if SCAN_GENERATION.load(Ordering::Acquire) == generation {
            *cache = Some((Instant::now(), resources.clone()));
        }
    }
    resources
}

fn find_resource(resource_id: &str) -> Option<GlobalResource> {
    scan()
        .into_iter()
        .find(|resource| resource.id == resource_id)
}

fn scan_uncached() -> Vec<GlobalResource> {
    let mut resources = Vec::new();
    let disabled = read_skill_state();
    for owner in skill_owners() {
        scan_skills(&owner, &disabled, &mut resources);
    }
    for owner in mcp_owners() {
        scan_mcp(&owner, &mut resources);
    }
    if let Ok(db) = crate::extension::open_db() {
        resources.extend(crate::extension::contributed_resources(&db));
    }
    resources.sort_by(|left, right| {
        (&left.kind, &left.owner, &left.name).cmp(&(&right.kind, &right.owner, &right.name))
    });
    resources
}

pub fn transfer(resource_id: &str, target_owner: &str, copy: bool) -> Result<(), String> {
    let known =
        cli_catalog::entry(target_owner).is_some() || workspace_part(target_owner).is_some();
    if !known {
        return Err(tr!("目标工具不受支持"));
    }
    let resource = find_resource(resource_id).ok_or_else(|| tr!("资源不存在，请重新扫描"))?;
    if resource.owner == target_owner {
        return Err(tr!("来源与目标相同"));
    }
    let result = match resource.kind {
        "skill" => transfer_skill(&resource, target_owner, copy),
        "mcp" => transfer_mcp(&resource, target_owner, copy),
        _ => Err(tr!("未知资源类型")),
    };
    invalidate_scan_cache();
    result
}

pub fn selected_mcp_config(resource_ids: &[String]) -> Result<Value, String> {
    let mut servers = Map::new();
    for resource_id in resource_ids {
        let mut parts = resource_id.splitn(3, ':');
        if parts.next() != Some("mcp") {
            continue;
        }
        let owner = parts.next().ok_or_else(|| tr!("MCP 资源 ID 无效"))?;
        let name = parts.next().ok_or_else(|| tr!("MCP 资源 ID 无效"))?;
        // 绑定还在、来源配置里已经没有这项（文件被删、切了分支、工作区换了）时跳过，
        // 不能因为一项失效就让整次运行失败。
        let entry = match read_mcp_entry(owner, name) {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!("[mcp] 跳过 {resource_id}：{error}");
                continue;
            }
        };
        if !mcp_profile_for(owner, name, &entry).enabled {
            continue;
        }
        let prepared = crate::mcp_vars::prepare(name, &entry);
        if !prepared.missing.is_empty() {
            eprintln!(
                "[mcp] 跳过 {name}：缺少输入 {}",
                prepared.missing.join(", ")
            );
            continue;
        }
        servers.insert(name.to_string(), prepared.entry);
    }
    Ok(Value::Object(Map::from_iter([(
        "mcpServers".to_string(),
        Value::Object(servers),
    )])))
}

fn scan_skills(owner: &str, disabled: &HashSet<String>, output: &mut Vec<GlobalResource>) {
    let Some(root) = skill_root(owner) else {
        return;
    };
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join("SKILL.md").is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if let Ok(resource) = skill_resource_with_state(owner, &name, &path, disabled) {
            output.push(resource);
        }
    }
}

fn scan_mcp(owner: &str, output: &mut Vec<GlobalResource>) {
    let Some(path) = mcp_path(owner) else {
        return;
    };
    let entries = mcp_entries(owner, &path);
    for (name, entry) in entries {
        let profile = mcp_profile_for(owner, &name, &entry);
        let config_status = if profile.config_status != "ready" {
            profile.config_status
        } else if entry.get("oauth").is_some() && !crate::mcp_oauth::has_token(&name) {
            "needs_auth".to_string()
        } else if missing_inputs(&name, &entry).is_empty() {
            "ready".to_string()
        } else {
            "needs_input".to_string()
        };
        output.push(GlobalResource {
            scope: owner_scope(owner),
            source_label: owner_label(owner, "mcp"),
            id: format!("mcp:{owner}:{name}"),
            kind: "mcp",
            owner: owner.to_string(),
            name: name.clone(),
            description: profile.summary.clone(),
            source_path: display_path(&path),
            enabled: profile.enabled,
            updated_at: modified_at(&path),
            transport: profile.transport,
            summary: profile.summary,
            needs_auth: profile.needs_auth,
            config_status,
        });
    }
}

struct McpProfile {
    transport: String,
    summary: String,
    needs_auth: bool,
    enabled: bool,
    config_status: String,
}

fn missing_inputs(name: &str, entry: &Value) -> Vec<String> {
    let stored = crate::mcp_vars::stored_inputs(name);
    crate::mcp_vars::referenced_inputs(entry)
        .into_iter()
        .filter(|id| !stored.contains_key(id))
        .collect()
}

/// 部分编辑器的 mcp.json 用 `servers`，其余工具用 `mcpServers`。
fn servers_key(owner: &str) -> &'static str {
    let vscode =
        owner == "vscode" || workspace_part(owner).is_some_and(|(_, _, key)| key == "vscode");
    if vscode {
        "servers"
    } else {
        "mcpServers"
    }
}

/// Codex / Grok / TRAE CLI 2：TOML 里 `mcp_servers` 表。
fn uses_toml_mcp_servers_map(owner: &str) -> bool {
    matches!(owner, "codex" | "grok" | "traecli")
}

/// Reasonix：全局 `config.toml` 里 `[[plugins]]`。
fn uses_toml_plugins_array(owner: &str) -> bool {
    owner == "reasonix"
}

/// OpenCode / CodeArts / DevEco / OpenClaw：配置嵌在 `mcp` / `mcp.servers`。
fn uses_nested_mcp_object(owner: &str) -> bool {
    matches!(owner, "opencode" | "codearts" | "deveco" | "openclaw")
}

fn mcp_entries(owner: &str, path: &Path) -> Vec<(String, Value)> {
    if uses_toml_mcp_servers_map(owner) || owner == "zeroclaw" || uses_toml_plugins_array(owner) {
        return mcp_entries_from_toml(owner, path);
    }
    let value = match crate::mcp_launch::original_project_mcp(path) {
        Some(original) => parse_json_text(&original),
        None => read_json(path),
    };
    value
        .map(|value| json_mcp_server_map(&value, owner))
        .unwrap_or_default()
}

fn mcp_entries_from_toml(owner: &str, path: &Path) -> Vec<(String, Value)> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(table) = content.parse::<toml::Table>() else {
        return Vec::new();
    };
    if uses_toml_mcp_servers_map(owner) {
        return toml_table_to_entries(table.get("mcp_servers").and_then(toml::Value::as_table));
    }
    if uses_toml_plugins_array(owner) {
        return table
            .get("plugins")
            .and_then(toml::Value::as_array)
            .map(|array| {
                array
                    .iter()
                    .filter_map(|item| {
                        let plugin = item.as_table()?;
                        let name = plugin.get("name")?.as_str()?.to_string();
                        serde_json::to_value(item).ok().map(|entry| (name, entry))
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
    // ZeroClaw：`[mcp.servers.name]` 或 `[[mcp.servers]]` + name 字段
    let Some(mcp) = table.get("mcp").and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    let Some(servers) = mcp.get("servers") else {
        return Vec::new();
    };
    if let Some(map) = servers.as_table() {
        return toml_table_to_entries(Some(map));
    }
    if let Some(array) = servers.as_array() {
        return array
            .iter()
            .filter_map(|item| {
                let table = item.as_table()?;
                let name = table.get("name")?.as_str()?.to_string();
                serde_json::to_value(item).ok().map(|entry| (name, entry))
            })
            .collect();
    }
    Vec::new()
}

fn toml_table_to_entries(table: Option<&toml::Table>) -> Vec<(String, Value)> {
    table
        .map(|table| {
            table
                .iter()
                .filter_map(|(name, value)| {
                    serde_json::to_value(value)
                        .ok()
                        .map(|entry| (name.clone(), entry))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 从 JSON 根取出服务器表：`mcpServers` / `servers` / `mcp.servers` / 扁平 `mcp`。
fn json_mcp_server_map(value: &Value, owner: &str) -> Vec<(String, Value)> {
    if let Some(servers) = value.get(servers_key(owner)).and_then(Value::as_object) {
        return servers
            .iter()
            .map(|(name, entry)| (name.clone(), entry.clone()))
            .collect();
    }
    if let Some(mcp) = value.get("mcp") {
        if let Some(servers) = mcp.get("servers").and_then(Value::as_object) {
            return servers
                .iter()
                .map(|(name, entry)| (name.clone(), entry.clone()))
                .collect();
        }
        // QwenPaw：`mcp.clients`
        if let Some(clients) = mcp.get("clients").and_then(Value::as_object) {
            return clients
                .iter()
                .map(|(name, entry)| (name.clone(), entry.clone()))
                .collect();
        }
        if let Some(servers) = mcp.as_object() {
            return servers
                .iter()
                .filter(|(key, entry)| *key != "servers" && *key != "clients" && entry.is_object())
                .map(|(name, entry)| (name.clone(), entry.clone()))
                .collect();
        }
    }
    // Antigravity 等可能直接把服务器写在根上
    if owner == "antigravity" {
        if let Some(root) = value.as_object() {
            let entries: Vec<_> = root
                .iter()
                .filter(|(key, entry)| {
                    *key != "mcpServers" && *key != "servers" && *key != "mcp" && entry.is_object()
                })
                .map(|(name, entry)| (name.clone(), entry.clone()))
                .collect();
            if !entries.is_empty() {
                return entries;
            }
        }
    }
    Vec::new()
}

/// MCP 配置：stdio 看 command，远程看 url / type，授权看 oauth。
/// 停用：JSON 用 `disabled: true`，Codex 用 `enabled = false`。
/// Cursor 全局启停在 state.vscdb，见 `mcp_profile_for`。
fn mcp_profile(entry: &Value) -> McpProfile {
    let disabled = entry_config_disabled(entry);
    let url = entry
        .get("url")
        .or_else(|| entry.get("serverUrl"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let (command, command_args) = mcp_command_parts(entry);
    let type_name = entry.get("type").and_then(Value::as_str).unwrap_or("");
    let http =
        !url.is_empty() || matches!(type_name, "http" | "sse" | "streamable-http" | "remote");
    let transport = if type_name == "sse" {
        "sse"
    } else if http {
        "http"
    } else {
        "stdio"
    };
    let args = entry
        .get("args")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|arg| !looks_secret(arg))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|text| !text.is_empty())
        .unwrap_or(command_args);
    let summary = if http {
        url.to_string()
    } else if args.is_empty() {
        command.clone()
    } else {
        format!("{command} {args}")
    };
    let needs_auth = entry.get("oauth").is_some() || entry.get("authentication").is_some();
    let incomplete = if http {
        url.is_empty()
    } else {
        command.is_empty()
    };
    let config_status = if disabled {
        "disabled"
    } else if incomplete {
        "incomplete"
    } else {
        "ready"
    };
    McpProfile {
        transport: transport.to_string(),
        summary,
        needs_auth,
        enabled: !disabled,
        config_status: config_status.to_string(),
    }
}

fn entry_config_disabled(entry: &Value) -> bool {
    entry.get("disabled").and_then(Value::as_bool) == Some(true)
        || entry.get("enabled").and_then(Value::as_bool) == Some(false)
}

fn entry_incomplete(entry: &Value) -> bool {
    let url = entry
        .get("url")
        .or_else(|| entry.get("serverUrl"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let (command, _) = mcp_command_parts(entry);
    let type_name = entry.get("type").and_then(Value::as_str).unwrap_or("");
    let http =
        !url.is_empty() || matches!(type_name, "http" | "sse" | "streamable-http" | "remote");
    if http {
        url.is_empty()
    } else {
        command.is_empty()
    }
}

/// Cursor 的启用状态读 `cursor/disabledGlobalMcpServers`；其它来源看配置文件字段。
fn mcp_profile_for(owner: &str, name: &str, entry: &Value) -> McpProfile {
    let mut profile = mcp_profile(entry);
    if owner != "cursor" {
        return profile;
    }
    let Some(home_dir) = home() else {
        return profile;
    };
    let disabled = crate::cursor_mcp_state::is_user_server_disabled(&home_dir, name);
    profile.enabled = !disabled;
    if disabled {
        profile.config_status = "disabled".to_string();
    } else if profile.config_status == "disabled" {
        // mcp.json 里的 disabled 对 Cursor UI 无效，恢复为 incomplete/ready
        profile.config_status = if entry_incomplete(entry) {
            "incomplete".to_string()
        } else {
            "ready".to_string()
        };
    }
    profile
}

fn looks_secret(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "api_key",
        "apikey",
        "authorization",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

/// OpenCode / CodeArts 等把 command 写成字符串数组：`["npx", "-y", "pkg"]`。
fn mcp_command_parts(entry: &Value) -> (String, String) {
    if let Some(command) = entry.get("command").and_then(Value::as_str) {
        return (command.to_string(), String::new());
    }
    let Some(items) = entry.get("command").and_then(Value::as_array) else {
        return (String::new(), String::new());
    };
    let parts: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
    let Some((first, rest)) = parts.split_first() else {
        return (String::new(), String::new());
    };
    (
        (*first).to_string(),
        rest.iter()
            .copied()
            .filter(|arg| !looks_secret(arg))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

pub fn create_skill(
    owner: &str,
    name: &str,
    description: &str,
    body: &str,
) -> Result<GlobalResource, String> {
    let root = ensure_skill_root(owner)?;
    let folder = unique_skill_folder(&root, &skill_folder_name(name)?)?;
    let target = root.join(&folder);
    fs::create_dir_all(&target).map_err(|error| error.to_string())?;
    let description = description.trim();
    let body = body.trim();
    let markdown = format!(
        "---\nname: {folder}\ndescription: {description}\n---\n\n# {name}\n\n{body}\n",
        name = name.trim(),
        description = if description.is_empty() {
            tr!("用户创建的 Skill。")
        } else {
            yaml_single_line(description)
        },
        body = if body.is_empty() {
            tr!("在这里写具体步骤。")
        } else {
            body.to_string()
        },
    );
    fs::write(target.join("SKILL.md"), markdown).map_err(|error| error.to_string())?;
    skill_resource_at(owner, &folder, &target)
}

/// 把完整的 SKILL.md 内容（例如 AI 生成的）写进新 Skill，名称取 frontmatter 的 name。
pub fn create_skill_from_markdown(
    owner: &str,
    fallback_name: &str,
    markdown: &str,
) -> Result<GlobalResource, String> {
    let root = ensure_skill_root(owner)?;
    let name = parse_skill_name(markdown).unwrap_or_else(|| fallback_name.to_string());
    let folder = unique_skill_folder(&root, &skill_folder_name(&name)?)?;
    let target = root.join(&folder);
    fs::create_dir_all(&target).map_err(|error| error.to_string())?;
    let content = if markdown.trim_start().starts_with("---") {
        markdown.trim().to_string()
    } else {
        format!(
            "---\nname: {folder}\ndescription: {}\n---\n\n{}",
            yaml_single_line(fallback_name),
            markdown.trim()
        )
    };
    fs::write(target.join("SKILL.md"), format!("{content}\n"))
        .map_err(|error| error.to_string())?;
    skill_resource_at(owner, &folder, &target)
}

pub fn delete_skill(resource_id: &str) -> Result<(), String> {
    let path = skill_directory(resource_id)?;
    trash::delete(&path).map_err(|error| tr!("移到回收站失败：{error}", error = error))?;
    invalidate_scan_cache();
    let mut state = read_skill_state();
    state.remove(resource_id);
    write_skill_state(&state)
}

pub fn set_skill_enabled(resource_id: &str, enabled: bool) -> Result<(), String> {
    skill_directory(resource_id)?;
    let mut state = read_skill_state();
    if enabled {
        state.remove(resource_id);
    } else {
        state.insert(resource_id.to_string());
    }
    write_skill_state(&state)
}

pub fn skill_enabled(resource_id: &str) -> bool {
    !read_skill_state().contains(resource_id)
}

/// 停用的 Skill 记在 `~/.multara/skill-state.json`，不改动各工具自己的目录。
fn read_skill_state() -> HashSet<String> {
    home()
        .map(|home| home.join(".multara/skill-state.json"))
        .and_then(|path| read_json(&path))
        .and_then(|value| value.get("disabled").and_then(Value::as_array).cloned())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn write_skill_state(state: &HashSet<String>) -> Result<(), String> {
    let path = home()
        .ok_or_else(|| tr!("无法定位用户目录"))?
        .join(".multara/skill-state.json");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut disabled: Vec<&String> = state.iter().collect();
    disabled.sort();
    atomic_write(
        &path,
        &serde_json::to_string_pretty(&serde_json::json!({ "disabled": disabled }))
            .map_err(|error| error.to_string())?,
    )
}

/// 找出可以转换成 Skill 的提示文件：工作区 `.github/prompts` 和 VS Code 用户目录的 prompts。
pub fn prompt_files() -> Vec<PromptFile> {
    let mut folders: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(list) = WORKSPACES.lock() {
        for root in list.iter() {
            folders.push((
                format!("{} · .github/prompts", root.name),
                root.path.join(".github/prompts"),
            ));
        }
    }
    if let Some(user) = vscode_user_dir() {
        folders.push(("VS Code".to_string(), user.join("prompts")));
    }
    let mut output = Vec::new();
    for (label, folder) in folders {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();
            let Some(name) = file_name.strip_suffix(".prompt.md") else {
                continue;
            };
            let content = fs::read_to_string(&path).unwrap_or_default();
            output.push(PromptFile {
                path: path.to_string_lossy().to_string(),
                name: name.to_string(),
                description: parse_skill_description(&content).unwrap_or_default(),
                source_label: label.clone(),
            });
        }
    }
    output.sort_by(|left, right| left.name.cmp(&right.name));
    output
}

pub fn convert_prompt_to_skill(prompt_path: &str, owner: &str) -> Result<GlobalResource, String> {
    let path = Path::new(prompt_path);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let name = file_name
        .strip_suffix(".prompt.md")
        .ok_or_else(|| tr!("只能转换 .prompt.md 文件"))?;
    let content = fs::read_to_string(path)
        .map_err(|error| tr!("读取提示文件失败：{error}", error = error))?;
    let description = parse_skill_description(&content)
        .unwrap_or_else(|| tr!("由提示文件 {name} 转换", name = name));
    let body = strip_frontmatter(&content);
    let root = ensure_skill_root(owner)?;
    let folder = unique_skill_folder(&root, &skill_folder_name(name)?)?;
    let target = root.join(&folder);
    fs::create_dir_all(&target).map_err(|error| error.to_string())?;
    let markdown = format!(
        "---\nname: {folder}\ndescription: {}\n---\n\n{}\n",
        yaml_single_line(&description),
        body.trim()
    );
    fs::write(target.join("SKILL.md"), markdown).map_err(|error| error.to_string())?;
    skill_resource_at(owner, &folder, &target)
}

fn strip_frontmatter(content: &str) -> String {
    if !content.trim_start().starts_with("---") {
        return content.to_string();
    }
    let mut lines = content.trim_start().lines();
    lines.next();
    let mut closed = false;
    let mut body = Vec::new();
    for line in lines {
        if !closed {
            closed = line.trim() == "---";
            continue;
        }
        body.push(line);
    }
    body.join("\n")
}

pub fn import_skill_from_folder(path: &str, owner: &str) -> Result<GlobalResource, String> {
    let source = find_skill_dir(Path::new(path), None)?;
    install_skill_dir(&source, owner)
}

pub fn import_skill_from_url(
    url: &str,
    git_command: &str,
    owner: &str,
) -> Result<GlobalResource, String> {
    let source = parse_skill_source_url(url)?;
    let tmp = tempfile::tempdir().map_err(|error| error.to_string())?;
    clone_github(
        git_command,
        &source.owner,
        &source.repo,
        &source.branch,
        tmp.path(),
    )?;
    let skill_dir = find_skill_dir(tmp.path(), source.subdir.as_deref())?;
    install_skill_dir(&skill_dir, owner)
}

#[derive(Debug, PartialEq, Eq)]
pub struct SkillSourceUrl {
    pub owner: String,
    pub repo: String,
    pub branch: String,
    pub subdir: Option<String>,
}

pub fn parse_skill_source_url(raw: &str) -> Result<SkillSourceUrl, String> {
    let (host, parts) = host_and_path(raw)?;
    if matches!(host.as_str(), "skills.sh" | "www.skills.sh") {
        if parts.len() < 3 {
            return Err(tr!("Skills.sh 地址应为 skills.sh/{owner}/{repo}/{skill}"));
        }
        return Ok(SkillSourceUrl {
            owner: parts[0].clone(),
            repo: parts[1].clone(),
            branch: "main".into(),
            subdir: Some(parts[2].clone()),
        });
    }
    if matches!(host.as_str(), "github.com" | "www.github.com") {
        if parts.len() < 2 {
            return Err(tr!("GitHub 地址应为 github.com/{owner}/{repo}"));
        }
        let owner = parts[0].clone();
        let repo = parts[1].trim_end_matches(".git").to_string();
        if parts
            .get(2)
            .is_some_and(|item| item == "tree" || item == "blob")
            && parts.len() >= 4
        {
            return Ok(SkillSourceUrl {
                owner,
                repo,
                branch: parts[3].clone(),
                subdir: skill_subdir_from_segments(&parts[4..]),
            });
        }
        return Ok(SkillSourceUrl {
            owner,
            repo,
            branch: "main".into(),
            subdir: None,
        });
    }
    Err(tr!("目前支持 GitHub 和 Skills.sh 地址，例如 github.com/anthropics/skills 或 skills.sh/owner/repo/skill"))
}

fn host_and_path(raw: &str) -> Result<(String, Vec<String>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(tr!("Skill 地址无效"));
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let mut parts = rest.split('/');
    let host = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    if host.is_empty() {
        return Err(tr!("Skill 地址无效"));
    }
    Ok((
        host,
        parts
            .filter(|part| !part.is_empty())
            .map(percent_decode)
            .collect(),
    ))
}

fn skill_subdir_from_segments(parts: &[String]) -> Option<String> {
    if parts.is_empty() {
        return None;
    }
    let mut segments = parts.to_vec();
    if segments
        .last()
        .is_some_and(|item| item.eq_ignore_ascii_case("SKILL.md"))
    {
        segments.pop();
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}

pub(crate) fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let hex = |index: usize| {
        bytes
            .get(index)
            .and_then(|byte| (*byte as char).to_digit(16))
    };
    let mut index = 0;
    while index < bytes.len() {
        if let (b'%', Some(high), Some(low)) = (bytes[index], hex(index + 1), hex(index + 2)) {
            out.push((high * 16 + low) as u8);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_string())
}

fn yaml_single_line(value: &str) -> String {
    value.replace('\n', " ").replace(':', "：")
}

fn skill_folder_name(name: &str) -> Result<String, String> {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || !ch.is_ascii() {
            out.push(ch);
        } else if ch.is_whitespace() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        return Err(tr!("Skill 名称无效"));
    }
    Ok(out)
}

fn ensure_skill_root(owner: &str) -> Result<PathBuf, String> {
    let root = skill_root(owner).ok_or_else(|| tr!("这个来源不支持 Skills"))?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    Ok(root)
}

pub(crate) fn unique_skill_folder(root: &Path, name: &str) -> Result<String, String> {
    if !root.join(name).exists() {
        return Ok(name.to_string());
    }
    for index in 2..100 {
        let candidate = format!("{name}-{index}");
        if !root.join(&candidate).exists() {
            return Ok(candidate);
        }
    }
    Err(tr!("同名 Skill 太多，请换一个名称"))
}

fn install_skill_dir(source: &Path, owner: &str) -> Result<GlobalResource, String> {
    if !source.join("SKILL.md").is_file() {
        return Err(tr!("所选目录没有 SKILL.md"));
    }
    let fallback = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("skill");
    let parsed = parse_skill_name(&fs::read_to_string(source.join("SKILL.md")).unwrap_or_default());
    let root = ensure_skill_root(owner)?;
    let folder = unique_skill_folder(
        &root,
        &skill_folder_name(parsed.as_deref().unwrap_or(fallback))?,
    )?;
    let target = root.join(&folder);
    copy_directory(source, &target)?;
    skill_resource_at(owner, &folder, &target)
}

/// 新建 / 导入后返回资源，顺带让扫描缓存失效。
fn skill_resource_at(owner: &str, name: &str, path: &Path) -> Result<GlobalResource, String> {
    invalidate_scan_cache();
    skill_resource_with_state(owner, name, path, &read_skill_state())
}

fn skill_resource_with_state(
    owner: &str,
    name: &str,
    path: &Path,
    disabled: &HashSet<String>,
) -> Result<GlobalResource, String> {
    let id = format!("skill:{owner}:{name}");
    Ok(GlobalResource {
        enabled: !disabled.contains(&id),
        id,
        kind: "skill",
        owner: owner.to_string(),
        scope: owner_scope(owner),
        source_label: owner_label(owner, "skill"),
        name: name.to_string(),
        description: skill_description(&path.join("SKILL.md")),
        source_path: display_path(path),
        updated_at: modified_at(&path.join("SKILL.md")),
        transport: String::new(),
        summary: String::new(),
        needs_auth: false,
        config_status: String::new(),
    })
}

fn parse_skill_name(content: &str) -> Option<String> {
    let mut lines = content.lines();
    if !content.trim_start().starts_with("---") {
        return None;
    }
    lines.find(|line| line.trim() == "---");
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.trim().strip_prefix("name:") {
            let text = value.trim().trim_matches(['"', '\'']);
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }
    None
}

/// `preferred` 来自 URL 片段，必须是不含 `..`、绝对路径或空分量的相对路径；
/// 解析出的目录（含符号链接）也必须仍在 `root` 之内。
fn find_skill_dir(root: &Path, preferred: Option<&str>) -> Result<PathBuf, String> {
    if preferred.is_some_and(|name| !is_plain_relative(name)) {
        return Err(tr!("Skill 路径无效"));
    }
    let found = locate_skill_dir(root, preferred)?;
    let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
    let canonical = found.canonicalize().map_err(|error| error.to_string())?;
    if !canonical.starts_with(&canonical_root) {
        return Err(tr!("Skill 路径超出了所选目录"));
    }
    Ok(found)
}

fn is_plain_relative(name: &str) -> bool {
    !name.is_empty()
        && name.split(['/', '\\']).all(|part| !part.is_empty())
        && Path::new(name)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn locate_skill_dir(root: &Path, preferred: Option<&str>) -> Result<PathBuf, String> {
    if let Some(name) = preferred {
        for candidate in [
            root.join(name),
            root.join("skills").join(name),
            root.join(".claude").join("skills").join(name),
        ] {
            if candidate.join("SKILL.md").is_file() {
                return Ok(candidate);
            }
        }
    }
    if root.join("SKILL.md").is_file() {
        return Ok(root.to_path_buf());
    }
    let mut found = Vec::new();
    collect_skill_dirs(root, 0, &mut found)?;
    if let Some(name) = preferred {
        if let Some(match_dir) = found.iter().find(|path| {
            path.file_name()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value == name)
        }) {
            return Ok(match_dir.clone());
        }
    }
    if found.len() == 1 {
        return Ok(found.remove(0));
    }
    if found.is_empty() {
        return Err(tr!("没有找到 SKILL.md，确认这是一个 Agent Skill 目录"));
    }
    Err(tr!(
        "仓库里有多个 Skill，请把地址指到具体目录，例如 .../tree/main/pdf"
    ))
}

fn collect_skill_dirs(
    directory: &Path,
    depth: usize,
    output: &mut Vec<PathBuf>,
) -> Result<(), String> {
    if depth > 3 {
        return Ok(());
    }
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if path.file_name().is_some_and(|name| name == ".git") {
            continue;
        }
        if path.join("SKILL.md").is_file() {
            output.push(path);
        } else {
            collect_skill_dirs(&path, depth + 1, output)?;
        }
    }
    Ok(())
}

fn clone_github(
    git: &str,
    owner: &str,
    repo: &str,
    branch: &str,
    dest: &Path,
) -> Result<(), String> {
    let url = format!("https://github.com/{owner}/{repo}.git");
    let dest_text = dest.to_string_lossy().to_string();
    let mut args = vec![
        "clone", "--depth", "1", "--branch", branch, "--", &url, &dest_text,
    ];
    let first = crate::git::run_with_timeout(git, &dest_text, &args, GIT_CLONE_TIMEOUT, true);
    if first.is_ok() || (branch != "main" && branch != "master") {
        return first.map_err(|error| tr!("克隆 GitHub 仓库失败：{error}", error = error));
    }
    let _ = fs::remove_dir_all(dest);
    fs::create_dir_all(dest).map_err(|error| error.to_string())?;
    args.retain(|item| *item != "--branch" && *item != branch);
    crate::git::run_with_timeout(git, &dest_text, &args, GIT_CLONE_TIMEOUT, true)
        .map_err(|error| tr!("克隆 GitHub 仓库失败：{error}", error = error))
}

fn transfer_skill(resource: &GlobalResource, target_owner: &str, copy: bool) -> Result<(), String> {
    let root = skill_root(target_owner).ok_or_else(|| tr!("目标不支持 Skills"))?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let target = root.join(&resource.name);
    if target.exists() {
        return Err(tr!("目标已存在同名 Skill：{name}", name = resource.name));
    }
    let temporary = root.join(format!(".{}.multara-import", resource.name));
    if temporary.exists() {
        fs::remove_dir_all(&temporary).map_err(|error| error.to_string())?;
    }
    copy_directory(Path::new(&resource.source_path), &temporary)?;
    fs::rename(&temporary, &target).map_err(|error| {
        let _ = fs::remove_dir_all(&temporary);
        tr!("写入目标 Skill 失败：{error}", error = error)
    })?;
    if !copy {
        fs::remove_dir_all(&resource.source_path).map_err(|error| {
            let _ = fs::remove_dir_all(&target);
            tr!("移动后清理来源失败，已回滚目标：{error}", error = error)
        })?;
    }
    Ok(())
}

fn transfer_mcp(resource: &GlobalResource, target_owner: &str, copy: bool) -> Result<(), String> {
    let entry = read_mcp_entry(&resource.owner, &resource.name)?;
    write_mcp_entry(target_owner, &resource.name, entry)?;
    if !copy {
        if let Err(error) = remove_mcp_entry(&resource.owner, &resource.name) {
            let _ = remove_mcp_entry(target_owner, &resource.name);
            return Err(tr!("清理来源 MCP 失败，已回滚目标：{error}", error = error));
        }
    }
    Ok(())
}

pub(crate) fn read_mcp_entry(owner: &str, name: &str) -> Result<Value, String> {
    if owner == "extension" {
        let (ext_id, server) = name
            .split_once('/')
            .ok_or_else(|| tr!("MCP 资源 ID 无效"))?;
        let db = crate::extension::open_db()?;
        return crate::extension::mcp_launch_entry(&db, ext_id, server);
    }
    let path = mcp_path(owner).ok_or_else(|| tr!("来源不支持 MCP"))?;
    mcp_entries(owner, &path)
        .into_iter()
        .find(|(existing, _)| existing == name)
        .map(|(_, entry)| entry)
        .ok_or_else(|| tr!("MCP 配置不存在"))
}

/// 读出某个来源的全部服务器交给 `change` 修改，再原子写回。Codex 是 TOML，其余是 JSON。
/// 配置文件存在但解析失败时直接报错，不能当成空文件覆盖掉用户的其它配置。
/// CLI 会在后台改写自己的配置（如 `~/.claude.json`），写回前再读一次，变了就基于新内容重做。
fn update_servers(
    owner: &str,
    mut change: impl FnMut(&mut Map<String, Value>) -> Result<(), String>,
) -> Result<(), String> {
    let path = mcp_path(owner).ok_or_else(|| tr!("这个来源不支持 MCP"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    for _ in 0..UPDATE_SERVERS_ATTEMPTS {
        let original = read_existing(&path)?;
        let output = apply_servers_change(owner, &path, original.as_deref(), &mut change)?;
        if read_existing(&path)? == original {
            return atomic_write(&path, &output);
        }
    }
    Err(tr!("配置文件正在被其它程序修改，请稍后再试"))
}

fn read_existing(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn apply_servers_change(
    owner: &str,
    path: &Path,
    original: Option<&str>,
    change: &mut impl FnMut(&mut Map<String, Value>) -> Result<(), String>,
) -> Result<String, String> {
    if uses_toml_mcp_servers_map(owner) {
        let mut table = original
            .map(|text| {
                text.parse::<toml::Table>()
                    .map_err(|error| tr!("配置不是有效的 TOML：{error}", error = error))
            })
            .transpose()?
            .unwrap_or_default();
        let mut servers = match table.get("mcp_servers") {
            Some(value) => serde_json::to_value(value)
                .map_err(|error| error.to_string())?
                .as_object()
                .cloned()
                .ok_or_else(|| tr!("mcp_servers 配置格式无效"))?,
            None => Map::new(),
        };
        change(&mut servers)?;
        table.insert(
            "mcp_servers".to_string(),
            toml::Value::try_from(Value::Object(servers)).map_err(|error| error.to_string())?,
        );
        return toml::to_string_pretty(&table).map_err(|error| error.to_string());
    }
    let mut root = original
        .map(|text| {
            parse_json_text(text).ok_or_else(|| {
                tr!(
                    "{path} 不是有效的 JSON，请先修好再保存",
                    path = path.display()
                )
            })
        })
        .transpose()?
        .unwrap_or_else(|| Value::Object(Map::new()));
    let servers = json_mcp_servers_mut(&mut root, owner)?;
    change(servers)?;
    serde_json::to_string_pretty(&root).map_err(|error| error.to_string())
}

fn json_mcp_servers_mut<'a>(
    root: &'a mut Value,
    owner: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    let object = root
        .as_object_mut()
        .ok_or_else(|| tr!("MCP 配置不是 JSON 对象"))?;
    if !uses_nested_mcp_object(owner) {
        return object
            .entry(servers_key(owner).to_string())
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| tr!("MCP 服务器列表格式无效"));
    }
    let mcp = object
        .entry("mcp".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| tr!("mcp 配置格式无效"))?;
    // 已有扁平 mcp 服务时继续写扁平；否则写 mcp.servers
    let has_flat = mcp
        .iter()
        .any(|(key, value)| key != "servers" && value.is_object());
    if has_flat {
        return Ok(mcp);
    }
    mcp.entry("servers".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| tr!("mcp.servers 配置格式无效"))
}

fn write_mcp_entry(owner: &str, name: &str, entry: Value) -> Result<(), String> {
    match put_mcp_entry(owner, name, entry, "skip")? {
        McpPut::Wrote(_) => Ok(()),
        McpPut::Exists => Err(tr!("目标已存在同名 MCP：{name}", name = name)),
    }
}

pub(crate) enum McpPut {
    Wrote(String),
    Exists,
}

/// `conflict`：`skip` 遇同名不写，`overwrite` 替换，`rename` 写成 `name-2`。
pub(crate) fn put_mcp_entry(
    owner: &str,
    name: &str,
    entry: Value,
    conflict: &str,
) -> Result<McpPut, String> {
    let mut written = None;
    let mut exists = false;
    update_servers(owner, |servers| {
        if servers.contains_key(name) {
            match conflict {
                "skip" => {
                    exists = true;
                    return Ok(());
                }
                "overwrite" => {
                    servers.insert(name.to_string(), entry.clone());
                    written = Some(name.to_string());
                    return Ok(());
                }
                "rename" => {
                    let key = unique_skill_folder_key(servers.keys().map(String::as_str), name)?;
                    servers.insert(key.clone(), entry.clone());
                    written = Some(key);
                    return Ok(());
                }
                _ => return Err(tr!("同名处理方式无效")),
            }
        }
        servers.insert(name.to_string(), entry.clone());
        written = Some(name.to_string());
        Ok(())
    })?;
    if exists {
        return Ok(McpPut::Exists);
    }
    Ok(McpPut::Wrote(written.unwrap_or_else(|| name.to_string())))
}

fn unique_skill_folder_key<'a>(
    existing: impl Iterator<Item = &'a str>,
    name: &str,
) -> Result<String, String> {
    let taken: HashSet<&str> = existing.collect();
    if !taken.contains(name) {
        return Ok(name.to_string());
    }
    for index in 2..100 {
        let candidate = format!("{name}-{index}");
        if !taken.contains(candidate.as_str()) {
            return Ok(candidate);
        }
    }
    Err(tr!("同名 MCP 太多，请换一个名称"))
}

fn remove_mcp_entry(owner: &str, name: &str) -> Result<(), String> {
    update_servers(owner, |servers| {
        servers
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| tr!("MCP 不存在"))
    })
}

/// 表单管理的字段。保存时只替换这些，其余字段（timeout、自定义扩展等）原样保留。
const MANAGED_MCP_KEYS: &[&str] = &[
    "type",
    "url",
    "serverUrl",
    "headers",
    "http_headers",
    "oauth",
    "command",
    "args",
    "env",
    "cwd",
    "envFile",
    "disabled",
    "enabled",
];

fn input_owner(owner: Option<&str>) -> String {
    owner
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("multara")
        .to_string()
}

pub fn save_mcp(input: McpInput) -> Result<(), String> {
    let owner = input_owner(input.owner.as_deref());
    let name = input.name.trim().to_string();
    if name.is_empty() || name.contains(':') {
        return Err(tr!("MCP 名称不能为空，也不能包含冒号"));
    }
    let previous = input
        .previous_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let fields = mcp_fields_from_input(&input, &owner)?;
    let codex = owner == "codex";
    update_servers(&owner, |servers| {
        if servers.contains_key(&name) && previous.as_deref() != Some(name.as_str()) {
            return Err(tr!("已存在同名 MCP：{name}", name = name));
        }
        let base = previous
            .as_deref()
            .and_then(|previous| servers.remove(previous));
        let mut entry = base
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        for key in MANAGED_MCP_KEYS {
            entry.remove(*key);
        }
        entry.extend(fields.clone());
        // Cursor 启停写 state.vscdb，不写 mcp.json
        if owner != "cursor" && !input.enabled {
            if codex {
                entry.insert("enabled".to_string(), Value::Bool(false));
            } else {
                entry.insert("disabled".to_string(), Value::Bool(true));
            }
        }
        servers.insert(name.clone(), Value::Object(entry));
        Ok(())
    })?;
    if owner == "cursor" {
        let home_dir = home().ok_or_else(|| tr!("找不到用户目录"))?;
        crate::cursor_mcp_state::set_user_server_enabled(&home_dir, &name, input.enabled)?;
    }
    if let Some(previous) = previous.filter(|previous| *previous != name) {
        crate::mcp_vars::rename_inputs(&previous, &name)?;
        if owner == "cursor" {
            let home_dir = home().ok_or_else(|| tr!("找不到用户目录"))?;
            let _ = crate::cursor_mcp_state::set_user_server_enabled(&home_dir, &previous, true);
        }
    }
    invalidate_scan_cache();
    Ok(())
}

/// 从目录（如 MCP Registry）安装：写入完整配置，不允许覆盖同名服务器。
pub fn install_mcp(owner: &str, name: &str, entry: Value) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.contains(':') {
        return Err(tr!("MCP 名称不能为空，也不能包含冒号"));
    }
    if !entry.is_object() {
        return Err(tr!("MCP 配置必须是对象"));
    }
    write_mcp_entry(&input_owner(Some(owner)), name, entry)
}

pub fn delete_mcp(owner: &str, name: &str) -> Result<(), String> {
    remove_mcp_entry(&input_owner(Some(owner)), name)
}

pub fn authorize_mcp(owner: &str, name: &str) -> Result<(), String> {
    let entry = read_mcp_entry(&input_owner(Some(owner)), name)?;
    let url = entry
        .get("url")
        .or_else(|| entry.get("serverUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| tr!("这个 MCP 没有 HTTP 地址，不能授权"))?;
    crate::mcp_oauth::authorize(name, url)
}

pub fn set_mcp_enabled(owner: &str, name: &str, enabled: bool) -> Result<(), String> {
    let owner = input_owner(Some(owner));
    if owner == "cursor" {
        let home_dir = home().ok_or_else(|| tr!("找不到用户目录"))?;
        // 确认配置里存在该服务器
        let _ = read_mcp_entry(&owner, name)?;
        return crate::cursor_mcp_state::set_user_server_enabled(&home_dir, name, enabled)
            .inspect(|_| invalidate_scan_cache());
    }
    let codex = owner == "codex";
    update_servers(&owner, |servers| {
        let object = servers
            .get_mut(name)
            .and_then(Value::as_object_mut)
            .ok_or_else(|| tr!("MCP 不存在"))?;
        object.remove("disabled");
        object.remove("enabled");
        if !enabled {
            if codex {
                object.insert("enabled".to_string(), Value::Bool(false));
            } else {
                object.insert("disabled".to_string(), Value::Bool(true));
            }
        }
        Ok(())
    })
}

pub fn mcp_form(owner: &str, name: &str) -> Result<McpForm, String> {
    let owner = input_owner(Some(owner));
    let entry = read_mcp_entry(&owner, name)?;
    let profile = mcp_profile_for(&owner, name, &entry);
    let text = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    Ok(McpForm {
        name: name.to_string(),
        owner,
        transport: profile.transport,
        command: text("command"),
        cwd: text("cwd"),
        env_file: text("envFile"),
        args: entry
            .get("args")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        url: entry
            .get("url")
            .or_else(|| entry.get("serverUrl"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        env_text: pairs_text(entry.get("env"), "="),
        headers_text: pairs_text(
            entry.get("headers").or_else(|| entry.get("http_headers")),
            ": ",
        ),
        needs_auth: entry.get("oauth").is_some(),
        enabled: profile.enabled,
    })
}

pub fn mcp_entry_json(owner: &str, name: &str) -> Result<String, String> {
    let entry = read_mcp_entry(&input_owner(Some(owner)), name)?;
    let wrapped = serde_json::json!({ name: entry });
    serde_json::to_string_pretty(&wrapped).map_err(|error| error.to_string())
}

pub fn probe_mcp(owner: &str, name: &str) -> Result<crate::mcp_probe::McpProbe, String> {
    let owner = input_owner(Some(owner));
    let entry = read_mcp_entry(&owner, name)?;
    if !mcp_profile_for(&owner, name, &entry).enabled {
        let mut result = crate::mcp_probe::McpProbe::default();
        result.status = "disabled".into();
        result.error = tr!("已禁用");
        return Ok(result);
    }
    Ok(crate::mcp_probe::probe(name, &entry))
}

/// 供后台缓存队列判断是否还需要探测。
pub fn mcp_is_enabled(owner: &str, name: &str) -> bool {
    let owner = input_owner(Some(owner));
    let Ok(entry) = read_mcp_entry(&owner, name) else {
        return false;
    };
    mcp_profile_for(&owner, name, &entry).enabled
}

pub fn mcp_inputs(owner: &str, name: &str) -> Result<crate::models::McpInputs, String> {
    let entry = read_mcp_entry(&input_owner(Some(owner)), name)?;
    Ok(crate::models::McpInputs {
        ids: crate::mcp_vars::referenced_inputs(&entry),
        values: crate::mcp_vars::stored_inputs(name),
    })
}

fn mcp_fields_from_input(input: &McpInput, owner: &str) -> Result<Map<String, Value>, String> {
    let codex = owner == "codex";
    let mut object = Map::new();
    if matches!(input.transport.as_str(), "http" | "sse") {
        let url = input.url.trim();
        if url.is_empty() {
            return Err(tr!("远程 MCP 需要填写 URL"));
        }
        if codex && input.transport == "sse" {
            return Err(tr!("Codex 不支持旧版 SSE 传输，请改用 HTTP"));
        }
        if !codex {
            object.insert("type".to_string(), Value::String(input.transport.clone()));
        }
        object.insert("url".to_string(), Value::String(url.to_string()));
        let headers = parse_pairs(&input.headers_text, ":")?;
        if !headers.is_empty() {
            let key = if codex { "http_headers" } else { "headers" };
            object.insert(key.to_string(), Value::Object(headers));
        }
        if input.needs_auth && !codex {
            object.insert("oauth".to_string(), Value::Object(Map::new()));
        }
    } else {
        let command = input.command.trim();
        if command.is_empty() {
            return Err(tr!("本地 MCP 需要填写命令"));
        }
        object.insert("command".to_string(), Value::String(command.to_string()));
        let args: Vec<Value> = input
            .args
            .iter()
            .map(|arg| arg.trim())
            .filter(|arg| !arg.is_empty())
            .map(|arg| Value::String(arg.to_string()))
            .collect();
        if !args.is_empty() {
            object.insert("args".to_string(), Value::Array(args));
        }
        let env = parse_pairs(&input.env_text, "=")?;
        if !env.is_empty() {
            object.insert("env".to_string(), Value::Object(env));
        }
        if !input.cwd.trim().is_empty() {
            object.insert(
                "cwd".to_string(),
                Value::String(input.cwd.trim().to_string()),
            );
        }
        if !input.env_file.trim().is_empty() && !codex {
            object.insert(
                "envFile".to_string(),
                Value::String(input.env_file.trim().to_string()),
            );
        }
    }
    Ok(object)
}

fn parse_pairs(text: &str, separator: &str) -> Result<Map<String, Value>, String> {
    let mut pairs = Map::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(separator) else {
            return Err(tr!("无法解析这一行：{line}", line = line));
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(tr!("无法解析这一行：{line}", line = line));
        }
        pairs.insert(key.to_string(), Value::String(value.trim().to_string()));
    }
    Ok(pairs)
}

fn pairs_text(value: Option<&Value>, separator: &str) -> String {
    value
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .filter_map(|(key, item)| {
                    item.as_str().map(|text| format!("{key}{separator}{text}"))
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

pub fn resource_path(resource_id: &str) -> Result<PathBuf, String> {
    let resource = find_resource(resource_id).ok_or_else(|| tr!("资源不存在，请重新扫描"))?;
    let path = PathBuf::from(&resource.source_path);
    Ok(if resource.kind == "skill" {
        path.join("SKILL.md")
    } else {
        path
    })
}

pub fn skill_directory(resource_id: &str) -> Result<PathBuf, String> {
    let resource = find_resource(resource_id)
        .filter(|item| item.kind == "skill")
        .ok_or_else(|| tr!("技能不存在，请重新扫描"))?;
    let path = PathBuf::from(&resource.source_path);
    if !path.is_dir() {
        return Err(tr!("技能目录不存在"));
    }
    Ok(path)
}

/// 把路径组件按本机分隔符重拼，避免 UI 出现 `C:\Users\...\.agents/skills\...` 这种混用。
fn display_path(path: &Path) -> String {
    path.components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

fn modified_at(path: &Path) -> String {
    let Ok(metadata) = fs::metadata(path) else {
        return String::new();
    };
    let Ok(modified) = metadata.modified() else {
        return String::new();
    };
    let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH) else {
        return String::new();
    };
    chrono::DateTime::from_timestamp(duration.as_secs() as i64, duration.subsec_nanos())
        .map(|value| value.to_rfc3339())
        .unwrap_or_default()
}

pub(crate) fn skill_root(owner: &str) -> Option<PathBuf> {
    if owner.starts_with("ws/") {
        return None;
    }
    cli_catalog::skill_root(&home()?, owner)
}

fn mcp_path(owner: &str) -> Option<PathBuf> {
    if let Some((_, root, key)) = workspace_part(owner) {
        let relative = WORKSPACE_MCP_KEYS.iter().find(|(item, _)| *item == key)?.1;
        return Some(root.join(relative));
    }
    cli_catalog::mcp_path(&home()?, owner)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn vscode_user_dir() -> Option<PathBuf> {
    cli_catalog::mcp_path(&home()?, "vscode").and_then(|path| path.parent().map(Path::to_path_buf))
}

fn skill_description(path: &Path) -> String {
    let content = fs::read_to_string(path).unwrap_or_default();
    parse_skill_description(&content).unwrap_or_else(|| tr!("全局 Skill"))
}

/// 从 SKILL.md 的 frontmatter 里取 description。
/// 支持单行写法和 YAML 块标量：`>` / `>-` 折叠成一行，`|` / `|-` 保留换行。
pub(crate) fn parse_skill_description(content: &str) -> Option<String> {
    let mut lines = content.lines();
    // 有 frontmatter 时只在 `---` 之间找，避免误读正文里的 description:
    let in_frontmatter = content.trim_start().starts_with("---");
    if in_frontmatter {
        lines.find(|line| line.trim() == "---");
    }
    let mut lines = lines.peekable();
    while let Some(line) = lines.next() {
        if in_frontmatter && line.trim() == "---" {
            break;
        }
        let Some(value) = line.trim().strip_prefix("description:") else {
            continue;
        };
        let value = value.trim();
        let block = value.chars().next().filter(|c| *c == '>' || *c == '|');
        let Some(style) = block else {
            let text = value.trim_matches(['"', '\'']).to_string();
            return (!text.is_empty()).then_some(text);
        };
        // 块标量正文：后面缩进的行（空行也算块内），直到遇到不缩进的下一个键
        let mut parts: Vec<&str> = Vec::new();
        while let Some(next) = lines.peek() {
            if next.trim().is_empty() {
                parts.push("");
                lines.next();
                continue;
            }
            if !next.starts_with([' ', '\t']) {
                break;
            }
            parts.push(next.trim());
            lines.next();
        }
        while parts.last() == Some(&"") {
            parts.pop();
        }
        let text = if style == '|' {
            parts.join("\n")
        } else {
            // 折叠：段内换行变空格，空行保留为段落换行
            parts
                .split(|part| part.is_empty())
                .map(|paragraph| fold_lines(paragraph))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let text = text.trim().to_string();
        return (!text.is_empty()).then_some(text);
    }
    None
}

/// YAML 折叠用空格连接；两侧都是中文（非 ASCII）时不加空格，避免「中文。 适用于」
fn fold_lines(lines: &[&str]) -> String {
    let mut text = String::new();
    for line in lines {
        let cjk_join = text.chars().last().is_some_and(|c| !c.is_ascii())
            && line.chars().next().is_some_and(|c| !c.is_ascii());
        if !text.is_empty() && !cjk_join {
            text.push(' ');
        }
        text.push_str(line);
    }
    text
}

fn read_json(path: &Path) -> Option<Value> {
    parse_json_text(&fs::read_to_string(path).ok()?)
}

fn parse_json_text(text: &str) -> Option<Value> {
    serde_json::from_str(text)
        .ok()
        .or_else(|| serde_json::from_str(&strip_jsonc(text)).ok())
}

/// 部分编辑器的 mcp.json 允许注释和尾逗号，去掉后再按 JSON 解析。
fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    let mut in_string = false;
    while index < chars.len() {
        let ch = chars[index];
        if in_string {
            out.push(ch);
            if ch == '\\' && index + 1 < chars.len() {
                out.push(chars[index + 1]);
                index += 1;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
            out.push(ch);
        } else if ch == '/' && chars.get(index + 1) == Some(&'/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        } else if ch == '/' && chars.get(index + 1) == Some(&'*') {
            index += 2;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            index += 2;
            continue;
        } else if ch == ',' {
            let next = chars[index + 1..].iter().find(|item| !item.is_whitespace());
            if !matches!(next, Some('}') | Some(']')) {
                out.push(ch);
            }
        } else {
            out.push(ch);
        }
        index += 1;
    }
    out
}

/// 同目录临时文件写入并 fsync，沿用原文件权限后一次 rename 覆盖，原路径任何时刻都存在。
/// 目标是符号链接（如 stow 管理的点文件）时写到链接指向的真实文件，链接本身保留。
fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let parent = target.parent().ok_or_else(|| tr!("配置路径无效"))?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temporary
        .write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    if let Ok(metadata) = fs::metadata(&target) {
        fs::set_permissions(temporary.path(), metadata.permissions())
            .map_err(|error| error.to_string())?;
    }
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    temporary
        .persist(&target)
        .map_err(|error| error.error.to_string())?;
    #[cfg(unix)]
    if let Ok(directory) = fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    invalidate_scan_cache();
    Ok(())
}

#[derive(Default)]
struct CopyBudget {
    files: usize,
    bytes: u64,
}

/// 失败时删掉这次新建的目标目录，不留半个 Skill。
fn copy_directory(source: &Path, target: &Path) -> Result<(), String> {
    let created = !target.exists();
    copy_tree(source, target, &mut CopyBudget::default()).inspect_err(|_| {
        if created {
            let _ = fs::remove_dir_all(target);
        }
    })
}

fn copy_tree(source: &Path, target: &Path, budget: &mut CopyBudget) -> Result<(), String> {
    fs::create_dir_all(target).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_symlink() {
            return Err(tr!("Skill 包含符号链接，已阻止迁移"));
        }
        let file_name = entry.file_name();
        if file_type.is_dir() && SKILL_COPY_SKIP_DIRS.iter().any(|skip| file_name == *skip) {
            continue;
        }
        let destination = target.join(&file_name);
        if file_type.is_dir() {
            copy_tree(&entry.path(), &destination, budget)?;
        } else if file_type.is_file() {
            budget.files += 1;
            budget.bytes += entry.metadata().map_err(|error| error.to_string())?.len();
            if budget.files > SKILL_COPY_MAX_FILES || budget.bytes > SKILL_COPY_MAX_BYTES {
                return Err(tr!(
                    "Skill 目录过大（超过 {files} 个文件或 {size} MB），请选择具体的 Skill 目录",
                    files = SKILL_COPY_MAX_FILES,
                    size = SKILL_COPY_MAX_BYTES / 1024 / 1024
                ));
            }
            fs::copy(entry.path(), destination).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{atomic_write, copy_directory, parse_skill_description};

    #[test]
    fn reads_folded_and_literal_skill_descriptions() {
        let folded = "---\nname: x\ndescription: >-\n  新建 Agent 时，标题必须使用简体中文。适用于 Task 工具的\n  description、New Agent。每次创建或恢复\n  Agent 时都要应用。\n---\n# x\n";
        assert_eq!(
            parse_skill_description(folded).as_deref(),
            Some("新建 Agent 时，标题必须使用简体中文。适用于 Task 工具的 description、New Agent。每次创建或恢复 Agent 时都要应用。"),
        );
        let literal = "---\ndescription: |\n  第一行\n  第二行\nname: x\n---\n";
        assert_eq!(
            parse_skill_description(literal).as_deref(),
            Some("第一行\n第二行")
        );
        let inline = "---\nname: x\ndescription: \"单行描述\"\n---\n";
        assert_eq!(parse_skill_description(inline).as_deref(), Some("单行描述"));
        assert_eq!(
            parse_skill_description("---\nname: x\n---\ndescription: 正文\n"),
            None
        );
    }

    #[test]
    fn atomic_write_replaces_existing_config_and_cleans_backup() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("mcp.json");
        fs::write(&path, "before").unwrap();
        atomic_write(&path, "after").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "after");
        assert!(!path.with_extension("multara.tmp").exists());
        assert!(!path.with_extension("multara.backup").exists());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_keeps_mode_and_follows_symlink() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("real.json");
        let link = temp.path().join("link.json");
        fs::write(&real, "before").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&real, &link).unwrap();
        atomic_write(&link, "after").unwrap();
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "after");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn copy_skips_heavy_dirs() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::create_dir_all(source.join("node_modules/x")).unwrap();
        fs::create_dir_all(source.join(".git")).unwrap();
        fs::write(source.join("SKILL.md"), "# Test").unwrap();
        fs::write(source.join("node_modules/x/a.js"), "a").unwrap();
        copy_directory(&source, &target).unwrap();
        assert!(target.join("SKILL.md").is_file());
        assert!(!target.join("node_modules").exists());
        assert!(!target.join(".git").exists());
    }

    #[test]
    fn rejects_escaping_skill_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        fs::write(temp.path().join("SKILL.md"), "---\nname: outside\n---\n").unwrap();
        for name in ["..", "../", "a/../..", "/etc", "a//b", ""] {
            assert!(super::find_skill_dir(&root, Some(name)).is_err(), "{name}");
        }
    }

    #[test]
    fn copies_complete_skill_directory() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::create_dir_all(source.join("references")).unwrap();
        fs::write(source.join("SKILL.md"), "# Test").unwrap();
        fs::write(source.join("references/guide.md"), "guide").unwrap();
        copy_directory(&source, &target).unwrap();
        assert_eq!(
            fs::read_to_string(target.join("references/guide.md")).unwrap(),
            "guide"
        );
    }

    #[test]
    fn parses_github_and_skills_sh_urls() {
        assert_eq!(
            super::parse_skill_source_url("https://github.com/anthropics/skills").unwrap(),
            super::SkillSourceUrl {
                owner: "anthropics".into(),
                repo: "skills".into(),
                branch: "main".into(),
                subdir: None,
            }
        );
        assert_eq!(
            super::parse_skill_source_url("github.com/foo/bar.git/tree/dev/skills/pdf").unwrap(),
            super::SkillSourceUrl {
                owner: "foo".into(),
                repo: "bar".into(),
                branch: "dev".into(),
                subdir: Some("skills/pdf".into()),
            }
        );
        assert_eq!(
            super::parse_skill_source_url(
                "https://github.com/foo/bar/blob/main/skills/pdf/SKILL.md"
            )
            .unwrap(),
            super::SkillSourceUrl {
                owner: "foo".into(),
                repo: "bar".into(),
                branch: "main".into(),
                subdir: Some("skills/pdf".into()),
            }
        );
        assert_eq!(
            super::parse_skill_source_url("https://skills.sh/owner/repo/my-skill").unwrap(),
            super::SkillSourceUrl {
                owner: "owner".into(),
                repo: "repo".into(),
                branch: "main".into(),
                subdir: Some("my-skill".into()),
            }
        );
        assert!(super::parse_skill_source_url("https://clawhub.com/x").is_err());
    }

    #[test]
    fn slugs_skill_folder_names() {
        assert_eq!(
            super::skill_folder_name("Code Review").unwrap(),
            "Code-Review"
        );
        assert_eq!(super::skill_folder_name("代码审查").unwrap(), "代码审查");
        assert!(super::skill_folder_name("   ").is_err());
    }

    #[test]
    fn finds_nested_or_direct_skill_dir() {
        let temp = tempfile::tempdir().unwrap();
        let skill = temp.path().join("skills/pdf");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "---\nname: pdf\n---\n").unwrap();
        assert_eq!(
            super::find_skill_dir(temp.path(), Some("pdf")).unwrap(),
            skill
        );
        assert_eq!(super::find_skill_dir(&skill, None).unwrap(), skill);
        assert!(super::find_skill_dir(temp.path(), None).is_ok());
    }
}

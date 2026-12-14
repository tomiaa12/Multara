//! `multara-extension.json` 解析与校验。

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const MANIFEST_FILE: &str = "multara-extension.json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub engines: Engines,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub contributes: Contributes,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Engines {
    #[serde(default)]
    pub multara: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contributes {
    #[serde(default)]
    pub agents: Vec<String>,
    #[serde(default)]
    pub squads: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub mcp_servers: Map<String, Value>,
    #[serde(default)]
    pub runtimes: Vec<RuntimeContribution>,
    #[serde(default)]
    pub views: Vec<ViewContribution>,
    #[serde(default)]
    pub chat_renderers: Vec<RendererContribution>,
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    #[serde(default)]
    pub context_providers: Vec<HandlerContribution>,
    #[serde(default)]
    pub hooks: Vec<HookContribution>,
    #[serde(default)]
    pub workflow_nodes: Vec<String>,
    #[serde(default)]
    pub workflow_templates: Vec<String>,
    #[serde(default)]
    pub automation_triggers: Vec<HandlerContribution>,
    #[serde(default)]
    pub status_items: Vec<StatusContribution>,
    #[serde(default)]
    pub themes: Vec<String>,
    #[serde(default)]
    pub locales: Option<String>,
    #[serde(default)]
    pub settings: Map<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeContribution {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub protocol: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Map<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewContribution {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub location: String,
    pub entry: String,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub remote: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RendererContribution {
    pub fence: String,
    pub entry: String,
    #[serde(default)]
    pub remote: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandContribution {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub slash: Option<String>,
    #[serde(default)]
    pub handler: Option<String>,
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub menus: Vec<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandlerContribution {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub handler: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookContribution {
    pub on: String,
    pub handler: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusContribution {
    pub id: String,
    pub location: String,
    pub handler: String,
}

/// 槽位 id，与前端 `src/extensions/slots.ts` 保持一致
pub const VIEW_LOCATIONS: &[&str] = &[
    "workbench.tab",
    "sidebar.item",
    "inbox.rail",
    "task.side",
    "stats.card",
    "settings.section",
    "workflow.nodePanel",
    "editor.custom",
];

pub const MENU_LOCATIONS: &[&str] = &[
    "commandPalette",
    "chat.composer",
    "chat.message",
    "project.item",
    "project.toolbar",
    "explorer.context",
    "editor.title",
    "editor.context",
    "scm.title",
    "scm.item",
    "terminal.title",
    "inbox.item",
    "task.card",
    "task.toolbar",
    "task.title",
    "workflow.toolbar",
];

pub const STATUS_LOCATIONS: &[&str] = &[
    "workbench.statusbar",
    "project.badge",
    "task.badge",
    "explorer.decoration",
];

pub const HOOK_EVENTS: &[&str] = &[
    "run.started",
    "run.finished",
    "file.changed",
    "task.statusChanged",
];

pub const RUNTIME_PROTOCOLS: &[&str] = &["acp", "stream-json"];

/// 扩展可以申请的权限。`net:<host>` 另行校验。
pub const PERMISSIONS: &[&str] = &[
    "project.read",
    "project.write",
    "task.read",
    "task.write",
    "agent.read",
    "agent.write",
    "automation.read",
    "automation.write",
    "workflow.read",
    "workflow.write",
    "channel.read",
    "channel.write",
    "channel.send",
    "resource.read",
    "resource.write",
    "runtime.read",
    "inbox.read",
    "inbox.write",
    "stats.read",
    "settings.read",
    "settings.write",
    "session.read",
    "session.fillComposer",
    "session.context",
    "run.read",
    "run.start",
    "run.stop",
    "surface.read",
    "surface.open",
    "surface.notify",
    "surface.browser",
    "canvas",
    "file.read",
    "file.write",
    "editor.read",
    "git.read",
    "git.write",
    "git.push",
    "terminal.read",
    "terminal",
    "device",
    "secrets",
    "process",
];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub path: String,
    pub message: String,
}

pub fn read(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST_FILE);
    let text =
        std::fs::read_to_string(&path).map_err(|_| tr!("找不到 {file}", file = MANIFEST_FILE))?;
    serde_json::from_str(&text).map_err(|error| {
        tr!(
            "{file} 格式错误：{error}",
            file = MANIFEST_FILE,
            error = error
        )
    })
}

pub fn valid_id(id: &str) -> bool {
    let Some((publisher, name)) = id.split_once('.') else {
        return false;
    };
    let part = |value: &str| {
        !value.is_empty()
            && value.len() <= 64
            && value
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '.')
            && !value.starts_with(['-', '.'])
            && !value.ends_with(['-', '.'])
    };
    part(publisher) && part(name) && !id.contains("..")
}

fn valid_item_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

/// 清单里的相对路径：不能是绝对路径、不能有 `..`，解析后必须仍在扩展目录内。
pub fn relative_path(dir: &Path, value: &str) -> Option<PathBuf> {
    if value.is_empty() || value.contains('\0') || value.contains('\\') {
        return None;
    }
    let relative = Path::new(value);
    if relative
        .components()
        .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let root = dir.canonicalize().ok()?;
    let target = root.join(relative).canonicalize().ok()?;
    target.starts_with(&root).then_some(target)
}

pub fn engine_compatible(requirement: Option<&str>, current: &str) -> bool {
    let Some(requirement) = requirement.map(str::trim).filter(|value| !value.is_empty()) else {
        return true;
    };
    let (Ok(req), Ok(version)) = (
        semver::VersionReq::parse(requirement),
        semver::Version::parse(current),
    ) else {
        return false;
    };
    req.matches(&version)
}

/// 返回全部问题；空表示通过。`dir` 用来检查文件是否存在且不越界。
pub fn validate(manifest: &Manifest, dir: &Path) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut push = |path: &str, message: String| {
        problems.push(Problem {
            path: path.to_string(),
            message,
        })
    };
    if !valid_id(&manifest.id) {
        push(
            "id",
            tr!("id 应为 publisher.name，只含小写字母、数字、- 和 ."),
        );
    }
    if semver::Version::parse(&manifest.version).is_err() {
        push("version", tr!("version 不是合法的语义化版本"));
    }
    if !engine_compatible(
        manifest.engines.multara.as_deref(),
        env!("CARGO_PKG_VERSION"),
    ) {
        push(
            "engines.multara",
            tr!(
                "需要 Multara {req}，当前 {cur}",
                req = manifest.engines.multara.clone().unwrap_or_default(),
                cur = env!("CARGO_PKG_VERSION")
            ),
        );
    }
    for permission in &manifest.permissions {
        let ok = PERMISSIONS.contains(&permission.as_str())
            || permission
                .strip_prefix("net:")
                .is_some_and(|host| valid_host(host));
        if !ok {
            push("permissions", tr!("未知权限 {name}", name = permission));
        }
    }
    let c = &manifest.contributes;
    let file = |field: &str, value: &str, push: &mut dyn FnMut(&str, String)| {
        if relative_path(dir, value).is_none() {
            push(
                field,
                tr!("路径 {path} 不存在或在扩展目录之外", path = value),
            );
        }
    };
    for (field, list) in [
        ("contributes.agents", &c.agents),
        ("contributes.squads", &c.squads),
        ("contributes.skills", &c.skills),
        ("contributes.workflowNodes", &c.workflow_nodes),
        ("contributes.workflowTemplates", &c.workflow_templates),
        ("contributes.themes", &c.themes),
    ] {
        for value in list {
            file(field, value, &mut push);
        }
    }
    if let Some(locales) = &c.locales {
        file("contributes.locales", locales, &mut push);
    }
    for skill in &c.skills {
        if let Some(path) = relative_path(dir, skill) {
            if !path.join("SKILL.md").is_file() {
                push(
                    "contributes.skills",
                    tr!("{path} 下没有 SKILL.md", path = skill),
                );
            }
        }
    }
    let needs_process = !c.mcp_servers.is_empty()
        || !c.runtimes.is_empty()
        || !c.hooks.is_empty()
        || !c.context_providers.is_empty()
        || !c.automation_triggers.is_empty()
        || !c.status_items.is_empty()
        || c.commands.iter().any(|command| command.handler.is_some());
    if needs_process && !manifest.permissions.iter().any(|item| item == "process") {
        push(
            "permissions",
            tr!("贡献了 MCP / 运行时 / hook / handler，需要声明 process 权限"),
        );
    }
    for (name, server) in &c.mcp_servers {
        if !valid_item_id(name) {
            push(
                "contributes.mcpServers",
                tr!("MCP 名称 {name} 不合法", name = name),
            );
        }
        let has_command = server.get("command").and_then(Value::as_str).is_some();
        let has_url = server.get("url").and_then(Value::as_str).is_some();
        if !has_command && !has_url {
            push(
                "contributes.mcpServers",
                tr!("MCP {name} 缺少 command 或 url", name = name),
            );
        }
    }
    for runtime in &c.runtimes {
        if !valid_item_id(&runtime.id) {
            push(
                "contributes.runtimes",
                tr!("运行时 id {id} 不合法", id = runtime.id),
            );
        }
        if !RUNTIME_PROTOCOLS.contains(&runtime.protocol.as_str()) {
            push(
                "contributes.runtimes",
                tr!(
                    "运行时 {id} 的 protocol 只支持 acp / stream-json",
                    id = runtime.id
                ),
            );
        }
    }
    for view in &c.views {
        if !valid_item_id(&view.id) {
            push(
                "contributes.views",
                tr!("视图 id {id} 不合法", id = view.id),
            );
        }
        if !VIEW_LOCATIONS.contains(&view.location.as_str()) {
            push(
                "contributes.views",
                tr!(
                    "视图 {id} 的 location {loc} 不存在",
                    id = view.id,
                    loc = view.location
                ),
            );
        }
        file("contributes.views", &view.entry, &mut push);
    }
    for renderer in &c.chat_renderers {
        let reserved = matches!(
            renderer.fence.as_str(),
            "multara-ui" | "multara-questions" | "mermaid" | "diff"
        );
        if reserved || !valid_item_id(&renderer.fence) {
            push(
                "contributes.chatRenderers",
                tr!("围栏名 {fence} 不可用", fence = renderer.fence),
            );
        }
        file("contributes.chatRenderers", &renderer.entry, &mut push);
    }
    for command in &c.commands {
        if !valid_item_id(&command.id) {
            push(
                "contributes.commands",
                tr!("命令 id {id} 不合法", id = command.id),
            );
        }
        if command.handler.is_none() && command.view.is_none() {
            push(
                "contributes.commands",
                tr!("命令 {id} 需要 handler 或 view", id = command.id),
            );
        }
        if let Some(handler) = &command.handler {
            file("contributes.commands", handler, &mut push);
        }
        if let Some(view) = &command.view {
            if !c.views.iter().any(|item| &item.id == view) {
                push(
                    "contributes.commands",
                    tr!(
                        "命令 {id} 引用了不存在的视图 {view}",
                        id = command.id,
                        view = view
                    ),
                );
            }
        }
        for menu in &command.menus {
            if !MENU_LOCATIONS.contains(&menu.as_str()) {
                push(
                    "contributes.commands",
                    tr!("菜单位置 {menu} 不存在", menu = menu),
                );
            }
        }
        if let Some(slash) = &command.slash {
            if !slash.starts_with('/') || !valid_item_id(slash.trim_start_matches('/')) {
                push(
                    "contributes.commands",
                    tr!("斜杠命令 {slash} 不合法", slash = slash),
                );
            }
        }
    }
    for item in c.context_providers.iter().chain(&c.automation_triggers) {
        if !valid_item_id(&item.id) {
            push("contributes", tr!("id {id} 不合法", id = item.id));
        }
        file("contributes", &item.handler, &mut push);
    }
    for hook in &c.hooks {
        if !HOOK_EVENTS.contains(&hook.on.as_str()) {
            push("contributes.hooks", tr!("事件 {on} 不存在", on = hook.on));
        }
        file("contributes.hooks", &hook.handler, &mut push);
    }
    for item in &c.status_items {
        if !STATUS_LOCATIONS.contains(&item.location.as_str()) {
            push(
                "contributes.statusItems",
                tr!("位置 {loc} 不存在", loc = item.location),
            );
        }
        file("contributes.statusItems", &item.handler, &mut push);
    }
    for (key, schema) in &c.settings {
        let prefix = manifest.id.rsplit('.').next().unwrap_or_default();
        if !key.starts_with(&format!("{prefix}.")) {
            push(
                "contributes.settings",
                tr!(
                    "设置键 {key} 应以 {prefix}. 开头",
                    key = key,
                    prefix = prefix
                ),
            );
        }
        if !schema.is_object() {
            push(
                "contributes.settings",
                tr!("设置 {key} 应为对象", key = key),
            );
        }
    }
    problems
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '*' | ':'))
}

impl Manifest {
    /// 需要起子进程的贡献
    pub fn runs_processes(&self) -> bool {
        self.permissions.iter().any(|item| item == "process")
    }

    pub fn net_hosts(&self) -> Vec<String> {
        self.permissions
            .iter()
            .filter_map(|item| item.strip_prefix("net:").map(str::to_string))
            .collect()
    }

    /// 安装确认卡里列出的贡献摘要
    pub fn summary(&self) -> Value {
        let c = &self.contributes;
        serde_json::json!({
            "agents": c.agents.len(),
            "squads": c.squads.len(),
            "skills": c.skills.len(),
            "mcpServers": c.mcp_servers.keys().collect::<Vec<_>>(),
            "runtimes": c.runtimes.iter().map(|item| &item.id).collect::<Vec<_>>(),
            "views": c.views.iter().map(|item| json_pair(&item.id, &item.location)).collect::<Vec<_>>(),
            "chatRenderers": c.chat_renderers.iter().map(|item| &item.fence).collect::<Vec<_>>(),
            "commands": c.commands.iter().map(|item| &item.title).collect::<Vec<_>>(),
            "hooks": c.hooks.iter().map(|item| &item.on).collect::<Vec<_>>(),
            "workflowNodes": c.workflow_nodes.len(),
            "workflowTemplates": c.workflow_templates.len(),
            "automationTriggers": c.automation_triggers.iter().map(|item| &item.id).collect::<Vec<_>>(),
            "settings": c.settings.len(),
            "themes": c.themes.len(),
        })
    }
}

fn json_pair(a: &str, b: &str) -> Value {
    serde_json::json!({ "id": a, "location": b })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, text: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn id_rules() {
        assert!(valid_id("tomiaa.cmdb-panel"));
        assert!(valid_id("a.b"));
        assert!(!valid_id("Tomiaa.x"));
        assert!(!valid_id("noperiod"));
        assert!(!valid_id("a..b"));
        assert!(!valid_id("a./x"));
    }

    #[test]
    fn engines() {
        assert!(engine_compatible(None, "1.0.9"));
        assert!(engine_compatible(Some(">=1.0"), "1.0.9"));
        assert!(!engine_compatible(Some(">=2"), "1.0.9"));
        assert!(!engine_compatible(Some("garbage"), "1.0.9"));
    }

    #[test]
    fn paths_must_stay_inside() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "ui/a.html", "x");
        assert!(relative_path(tmp.path(), "ui/a.html").is_some());
        assert!(relative_path(tmp.path(), "../a.html").is_none());
        assert!(relative_path(tmp.path(), "/etc/passwd").is_none());
        assert!(relative_path(tmp.path(), "ui/missing.html").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "secret.txt", "x");
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), tmp.path().join("link"))
            .unwrap();
        assert!(relative_path(tmp.path(), "link").is_none());
    }

    #[test]
    fn validate_reports_problems() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "ui/view.html", "x");
        let manifest: Manifest = serde_json::from_value(serde_json::json!({
            "id": "me.demo",
            "version": "0.1.0",
            "permissions": ["task.read", "bogus"],
            "contributes": {
                "views": [{ "id": "v", "location": "workbench.tab", "entry": "ui/view.html" }],
                "mcpServers": { "x": { "command": "node" } },
                "chatRenderers": [{ "fence": "multara-ui", "entry": "ui/view.html" }]
            }
        }))
        .unwrap();
        let problems = validate(&manifest, tmp.path());
        let text = problems
            .iter()
            .map(|p| p.message.clone())
            .collect::<Vec<_>>()
            .join("|");
        assert!(text.contains("bogus"), "{text}");
        assert!(text.contains("process"), "{text}");
        assert!(text.contains("multara-ui"), "{text}");
        assert!(!text.contains("view.html"), "{text}");
    }
}

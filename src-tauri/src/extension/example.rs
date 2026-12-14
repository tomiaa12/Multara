//! 内置示例扩展 `multara.example`。
//!
//! 每个贡献点和每个槽位都有一份示例。首次启动写入并登记，默认关闭。
//! 用户关掉、卸掉之后不会再自动装回；只有「恢复示例」会按内置内容重写。

use std::fs;
use std::path::Path;

use rusqlite::Connection;
use serde_json::{json, Value};

use super::manifest::{self, HOOK_EVENTS, MENU_LOCATIONS, STATUS_LOCATIONS, VIEW_LOCATIONS};
use super::store::{self, State};

pub const ID: &str = "multara.example";
pub const VERSION: &str = "0.1.0";

const SEEDED_KEY: &str = "extensionExampleSeeded";
const NOOP: &str = "scripts/noop.mjs";

pub fn is_example(id: &str) -> bool {
    id == ID
}

fn seeded(db: &Connection) -> bool {
    db.query_row(
        "SELECT value FROM app_settings WHERE key=?1",
        [SEEDED_KEY],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .is_some_and(|value| value == "1")
}

fn mark_seeded(db: &Connection) -> Result<(), String> {
    db.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [SEEDED_KEY],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// 还没送过、库里也没有时，写入默认关闭的示例。删掉之后不会再塞回来。
pub fn ensure(db: &Connection) -> Result<(), String> {
    if seeded(db) {
        return Ok(());
    }
    if store::get(db, ID)?.is_some() {
        return mark_seeded(db);
    }
    install_disabled(db)?;
    mark_seeded(db)
}

/// 用内置内容覆盖同 id 的扩展，并保持关闭。
pub fn restore(db: &Connection) -> Result<super::Loaded, String> {
    if store::get(db, ID)?.is_some() {
        super::install::uninstall(db, ID)?;
    }
    install_disabled(db)?;
    mark_seeded(db)?;
    super::find(db, ID)
}

fn install_disabled(db: &Connection) -> Result<(), String> {
    let root = super::installed_root().ok_or_else(|| tr!("找不到用户目录"))?;
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let dir = root.join(format!("{ID}@{VERSION}"));
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
    }
    write_tree(&dir)?;
    let manifest = manifest::read(&dir)?;
    let problems = manifest::validate(&manifest, &dir);
    if !problems.is_empty() {
        return Err(problems
            .into_iter()
            .map(|problem| format!("{}: {}", problem.path, problem.message))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let mut row = store::new_row(ID, VERSION, State::Installed, &dir.to_string_lossy());
    row.enabled = false;
    row.source_url = Some("builtin:example".into());
    row.granted_permissions = manifest.permissions.clone();
    store::upsert(db, &row)?;
    super::after_change(db);
    Ok(())
}

fn write_tree(dir: &Path) -> Result<(), String> {
    for (relative, body) in files() {
        let path = dir.join(&relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&path, body).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn files() -> Vec<(String, String)> {
    let manifest = serde_json::to_string_pretty(&manifest_json()).unwrap_or_default();
    let mut files = vec![
        (manifest::MANIFEST_FILE.to_string(), format!("{manifest}\n")),
        (NOOP.to_string(), noop_script()),
        ("agents/bot.json".into(), pretty(&agent_json())),
        ("squads/demo.json".into(), pretty(&squad_json())),
        ("skills/example/SKILL.md".into(), skill_md()),
        ("workflows/node.json".into(), pretty(&workflow_node_json())),
        (
            "workflows/template.json".into(),
            pretty(&workflow_template_json()),
        ),
        ("themes/example.json".into(), pretty(&theme_json())),
        ("locales/zh-CN.json".into(), pretty(&locale_json())),
        (
            "ui/card.html".into(),
            page("示例卡片", "chatRenderers / example-card"),
        ),
    ];
    for location in VIEW_LOCATIONS {
        files.push((
            format!("ui/{location}.html"),
            page(&format!("示例 · {location}"), location),
        ));
    }
    files
}

fn manifest_json() -> Value {
    let views: Vec<Value> = VIEW_LOCATIONS
        .iter()
        .map(|location| {
            json!({
                "id": location.replace('.', "-"),
                "title": format!("示例 · {location}"),
                "location": location,
                "entry": format!("ui/{location}.html"),
                "remote": true
            })
        })
        .collect();
    let mut commands: Vec<Value> = MENU_LOCATIONS
        .iter()
        .enumerate()
        .map(|(index, menu)| {
            let mut command = json!({
                "id": format!("example.menu{index}"),
                "title": format!("示例 · {menu}"),
                "handler": NOOP,
                "menus": [menu]
            });
            if *menu == "commandPalette" {
                command["slash"] = json!("/example");
            }
            command
        })
        .collect();
    commands.push(json!({
        "id": "example.open",
        "title": "打开示例面板",
        "view": "workbench-tab",
        "menus": ["editor.title"]
    }));
    let hooks: Vec<Value> = HOOK_EVENTS
        .iter()
        .map(|on| json!({ "on": on, "handler": NOOP }))
        .collect();
    let status: Vec<Value> = STATUS_LOCATIONS
        .iter()
        .map(|location| {
            json!({
                "id": format!("status-{}", location.replace('.', "-")),
                "location": location,
                "handler": NOOP
            })
        })
        .collect();
    json!({
        "id": ID,
        "name": "示例扩展",
        "version": VERSION,
        "description": "内置示例。每个扩展点都有一份示例配置，默认关闭。",
        "engines": { "multara": ">=1.0.0" },
        "permissions": ["process"],
        "contributes": {
            "agents": ["agents/bot.json"],
            "squads": ["squads/demo.json"],
            "skills": ["skills/example"],
            "mcpServers": {
                "example": { "command": "node", "args": [NOOP] }
            },
            "runtimes": [{
                "id": "example",
                "name": "示例运行时",
                "protocol": "acp",
                "command": "node",
                "args": [NOOP]
            }],
            "views": views,
            "chatRenderers": [{ "fence": "example-card", "entry": "ui/card.html", "remote": true }],
            "commands": commands,
            "contextProviders": [{ "id": "example-context", "title": "示例上下文", "handler": NOOP }],
            "hooks": hooks,
            "workflowNodes": ["workflows/node.json"],
            "workflowTemplates": ["workflows/template.json"],
            "automationTriggers": [{ "id": "example-trigger", "title": "示例触发器", "handler": NOOP }],
            "statusItems": status,
            "themes": ["themes/example.json"],
            "locales": "locales/zh-CN.json",
            "settings": {
                "example.enabled": { "type": "boolean", "default": false, "title": "示例开关" }
            }
        }
    })
}

fn agent_json() -> Value {
    json!({
        "id": "example-bot",
        "name": "示例智能体",
        "instructions": "这是扩展示例智能体。启用示例扩展后用来看贡献长什么样。"
    })
}

fn squad_json() -> Value {
    json!({
        "id": "example-squad",
        "name": "示例小队",
        "description": "扩展示例小队，默认不会启用。"
    })
}

fn workflow_node_json() -> Value {
    json!({
        "id": "example-node",
        "title": "示例节点"
    })
}

fn workflow_template_json() -> Value {
    json!({
        "id": "example-flow",
        "name": "示例工作流"
    })
}

fn theme_json() -> Value {
    json!({
        "id": "example",
        "name": "示例主题"
    })
}

fn locale_json() -> Value {
    json!({
        "example.hello": "你好，这是示例文案"
    })
}

fn skill_md() -> String {
    "# 示例技能\n\n启用示例扩展后，用来看扩展如何贡献一个技能。\n".into()
}

fn noop_script() -> String {
    "#!/usr/bin/env node\nprocess.stdout.write('{}\\n');\n".into()
}

fn page(title: &str, slot: &str) -> String {
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{title}</title>\
<body style=\"font:14px/1.5 sans-serif;margin:16px\">\
<h1>{title}</h1>\
<p>内置示例扩展在 <code>{slot}</code> 的页面。扩展默认关闭，启用后才会出现。</p>\
</body>\n"
    )
}

fn pretty(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db
    }

    #[test]
    fn example_covers_every_slot_and_stays_off() {
        let _guard = super::super::test_support::ENV_LOCK.lock().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("MULTARA_EXTENSIONS_ROOT", tmp.path());
        let db = db();
        ensure(&db).unwrap();
        ensure(&db).unwrap();
        let loaded = super::super::find(&db, ID).unwrap();
        assert!(!loaded.row.enabled);
        assert!(!loaded.active());
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        let manifest = loaded.manifest.unwrap();
        let view_locations: Vec<_> = manifest
            .contributes
            .views
            .iter()
            .map(|view| view.location.clone())
            .collect();
        for location in VIEW_LOCATIONS {
            assert!(
                view_locations.iter().any(|item| item == location),
                "{location}"
            );
        }
        let menus: Vec<_> = manifest
            .contributes
            .commands
            .iter()
            .flat_map(|command| command.menus.clone())
            .collect();
        for menu in MENU_LOCATIONS {
            assert!(menus.iter().any(|item| item == menu), "{menu}");
        }
        let hooks: Vec<_> = manifest
            .contributes
            .hooks
            .iter()
            .map(|hook| hook.on.clone())
            .collect();
        for event in HOOK_EVENTS {
            assert!(hooks.iter().any(|item| item == event), "{event}");
        }
        let statuses: Vec<_> = manifest
            .contributes
            .status_items
            .iter()
            .map(|item| item.location.clone())
            .collect();
        for location in STATUS_LOCATIONS {
            assert!(statuses.iter().any(|item| item == location), "{location}");
        }
        assert_eq!(manifest.contributes.agents.len(), 1);
        assert_eq!(manifest.contributes.squads.len(), 1);
        assert_eq!(manifest.contributes.skills.len(), 1);
        assert_eq!(manifest.contributes.mcp_servers.len(), 1);
        assert_eq!(manifest.contributes.runtimes.len(), 1);
        assert_eq!(manifest.contributes.chat_renderers.len(), 1);
        assert_eq!(manifest.contributes.context_providers.len(), 1);
        assert_eq!(manifest.contributes.workflow_nodes.len(), 1);
        assert_eq!(manifest.contributes.workflow_templates.len(), 1);
        assert_eq!(manifest.contributes.automation_triggers.len(), 1);
        assert!(manifest.contributes.locales.is_some());
        assert!(manifest
            .contributes
            .settings
            .contains_key("example.enabled"));

        super::super::install::uninstall(&db, ID).unwrap();
        ensure(&db).unwrap();
        assert!(super::super::store::get(&db, ID).unwrap().is_none());

        let restored = restore(&db).unwrap();
        assert!(!restored.row.enabled);
        assert!(restored.problems.is_empty());
        std::env::remove_var("MULTARA_EXTENSIONS_ROOT");
    }
}

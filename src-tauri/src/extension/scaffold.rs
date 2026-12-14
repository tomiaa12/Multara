//! 八种起步模板。生成的目录是开发中的扩展，可以直接 `ext dev`。

use std::{fs, path::Path, process::Stdio};

use super::manifest;

const TEMPLATES: &[&str] = &[
    "view",
    "renderer",
    "mcp",
    "hook",
    "command",
    "agent-pack",
    "workflow-node",
    "runtime",
];

pub fn templates() -> &'static [&'static str] {
    TEMPLATES
}

pub fn scaffold(dir: &Path, id: &str, template: &str, title: &str) -> Result<(), String> {
    if !TEMPLATES.contains(&template) {
        return Err(tr!("模板应为 {list}", list = TEMPLATES.join("、")));
    }
    if !super::manifest::valid_id(id) {
        return Err(tr!("id 应为 publisher.name，只含小写字母、数字、- 和 ."));
    }
    if dir.exists()
        && dir
            .read_dir()
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(true)
    {
        return Err(tr!("目录不是空的：{path}", path = dir.display()));
    }
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let name = if title.is_empty() {
        id.to_string()
    } else {
        title.to_string()
    };
    let prefix = id.rsplit('.').next().unwrap_or(id);
    let mut contributes = serde_json::Map::new();
    let mut permissions = vec!["process".to_string()];
    match template {
        "view" => {
            fs::create_dir_all(dir.join("ui")).map_err(|error| error.to_string())?;
            fs::write(dir.join("ui/panel.html"), view_html(&name))
                .map_err(|error| error.to_string())?;
            contributes.insert(
                "views".into(),
                serde_json::json!([{ "id": "main", "title": name, "location": "workbench.tab", "entry": "ui/panel.html", "remote": true }]),
            );
            permissions.clear();
        }
        "renderer" => {
            fs::create_dir_all(dir.join("ui")).map_err(|error| error.to_string())?;
            fs::write(dir.join("ui/card.html"), view_html(&name))
                .map_err(|error| error.to_string())?;
            contributes.insert(
                "chatRenderers".into(),
                serde_json::json!([{ "fence": prefix, "entry": "ui/card.html", "remote": true }]),
            );
            permissions.clear();
        }
        "mcp" => {
            fs::write(
                dir.join("server.mjs"),
                "#!/usr/bin/env node\nprocess.stdin.resume();\n",
            )
            .map_err(|error| error.to_string())?;
            contributes.insert(
                "mcpServers".into(),
                serde_json::json!({ prefix: { "command": "node", "args": ["server.mjs"] } }),
            );
        }
        "hook" => {
            fs::write(
                dir.join("hook.mjs"),
                "#!/usr/bin/env node\nconsole.log('{}');\n",
            )
            .map_err(|error| error.to_string())?;
            contributes.insert(
                "hooks".into(),
                serde_json::json!([{ "on": "run.finished", "handler": "hook.mjs" }]),
            );
        }
        "command" => {
            fs::write(
                dir.join("command.mjs"),
                "#!/usr/bin/env node\nconsole.log('{}');\n",
            )
            .map_err(|error| error.to_string())?;
            contributes.insert(
                "commands".into(),
                serde_json::json!([{ "id": format!("{prefix}.run"), "title": name, "slash": format!("/{prefix}"), "handler": "command.mjs", "menus": ["commandPalette"] }]),
            );
        }
        "agent-pack" => {
            fs::create_dir_all(dir.join("agents")).map_err(|error| error.to_string())?;
            fs::create_dir_all(dir.join("skills/demo")).map_err(|error| error.to_string())?;
            fs::write(
                dir.join("agents/bot.json"),
                serde_json::to_string_pretty(&serde_json::json!({
                    "id": format!("{prefix}-bot"),
                    "name": name,
                    "instructions": "按用户的要求完成这件事。"
                }))
                .unwrap_or_default(),
            )
            .map_err(|error| error.to_string())?;
            fs::write(
                dir.join("skills/demo/SKILL.md"),
                format!("# {name}\n\n说明写在这里。\n"),
            )
            .map_err(|error| error.to_string())?;
            contributes.insert("agents".into(), serde_json::json!(["agents/bot.json"]));
            contributes.insert("skills".into(), serde_json::json!(["skills/demo"]));
            permissions.clear();
        }
        "workflow-node" => {
            fs::create_dir_all(dir.join("workflows")).map_err(|error| error.to_string())?;
            fs::write(
                dir.join("workflows/node.json"),
                serde_json::to_string_pretty(&serde_json::json!({
                    "id": format!("{prefix}-node"),
                    "title": name
                }))
                .unwrap_or_default(),
            )
            .map_err(|error| error.to_string())?;
            contributes.insert(
                "workflowNodes".into(),
                serde_json::json!(["workflows/node.json"]),
            );
            permissions.clear();
        }
        "runtime" => {
            contributes.insert(
                "runtimes".into(),
                serde_json::json!([{ "id": prefix, "name": name, "protocol": "acp", "command": prefix, "args": ["acp"] }]),
            );
        }
        _ => {}
    }
    if template != "agent-pack" {
        contributes.insert(
            "settings".into(),
            serde_json::json!({ format!("{prefix}.enabled"): { "type": "boolean", "default": true } }),
        );
    }
    let body = serde_json::json!({
        "id": id,
        "name": name,
        "version": "0.1.0",
        "engines": { "multara": ">=1.0.0" },
        "permissions": permissions,
        "contributes": contributes,
    });
    fs::write(
        dir.join(manifest::MANIFEST_FILE),
        serde_json::to_string_pretty(&body).unwrap_or_default(),
    )
    .map_err(|error| error.to_string())?;
    let _ = crate::process::command("git")
        .args(["init"])
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let manifest = manifest::read(dir)?;
    let problems = manifest::validate(&manifest, dir);
    if !problems.is_empty() {
        return Err(problems
            .into_iter()
            .map(|problem| problem.message)
            .collect::<Vec<_>>()
            .join("\n"));
    }
    Ok(())
}

fn view_html(title: &str) -> String {
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{title}</title>\
<body style=\"font:14px/1.5 sans-serif;margin:16px\"><h1>{title}</h1><p>扩展页面。不要用 localStorage，用桥 storage。</p></body>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_template_validates() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("ext");
        scaffold(&dir, "me.panel", "view", "面板").unwrap();
        assert!(dir.join("multara-extension.json").is_file());
        assert!(dir.join("ui/panel.html").is_file());
    }
}

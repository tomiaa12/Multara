use std::{
    collections::HashMap,
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process,
};

use rusqlite::{Connection, OptionalExtension};

use crate::{
    builtin_agents, database,
    models::{AgentInput, SquadInput},
    ops, runtime,
};

fn help() -> String {
    let base =     tr!("\
multara — Multara 内置 CLI

用法：
  multara <resource> <verb> [id] [flags]

资源：
  task         list|get|create|update|status|assign|comment|runs
  agent        list|get|create|update|skills
  mcp          list
  squad        list|get|create|update|member
  project      list|get|create|update|memory|remember
  workspace    list|add|merge|merge-leave
  automation   list|get|create|update
  channel      list|get|enable|disable
  feishu       send --to <句柄> --text <正文>
  skill        list|get|builtin|import|actions|run
  runtime      list
  session      history|delegate|reference|cancel|discuss|next|note|resume|reply
  test         create|list|get|update|run|runs|status|cancel|report
  terminal     list|read|open|run|write|focus
  browser      open|snapshot|click|fill|type|press|eval|screenshot
  device       list|boot|screen|snapshot|press|fill|gesture|tap|type|home
  web          snapshot|screen|click|fill|tap|swipe|type|enter|scroll|back
  ext          list|get|install|dev|scaffold|export
  workflow     list|get|draft|create|rename|delete|enable|disable|publish|duplicate|node|edge|input|runs|run
  node         status|next|fail

stdout 为 JSON。提示与 --help 走 stderr。解析 stdout 时不要 2>&1。

环境变量：
  MULTARA_DB          sqlite 路径
  MULTARA_APP_DATA    应用数据目录（默认其中的 multara.sqlite3）
  MULTARA_SESSION_ID  当前聊天会话，用于继承需求
");
    let sessions = tr!("独立对话：默认使用当前对话关联的需求。目标对话忙时，新消息会排队。--notify 会在结束后把结果回传给发起的智能体。\n  multara session create [--project <id|name>]... [--agent <id|name> | --squad <id|name>] [--title <title>] (--message <text> | --message-file <path|-> | --empty) [--attach <path>]... [--mode auto|plan|agent] [--request-id <id>] [--notify]\n  multara session send <sessionId> [--project <id|name>] (--message <text> | --message-file <path|->) [--attach <path>]... [--mode auto|plan|agent] [--if-busy queue|reject] [--request-id <id>] [--notify]\n  multara session list [--project <id|name>] [--limit <n>]\n  multara session get <sessionId> [--run <runId>] [--limit <n>]\n  multara session wait <sessionId> [--run <runId>] [--timeout <seconds>]\n  multara session stop <sessionId> [--run <runId>]");
    format!("{base}\n\n{sessions}\n  multara skill actions <skill> [--agent <id>]\n  multara skill run <skill> --input <json>")
}

pub fn run() {
    let args: Vec<String> = env::args().skip(1).collect();
    let args = args
        .into_iter()
        .filter(|arg| arg != "--cli")
        .collect::<Vec<_>>();
    match run_args(&args, io::stdout(), io::stderr()) {
        Ok(()) => {}
        Err(code) => process::exit(code),
    }
}

pub fn should_run_as_cli(args: &[String]) -> bool {
    let Some(first) = args.iter().find(|arg| *arg != "--") else {
        return false;
    };
    matches!(
        first.as_str(),
        "--help"
            | "-h"
            | "--cli"
            | "task"
            | "agent"
            | "squad"
            | "project"
            | "workspace"
            | "automation"
            | "channel"
            | "feishu"
            | "skill"
            | "mcp"
            | "runtime"
            | "session"
            | "test"
            | "terminal"
            | "device"
            | "web"
            | "ext"
            | "surface"
            | "browser"
            | "canvas"
            | "node"
            | "workflow"
    )
}

pub fn run_args(
    args: &[String],
    mut stdout: impl io::Write,
    mut stderr: impl io::Write,
) -> Result<(), i32> {
    // 热进程不把这一轮的运行 id 写进环境，CLI 从覆盖文件读。
    crate::warm_pool::apply_task_env_overlay();
    if args.first().map(String::as_str) == Some("test") {
        if args.len() == 1
            || matches!(args[1].as_str(), "--help" | "-h")
            || args.get(2).is_some_and(|arg| arg == "--help")
        {
            let _ = writeln!(stderr, "{}", crate::testing::cli::help());
            return Ok(());
        }
        return match crate::testing::cli::run(&args[1..]) {
            Ok(output) => {
                let _ = writeln!(stdout, "{output}");
                Ok(())
            }
            Err(error) => {
                let _ = writeln!(stderr, "{error}");
                Err(1)
            }
        };
    }
    // `-h` 只在开头才算求助，否则恰好等于 `-h` 的描述或评论会被吞掉。
    // canvas / terminal 有自己的 --help。
    let owns_help = matches!(
        args.first().map(String::as_str),
        Some("canvas") | Some("terminal") | Some("surface") | Some("browser") | Some("ext")
    );
    if args.is_empty() || args[0] == "-h" || (!owns_help && args.iter().any(|arg| arg == "--help"))
    {
        let _ = writeln!(stderr, "{}", help());
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("web") {
        return match crate::testing::web_cli(args) {
            Ok(text) => {
                let _ = writeln!(stdout, "{text}");
                Ok(())
            }
            Err(error) => {
                let _ = writeln!(stderr, "{error}");
                Err(1)
            }
        };
    }
    let mut db = match open_db() {
        Ok(db) => db,
        Err(error) => {
            let _ = writeln!(stderr, "{error}");
            return Err(1);
        }
    };
    // canvas / terminal 控制类子命令有自己的退出码约定，stdout 失败时也是 JSON
    if matches!(
        args.first().map(String::as_str),
        Some("canvas") | Some("terminal") | Some("surface") | Some("browser")
    ) {
        let surface = args.first().map(String::as_str).unwrap_or("");
        let verb = args.get(1).map(String::as_str).unwrap_or("");
        if let Err(error) = ensure_workflow_node_scope(
            &db,
            env::var("MULTARA_RUN_ID").ok().as_deref(),
            surface,
            verb,
        ) {
            let _ = writeln!(stderr, "{error}");
            return Err(1);
        }
    }
    if args.first().map(String::as_str) == Some("ext") {
        let output = crate::extension::cli::run(args);
        for line in output.stderr.lines() {
            let _ = writeln!(stderr, "{line}");
        }
        if !output.stdout.is_empty() {
            let _ = write!(stdout, "{}", output.stdout);
        }
        return if output.code == 0 {
            Ok(())
        } else {
            Err(output.code)
        };
    }
    if args.first().map(String::as_str) == Some("canvas") {
        let output = crate::canvas_cli::run(args, &mut db);
        for line in output.stderr {
            let _ = writeln!(stderr, "{line}");
        }
        let _ = writeln!(stdout, "{}", output.stdout);
        return if output.code == 0 {
            Ok(())
        } else {
            Err(output.code)
        };
    }
    if matches!(
        args.first().map(String::as_str),
        Some("surface") | Some("browser")
    ) {
        let output = if args[0] == "browser" {
            crate::browser_cli::run(&args[1..])
        } else {
            crate::surface_cli::run(args)
        };
        for line in output.stderr {
            let _ = writeln!(stderr, "{line}");
        }
        let _ = writeln!(stdout, "{}", output.stdout);
        return if output.code == 0 {
            Ok(())
        } else {
            Err(output.code)
        };
    }
    if args.first().map(String::as_str) == Some("device") {
        let guard = crate::device_hub::input::CliGuard::new();
        let result = crate::device::cli(args);
        crate::device_hub::input::finish_cli();
        drop(guard);
        return match result {
            Ok(json) => {
                let _ = writeln!(stdout, "{json}");
                Ok(())
            }
            Err(error) => {
                let _ = writeln!(stderr, "{error}");
                Err(1)
            }
        };
    }
    if args.first().map(String::as_str) == Some("terminal") {
        let output = crate::terminal_cli::run(args);
        for line in output.stderr {
            let _ = writeln!(stderr, "{line}");
        }
        let _ = writeln!(stdout, "{}", output.stdout);
        return if output.code == 0 {
            Ok(())
        } else {
            Err(output.code)
        };
    }
    match execute(args, &mut db) {
        Ok(json) => {
            let json = with_ui(args, json);
            let _ = writeln!(stdout, "{json}");
            Ok(())
        }
        Err(error) => {
            let _ = writeln!(stderr, "{error}");
            Err(1)
        }
    }
}

/// 列表类命令带 `--ui` 时，输出改成 `{ items, _ui }`：`_ui` 是一个 `multara-ui` table 块，
/// 聊天里直接显示成表格，模型不用再转述（方案 §4.4）。不带 `--ui` 时输出不变，免得记账类调用刷屏（R8）。
fn with_ui(args: &[String], json: String) -> String {
    if !args.iter().any(|arg| arg == "--ui") {
        return json;
    }
    let parsed = parse_args(args);
    let resource = parsed.positional.first().map(String::as_str).unwrap_or("");
    let verb = parsed.positional.get(1).map(String::as_str).unwrap_or("");
    let columns: &[(&str, &str)] = match (resource, verb) {
        ("task", "list") => &[
            ("title", "标题"),
            ("status", "状态"),
            ("agentId", "负责人"),
            ("priority", "优先级"),
            ("updatedAt", "更新时间"),
        ],
        ("task", "runs") => &[
            ("agentId", "智能体"),
            ("runtimeId", "运行时"),
            ("status", "状态"),
            ("createdAt", "开始时间"),
        ],
        ("agent", "list") => &[
            ("name", "名称"),
            ("id", "ID"),
            ("runtimeId", "运行时"),
            ("model", "模型"),
        ],
        _ => return json,
    };
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(&json)
    else {
        return json;
    };
    let rows: Vec<serde_json::Value> = items
        .iter()
        .take(200)
        .map(|item| {
            serde_json::Value::Object(
                columns
                    .iter()
                    .map(|(key, _)| {
                        let value = match item.get(*key) {
                            Some(serde_json::Value::String(text)) => {
                                serde_json::Value::String(text.clone())
                            }
                            Some(serde_json::Value::Null) | None => serde_json::Value::Null,
                            Some(other) => serde_json::Value::String(other.to_string()),
                        };
                        (key.to_string(), value)
                    })
                    .collect(),
            )
        })
        .collect();
    let format = |key: &str| if key.ends_with("At") { "date" } else { "text" };
    let ui = serde_json::json!({
        "type": "table",
        "title": format!("multara {resource} {verb}"),
        "props": {
            "columns": columns.iter().map(|(key, label)| serde_json::json!({
                "key": key,
                "label": crate::i18n::tr(label),
                "format": format(key),
            })).collect::<Vec<_>>(),
            "rows": rows,
        },
    });
    serde_json::to_string_pretty(&serde_json::json!({ "items": items, "_ui": ui })).unwrap_or(json)
}

fn current_run_agent_id(db: &Connection) -> Option<String> {
    let run_id = env::var("MULTARA_RUN_ID").ok()?;
    let run_id = run_id.trim();
    if run_id.is_empty() {
        return None;
    }
    db.query_row(
        "SELECT agent_id FROM agent_runs WHERE id=?1",
        [run_id],
        |row| row.get(0),
    )
    .ok()
}

pub fn execute(args: &[String], db: &mut Connection) -> Result<String, String> {
    let parsed = parse_args(args);
    let resource = parsed.positional.first().map(String::as_str).unwrap_or("");
    let verb = parsed.positional.get(1).map(String::as_str).unwrap_or("");
    let id = parsed.positional.get(2).cloned();
    let run_id = env::var("MULTARA_RUN_ID").ok();
    ensure_write_allowed(db, run_id.as_deref(), resource, verb)?;
    ensure_workflow_node_scope(db, run_id.as_deref(), resource, verb)?;
    // 对话命令支持按名称和多个需求，解析后会逐个检查权限。
    let scoped_projects: Vec<String> = if resource == "session"
        && matches!(verb, "create" | "send" | "list" | "get" | "wait" | "stop")
    {
        Vec::new()
    } else {
        parsed
            .flag(&["project", "project-id"])
            .into_iter()
            .chain(id.as_deref().filter(|_| resource == "project"))
            .map(str::to_string)
            .collect()
    };
    crate::remote::permission::ensure_cli_scope(
        db,
        run_id.as_deref(),
        resource,
        verb,
        &scoped_projects,
    )?;
    if resource == "node" || resource == "workflow" {
        return crate::workflow::cli::execute(args, db);
    }
    match (resource, verb) {
        ("task", "list") => {
            ops::task::settle_finished(db)?;
            ops::json(&ops::task::list(
                db,
                parsed.flag(&["status"]),
                parsed.flag(&["assignee", "assignee-id"]),
                parsed.flag(&["project", "project-id"]),
            )?)
        }
        ("task", "get") => {
            let id = id.ok_or_else(|| tr!("缺少任务 id"))?;
            ops::json(&ops::task::get(db, &id)?)
        }
        ("task", "create") => {
            let title = parsed.flag(&["title"]).ok_or_else(|| tr!("缺少 --title"))?;
            let description = description_from(&parsed)?;
            let assignee = parsed
                .flag(&["assignee", "assignee-id"])
                .map(str::to_string)
                .or_else(|| env::var("MULTARA_AGENT_ID").ok())
                .unwrap_or_else(|| builtin_agents::MIKU_ID.to_string());
            let source_session = env::var("MULTARA_SESSION_ID").ok();
            let origin_agent = env::var("MULTARA_AGENT_ID").ok();
            let explicit_project = parsed.flag(&["project", "project-id"]).map(str::to_string);
            let inherited_projects = if explicit_project.is_none() {
                source_session
                    .as_deref()
                    .map(|session_id| crate::session::linked_project_ids(db, session_id))
                    .transpose()?
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            // 在某个任务的 run 里建子任务时，未传 --parent 则挂到当前任务下，详情右侧才能看见。
            let parent_task_id = parsed
                .flag(&["parent", "parent-id"])
                .map(str::to_string)
                .or_else(|| env::var("MULTARA_TASK_ID").ok());
            let created = ops::task::create(
                db,
                ops::task::CreateTaskInput {
                    title,
                    description: &description,
                    agent_id: &assignee,
                    project_id: explicit_project.as_deref(),
                    project_ids: &inherited_projects,
                    source_session_id: source_session.as_deref(),
                    origin_agent_id: origin_agent.as_deref(),
                    status: parsed.flag(&["status"]),
                    parent_task_id: parent_task_id.as_deref(),
                    requested_mode: crate::models::RunMode::Auto,
                },
            )?;
            ops::json(&created.task)
        }
        ("task", "update") => {
            let id = id.ok_or_else(|| tr!("缺少任务 id"))?;
            let description = parsed
                .flag(&["description"])
                .map(str::to_string)
                .or_else(|| description_file(&parsed).ok());
            ops::json(&ops::task::update(
                db,
                &id,
                parsed.flag(&["title"]),
                description.as_deref(),
                parsed.flag(&["status"]),
                parsed.flag(&["assignee", "assignee-id"]),
                parsed.flag(&["comment"]),
                current_run_agent_id(db).as_deref(),
            )?)
        }
        ("task", "status") => {
            let id = id.ok_or_else(|| tr!("缺少任务 id"))?;
            let status = parsed
                .positional
                .get(3)
                .map(String::as_str)
                .or_else(|| parsed.flag(&["status"]))
                .ok_or_else(|| tr!("缺少状态"))?;
            ops::json(&ops::task::update_status(db, &id, status)?)
        }
        ("task", "assign") => {
            let id = id.ok_or_else(|| tr!("缺少任务 id"))?;
            let to = parsed
                .flag(&["to", "assignee", "assignee-id"])
                .ok_or_else(|| tr!("缺少 --to"))?;
            ops::json(&ops::task::assign(db, &id, to)?)
        }
        ("task", "comment") => {
            let id = id.ok_or_else(|| tr!("缺少任务 id"))?;
            let text = parsed
                .flag(&["comment"])
                .ok_or_else(|| tr!("缺少 --comment"))?;
            ops::task::comment(db, &id, text, current_run_agent_id(db).as_deref())?;
            ops::json(&serde_json::json!({ "ok": true }))
        }
        ("task", "runs") => {
            let id = id.ok_or_else(|| tr!("缺少任务 id"))?;
            ops::json(&ops::task::runs(db, &id)?)
        }
        ("agent", "list") => ops::json(&ops::agent::list(db)?),
        ("agent", "get") => {
            let id = id.ok_or_else(|| tr!("缺少智能体 id"))?;
            ops::json(&ops::agent::get(db, &id)?)
        }
        ("agent", "create") => {
            let name = parsed.flag(&["name"]).ok_or_else(|| tr!("缺少 --name"))?;
            let runtime_id = parsed
                .flag(&["runtime-id"])
                .ok_or_else(|| tr!("缺少 --runtime-id"))?;
            ops::json(&ops::agent::create(
                db,
                name,
                parsed.flag(&["description"]).unwrap_or(""),
                parsed.flag(&["instructions"]).unwrap_or(""),
                runtime_id,
                parsed.flag(&["avatar"]).unwrap_or("🤖"),
                parsed
                    .flag(&["max-concurrent-tasks"])
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(1),
                resolve_resources("skill", &parsed.list_flag("skills"))?,
                resolve_resources("mcp", &parsed.list_flag("mcps"))?,
            )?)
        }
        ("agent", "update") => {
            let id = id.ok_or_else(|| tr!("缺少智能体 id"))?;
            let current = ops::agent::get(db, &id)?;
            let input = AgentInput {
                id: Some(id),
                name: parsed.flag(&["name"]).unwrap_or(&current.name).to_string(),
                avatar: parsed
                    .flag(&["avatar"])
                    .unwrap_or(&current.avatar)
                    .to_string(),
                description: parsed
                    .flag(&["description"])
                    .unwrap_or(&current.description)
                    .to_string(),
                instructions: parsed
                    .flag(&["instructions"])
                    .unwrap_or(&current.instructions)
                    .to_string(),
                runtime_id: parsed
                    .flag(&["runtime-id"])
                    .unwrap_or(&current.runtime_id)
                    .to_string(),
                model: current.model,
                max_concurrent_tasks: parsed
                    .flag(&["max-concurrent-tasks"])
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(current.max_concurrent_tasks),
                skill_ids: changed_resources(
                    &current.skill_ids,
                    "skill",
                    parsed.flags.contains_key("skills"),
                    &parsed.list_flag("skills"),
                    parsed.flags.contains_key("remove-skills"),
                    &parsed.list_flag("remove-skills"),
                )?,
                mcp_ids: changed_resources(
                    &current.mcp_ids,
                    "mcp",
                    parsed.flags.contains_key("mcps"),
                    &parsed.list_flag("mcps"),
                    parsed.flags.contains_key("remove-mcps"),
                    &parsed.list_flag("remove-mcps"),
                )?,
            };
            ops::json(&ops::agent::save(db, input, false)?)
        }
        ("agent", "skills") => {
            let locale = crate::app_locale::from_db(db);
            let genui = crate::commands::genui_enabled(db);
            ops::json(&ops::skill::builtin(locale, genui))
        }
        ("squad", "list") => ops::json(&ops::squad::list(db)?),
        ("squad", "get") => {
            let id = id.ok_or_else(|| tr!("缺少小队 id"))?;
            ops::json(&ops::squad::get(db, &id)?)
        }
        ("squad", "create") => {
            let name = parsed.flag(&["name"]).ok_or_else(|| tr!("缺少 --name"))?;
            let lead = parsed
                .flag(&["lead-id", "leader-id"])
                .ok_or_else(|| tr!("缺少 --lead-id"))?;
            let members = parsed.list_flag("member-ids");
            ops::json(&ops::squad::create(
                db,
                name,
                parsed.flag(&["description"]).unwrap_or(""),
                lead,
                members,
            )?)
        }
        ("squad", "update") => {
            let id = id.ok_or_else(|| tr!("缺少小队 id"))?;
            let current = ops::squad::get(db, &id)?;
            ops::json(&ops::squad::save(
                db,
                SquadInput {
                    id: Some(id),
                    name: parsed.flag(&["name"]).unwrap_or(&current.name).to_string(),
                    description: parsed
                        .flag(&["description"])
                        .unwrap_or(&current.description)
                        .to_string(),
                    instructions: parsed
                        .flag(&["instructions"])
                        .unwrap_or(&current.instructions)
                        .to_string(),
                    leader_agent_id: parsed
                        .flag(&["lead-id", "leader-id"])
                        .unwrap_or(&current.leader_agent_id)
                        .to_string(),
                    member_agent_ids: if parsed.flags.contains_key("member-ids") {
                        parsed.list_flag("member-ids")
                    } else {
                        current.member_agent_ids
                    },
                },
            )?)
        }
        ("squad", "member") => {
            let id = id.ok_or_else(|| tr!("缺少小队 id"))?;
            ops::json(&ops::squad::set_members(
                db,
                &id,
                parsed.list_flag("member-ids"),
            )?)
        }
        ("project", "list") => ops::json(&ops::project::list(db)?),
        ("project", "memory" | "remember") => {
            let id = id.ok_or_else(|| tr!("缺少需求 id"))?;
            if let Some(run) = run_id.as_deref().filter(|v| !v.is_empty()) {
                let session: String = db.query_row("SELECT session_id FROM agent_runs WHERE id=?1", [run], |row| row.get(0)).map_err(|e| e.to_string())?;
                if !crate::session::linked_project_ids(db, &session)?.contains(&id) {
                    return Err("Requirement outside current session".into());
                }
            }
            if verb == "memory" {
                return ops::json(&crate::project_memory::pages(db, &id)?);
            }
            ops::json(&crate::project_memory::save(
                db, &id, parsed.flag(&["name"]).unwrap_or("MEMORY.md"),
                parsed.flag(&["content"]).ok_or("Missing --content")?,
                parsed.flag(&["revision"]).unwrap_or(""),
            )?)
        }
        ("project", "get") => {
            let id = id.ok_or_else(|| tr!("缺少需求 id"))?;
            ops::json(&ops::project::get(db, &id)?)
        }
        ("project", "create") => ops::json(&ops::project::create(
            db,
            parsed.flag(&["name"]).ok_or_else(|| tr!("缺少 --name"))?,
            parsed.flag(&["description", "note"]).unwrap_or(""),
        )?),
        ("project", "update") => {
            let id = id.ok_or_else(|| tr!("缺少需求 id"))?;
            ops::json(&ops::project::update(
                db,
                &id,
                parsed.flag(&["name"]),
                parsed.flag(&["description", "note"]),
            )?)
        }
        ("workspace", "list") => {
            let rows = match parsed.flag(&["project", "project-id"]) {
                Some(project_id) => {
                    ops::require_project(db, project_id)?;
                    crate::commands::list_project_workspaces(db, project_id)?
                }
                None => crate::commands::list_workspaces(db)?,
            };
            ops::json(&rows)
        }
        ("workspace", "add") => add_workspace_cli(db, &parsed),
        ("workspace", "merge") => merge_workspace_cli(db, &parsed),
        ("workspace", "merge-leave") => leave_merge_cli(db, &parsed),
        ("automation", "list") => ops::json(&ops::automation::list(db)?),
        ("automation", "get") => {
            let id = id.ok_or_else(|| tr!("缺少自动化 id"))?;
            ops::json(&ops::automation::get(db, &id)?)
        }
        ("automation", "create") => create_automation(db, &parsed),
        ("automation", "update") => update_automation(db, &parsed),
        ("channel", "list") => {
            let rows = crate::channel::store::list_installations(db)?;
            ops::json(&rows.iter().map(channel_json).collect::<Vec<_>>())
        }
        ("channel", "get") => {
            let id = id.ok_or_else(|| tr!("缺少渠道 id"))?;
            let installation = crate::channel::store::get_installation(db, &id)?
                .ok_or_else(|| tr!("渠道不存在"))?;
            ops::json(&channel_json(&installation))
        }
        ("feishu", "send" | "send-checked") => {
            let handle = parsed.flag(&["to"]).ok_or_else(|| tr!("缺少 --to"))?;
            let text = parsed.flag(&["text"]).ok_or_else(|| tr!("缺少 --text"))?;
            let run_id = env::var("MULTARA_RUN_ID").map_err(|_| tr!("没有可发送的飞书收件人"))?;
            let expected = if verb == "send-checked" {
                Some((
                    parsed.flag(&["installation"]).ok_or_else(|| tr!("缺少 --installation"))?,
                    parsed.flag(&["open-id"]).ok_or_else(|| tr!("缺少 --open-id"))?,
                ))
            } else {
                None
            };
            crate::channel::feishu_send::send(db, &run_id, handle, text, expected)
        }
        ("channel", "enable") | ("channel", "disable") => {
            let id = id.ok_or_else(|| tr!("缺少渠道 id"))?;
            let enabled = verb == "enable";
            db.execute(
                "UPDATE channel_installations SET enabled=?1, updated_at=?2 WHERE id=?3",
                rusqlite::params![enabled as i64, chrono::Utc::now().to_rfc3339(), id],
            )
            .map_err(|error| error.to_string())?;
            ops::json(&serde_json::json!({ "id": id, "enabled": enabled }))
        }
        ("skill", "actions") => {
            let name = id.as_deref().ok_or("Missing skill name")?;
            let skill = name.strip_prefix("skill:multara:").unwrap_or(name);
            ops::json(&crate::executor::delegated_action::describe(
                db, &app_data_dir()?, skill, parsed.flag(&["agent"]),
            )?)
        }
        ("skill", "run") => {
            let skill = id.as_deref().ok_or("Missing skill name")?;
            let input = parsed.flag(&["input"]).ok_or("Missing --input JSON")?;
            crate::executor::delegated_action::skill_run(db, &app_data_dir()?, skill, input)
        }
        ("skill", "list") => ops::json(&ops::skill::list_scanned()),
        ("mcp", "list") => ops::json(&ops::skill::list_mcp()),
        ("skill", "get") => {
            let id = id.ok_or_else(|| tr!("缺少 skill id"))?;
            ops::json(&ops::skill::get(&id)?)
        }
        ("skill", "builtin") => {
            let locale = crate::app_locale::from_db(db);
            let genui = crate::commands::genui_enabled(db);
            ops::json(&ops::skill::builtin(locale, genui))
        }
        ("skill", "import") => Err(tr!(
            "第一期不支持 URL 导入。用 `multara skill list` 查看本机扫描结果。"
        )),
        ("runtime", "list") => ops::json(&runtime::detect()),
        ("session", "create" | "send" | "list" | "get" | "wait" | "stop") => {
            session_chat_cli(db, args, &parsed)
        }
        ("session", "reply") => Err(tr!(
            "session reply 已废弃。派活用 `multara session delegate --to <id> --brief \"…\"`，留言用 `multara session note --text \"…\"`。"
        )),
        ("session", "delegate") => session_ctl_call(
            "session.delegate",
            serde_json::json!({
                "to": parsed.flag(&["to"]),
                "brief": parsed.flag(&["brief"]),
                "after": parsed.flag(&["after"]),
            }),
        ),
        ("session", "reference") => session_ctl_call(
            "session.reference",
            serde_json::json!({
                "agent": parsed.flag(&["agent"]),
                "reason": parsed.flag(&["reason"]),
            }),
        ),
        ("session", "cancel") => session_ctl_call(
            "session.cancel",
            serde_json::json!({
                "delegation": parsed.flag(&["delegation"]),
            }),
        ),
        ("session", "discuss") => session_ctl_call(
            "session.discuss",
            serde_json::json!({
                "with": parsed.flag(&["with"]),
                "topic": parsed.flag(&["topic"]),
                "turns": parsed.flag(&["turns"]).and_then(|value| value.parse::<i64>().ok()),
            }),
        ),
        ("session", "next") => session_ctl_call(
            "session.next",
            serde_json::json!({
                "to": parsed.flag(&["to"]),
            }),
        ),
        ("session", "note") => session_ctl_call(
            "session.note",
            serde_json::json!({
                "text": parsed.flag(&["text"]),
            }),
        ),
        ("session", "history") => {
            let session_id = id
                .or_else(|| env::var("MULTARA_SESSION_ID").ok())
                .ok_or_else(|| tr!("缺少会话 id 或 MULTARA_SESSION_ID"))?;
            ops::json(&ops::skill::comment_history(db, &session_id)?)
        }
        ("session", "resume") => {
            let session_id = id
                .or_else(|| env::var("MULTARA_SESSION_ID").ok())
                .ok_or_else(|| tr!("缺少会话 id 或 MULTARA_SESSION_ID"))?;
            ops::json(&ops::session::resume(
                db,
                &session_id,
                parsed.flag(&["prompt"]),
            )?)
        }
        ("", _) => Err(help()),
        (resource, "") => Err(tr!(
            "缺少动词。试试 `multara {resource} --help`",
            resource = resource
        )),
        (resource, verb) => Err(tr!(
            "未知命令：multara {resource} {verb}",
            resource = resource,
            verb = verb
        )),
    }
}

fn session_chat_cli(
    db: &mut Connection,
    args: &[String],
    parsed: &ParsedArgs,
) -> Result<String, String> {
    use ops::cli_session as chat;

    let verb = parsed.positional.get(1).map(String::as_str).unwrap_or("");
    let allowed: &[&str] = match verb {
        "create" => &[
            "project",
            "project-id",
            "agent",
            "agent-id",
            "squad",
            "squad-id",
            "title",
            "message",
            "message-file",
            "empty",
            "mode",
            "attach",
            "request-id",
            "notify",
        ],
        "send" => &[
            "project",
            "project-id",
            "message",
            "message-file",
            "mode",
            "attach",
            "request-id",
            "notify",
            "if-busy",
        ],
        "list" => &["project", "project-id", "limit"],
        "get" => &["run", "limit"],
        "wait" => &["run", "timeout"],
        "stop" => &["run"],
        _ => unreachable!(),
    };
    let mut positional = Vec::new();
    let mut flags: HashMap<String, Vec<String>> = HashMap::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if is_flag(arg) {
            let raw = &arg[2..];
            let (name, inline) = match raw.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (raw, None),
            };
            if !allowed.contains(&name) {
                return Err(tr!("不支持的参数：--{name}", name = name));
            }
            let boolean = matches!(name, "empty" | "notify");
            let value = if boolean {
                if inline.is_some() {
                    return Err(tr!("不支持的参数：--{name}", name = raw));
                }
                "true".to_string()
            } else if let Some(value) = inline {
                value
            } else {
                index += 1;
                match args.get(index) {
                    Some(value) if !is_flag(value) => value.clone(),
                    _ => return Err(tr!("缺少参数值：--{name}", name = name)),
                }
            };
            let entry = flags.entry(name.to_string()).or_default();
            if !entry.is_empty() && !matches!(name, "attach" | "project" | "project-id") {
                return Err(tr!("参数重复：--{name}", name = name));
            }
            entry.push(value);
        } else {
            positional.push(arg.clone());
        }
        index += 1;
    }
    let flag = |names: &[&str]| -> Result<Option<String>, String> {
        let values: Vec<&String> = names
            .iter()
            .filter_map(|name| flags.get(*name))
            .flatten()
            .collect();
        if values.len() > 1 {
            return Err(tr!("参数重复：--{name}", name = names.join(" / --")));
        }
        Ok(values.first().map(|value| (*value).clone()))
    };
    let expected = if matches!(verb, "create" | "list") {
        2
    } else {
        3
    };
    if positional.len() != expected {
        if positional.len() < expected {
            return Err(tr!("缺少会话 id 或 MULTARA_SESSION_ID"));
        }
        return Err(tr!(
            "多余的参数：{value}",
            value = positional[expected..].join(" ")
        ));
    }
    let id = positional.get(2).map(String::as_str);
    let run_id = env::var("MULTARA_RUN_ID")
        .ok()
        .filter(|id| !id.trim().is_empty());
    let fallback_session = env::var("MULTARA_SESSION_ID").ok();
    let mut projects = flags.get("project").cloned().unwrap_or_default();
    projects.extend(flags.get("project-id").cloned().unwrap_or_default());

    let number = |name: &str, default: u64, min: u64, max: u64| -> Result<u64, String> {
        match flags.get(name).and_then(|values| values.first()) {
            None => Ok(default),
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|number| *number >= min && *number <= max)
                .ok_or_else(|| {
                    tr!(
                        "--{name} 必须是 {min} 到 {max} 之间的整数",
                        name = name,
                        min = min,
                        max = max
                    )
                }),
        }
    };

    match verb {
        "create" | "send" => {
            let caller = chat::caller(db, run_id.as_deref())?;
            let message = match (flag(&["message"])?, flag(&["message-file"])?) {
                (Some(_), Some(_)) => return Err(tr!("--message 和 --message-file 只能指定一个")),
                (Some(message), None) => Some(message),
                (None, Some(path)) => {
                    if let Some(caller) = caller.as_ref() {
                        if path != "-" {
                            if let crate::remote::permission::Principal::Channel { grant, .. } =
                                crate::remote::permission::run_principal(db, &caller.run_id)?
                            {
                                if !grant.read_files {
                                    return Err(tr!("这个集成用户不允许使用这个能力"));
                                }
                            }
                        }
                    }
                    Some(chat::read_message_file(db, caller.as_ref(), &path)?)
                }
                (None, None) => None,
            };
            let reject_busy = match flag(&["if-busy"])?.as_deref() {
                None | Some("queue") => false,
                Some("reject") => true,
                Some(_) => return Err(tr!("--if-busy 只能是 queue 或 reject")),
            };
            let mode = flag(&["mode"])?;
            let input = chat::Input {
                projects,
                agent: flag(&["agent", "agent-id"])?,
                squad: flag(&["squad", "squad-id"])?,
                title: flag(&["title"])?,
                message,
                empty: flags.contains_key("empty"),
                mode,
                attachments: flags.get("attach").cloned().unwrap_or_default(),
                request_id: flag(&["request-id"])?,
                notify: flags.contains_key("notify"),
                reject_busy,
            };
            let app_data = match env::var("MULTARA_APP_DATA") {
                Ok(dir) if env::var("MULTARA_DB").is_err() => PathBuf::from(dir),
                _ => app_data_dir()?,
            };
            let result = chat::write(
                db,
                run_id.as_deref(),
                fallback_session.as_deref(),
                id,
                &input,
                &app_data,
            )?;
            if result["duplicate"] != true {
                if let Ok(url) = env::var("MULTARA_CTL") {
                    let _ = crate::canvas_cli::post(
                        &url,
                        "session.changed",
                        &serde_json::json!({
                            "sessionId": result["sessionId"],
                            "runId": result["runId"],
                            "agentId": result["agentId"],
                            "sourceSessionId": result["sourceSessionId"],
                        }),
                        std::time::Duration::from_secs(3),
                    );
                }
            }
            ops::json(&result)
        }
        "list" => {
            let project = flag(&["project", "project-id"])?;
            ops::json(&chat::list(
                db,
                run_id.as_deref(),
                fallback_session.as_deref(),
                project.as_deref(),
                number("limit", 50, 1, 500)? as usize,
            )?)
        }
        "get" => {
            let selected = flag(&["run"])?;
            ops::json(&chat::get(
                db,
                run_id.as_deref(),
                id.unwrap_or_default(),
                selected.as_deref(),
                number("limit", 20, 0, 500)? as usize,
            )?)
        }
        "wait" => {
            let session_id = id.unwrap_or_default();
            if let Some(caller) = chat::caller(db, run_id.as_deref())? {
                if caller.session_id == session_id {
                    return Err(tr!("不能等待当前对话结束"));
                }
            }
            let timeout = std::time::Duration::from_secs(number("timeout", 60, 0, 600)?);
            let started = std::time::Instant::now();
            let initial = chat::get(
                db,
                run_id.as_deref(),
                session_id,
                flag(&["run"])?.as_deref(),
                0,
            )?;
            let selected = initial["run"]["id"].as_str().map(str::to_string);
            loop {
                let mut current =
                    chat::get(db, run_id.as_deref(), session_id, selected.as_deref(), 0)?;
                let done = current["run"].is_null() || current["run"]["done"] == true;
                if done || started.elapsed() >= timeout {
                    current["timedOut"] = serde_json::Value::Bool(!done);
                    if let Some(object) = current.as_object_mut() {
                        object.remove("messages");
                    }
                    return ops::json(&current);
                }
                std::thread::sleep(
                    std::time::Duration::from_millis(300)
                        .min(timeout.saturating_sub(started.elapsed())),
                );
            }
        }
        "stop" => {
            let session_id = id.unwrap_or_default();
            let selected = flag(&["run"])?;
            let targets =
                chat::stop_targets(db, run_id.as_deref(), session_id, selected.as_deref())?;
            chat::ensure_stop_scope(db, run_id.as_deref(), session_id, &targets)?;
            if targets.is_empty() {
                return ops::json(&serde_json::json!({
                    "sessionId": session_id,
                    "stoppedRunIds": [],
                }));
            }
            if let Ok(url) = env::var("MULTARA_CTL") {
                let value = crate::canvas_cli::post(
                    &url,
                    "session.stop-chat",
                    &serde_json::json!({ "sessionId": session_id, "runId": selected }),
                    std::time::Duration::from_secs(20),
                )?;
                if value["ok"] != true {
                    return Err(value["message"]
                        .as_str()
                        .unwrap_or("session.stop-chat")
                        .to_string());
                }
                return ops::json(&value["value"]);
            }
            if run_id.is_some() {
                return Err(tr!(
                    "没有可用的控制通道。这条命令只能在运行中的智能体里调用。"
                ));
            }
            chat::stop_external(db, session_id, &targets)?;
            ops::json(&serde_json::json!({
                "sessionId": session_id,
                "stoppedRunIds": targets,
            }))
        }
        _ => unreachable!(),
    }
}

fn session_ctl_call(method: &str, args: serde_json::Value) -> Result<String, String> {
    let url = env::var("MULTARA_CTL")
        .map_err(|_| tr!("没有可用的控制通道。这条命令只能在运行中的智能体里调用。"))?;
    let value = crate::canvas_cli::post(&url, method, &args, std::time::Duration::from_secs(20))
        .map_err(|message| tr!("连不上 Multara：{message}", message = message))?;
    if value.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
        return Err(value
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(method)
            .to_string());
    }
    ops::json(&value)
}

pub(crate) fn ensure_session_chat_write(
    db: &Connection,
    run_id: &str,
    verb: &str,
) -> Result<(), String> {
    ensure_write_allowed(db, Some(run_id), "session", verb)?;
    ensure_workflow_node_scope(db, Some(run_id), "session", verb)
}

fn ensure_write_allowed(
    db: &Connection,
    run_id: Option<&str>,
    resource: &str,
    verb: &str,
) -> Result<(), String> {
    const WRITE_COMMANDS: &[(&str, &str)] = &[
        ("task", "create"),
        ("task", "update"),
        ("task", "status"),
        ("task", "assign"),
        ("task", "comment"),
        ("agent", "create"),
        ("agent", "update"),
        ("squad", "create"),
        ("squad", "update"),
        ("squad", "member"),
        ("project", "create"),
        ("project", "update"),
        ("project", "remember"),
        ("workspace", "add"),
        ("workspace", "merge"),
        ("workspace", "merge-leave"),
        ("automation", "create"),
        ("automation", "update"),
        ("channel", "enable"),
        ("channel", "disable"),
        ("session", "resume"),
        ("session", "create"),
        ("session", "send"),
        ("session", "stop"),
        ("node", "output"),
        ("node", "next"),
        ("node", "fail"),
        ("workflow", "run"),
        ("workflow", "create"),
        ("workflow", "rename"),
        ("workflow", "delete"),
        ("workflow", "enable"),
        ("workflow", "disable"),
        ("workflow", "publish"),
        ("workflow", "duplicate"),
        ("workflow", "node"),
        ("workflow", "edge"),
        ("workflow", "input"),
    ];
    if !WRITE_COMMANDS.contains(&(resource, verb)) {
        return Ok(());
    }
    let Some(run_id) = run_id else {
        return Ok(());
    };
    let mode: Option<String> = db
        .query_row("SELECT mode FROM agent_runs WHERE id=?1", [run_id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|error| error.to_string())?;
    if mode.as_deref() == Some("plan") {
        return Err(tr!(
            "规划模式下不能执行写命令：multara {resource} {verb}",
            resource = resource,
            verb = verb
        ));
    }
    Ok(())
}

/// 工作流节点会话只能提交本节点的输出。任务写入要节点勾了「允许创建子任务」才放行。
fn ensure_workflow_node_scope(
    db: &Connection,
    run_id: Option<&str>,
    resource: &str,
    verb: &str,
) -> Result<(), String> {
    let Some(run_id) = run_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return Ok(());
    };
    let session_id: Option<String> = db
        .query_row(
            "SELECT session_id FROM agent_runs WHERE id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    let Some(session_id) = session_id.filter(|id| id.starts_with(crate::workflow::WF_NODE_PREFIX))
    else {
        return Ok(());
    };
    if resource == "node" {
        return Ok(());
    }
    let foreign = matches!(
        (resource, verb),
        (
            "task",
            "create" | "update" | "status" | "assign" | "comment"
        ) | ("agent", "create" | "update")
            | ("squad", "create" | "update" | "member")
            | ("project", "create" | "update" | "remember")
            | ("workspace", "add" | "merge" | "merge-leave")
            | ("automation", "create" | "update")
            | ("channel", "enable" | "disable")
            | ("session", "resume")
            | ("session", "create")
            | ("session", "send")
            | ("session", "stop")
            | ("session", "reply")
            | ("session", "delegate")
            | ("session", "reference")
            | ("session", "cancel")
            | ("session", "discuss")
            | ("session", "next")
            | ("session", "note")
            | (
                "workflow",
                "run"
                    | "create"
                    | "rename"
                    | "delete"
                    | "enable"
                    | "disable"
                    | "publish"
                    | "duplicate"
                    | "node"
                    | "edge"
                    | "input"
            )
            | ("feishu", "send" | "send-checked")
            | ("canvas", _)
    );
    if !foreign {
        return Ok(());
    }
    if resource == "task" && node_allows_tasks(db, &session_id)? {
        return Ok(());
    }
    if resource == "task" {
        return Err(tr!("这个工作流节点没有允许创建或修改任务"));
    }
    Err(tr!("工作流节点不能操作这项功能"))
}

fn node_allows_tasks(db: &Connection, session_id: &str) -> Result<bool, String> {
    let Some(node_run) = crate::workflow::store::node_run_by_session(db, session_id)? else {
        return Ok(false);
    };
    let run = crate::workflow::store::run(db, &node_run.run_id)?;
    let def = crate::workflow::store::definition(db, &run.workflow_id, run.version)?;
    let Some(node) = def.node(&node_run.node_id) else {
        return Ok(false);
    };
    Ok(
        serde_json::from_value::<crate::workflow::model::AgentConfig>(node.config.clone())
            .map(|config| config.allow_task_commands)
            .unwrap_or(false),
    )
}

fn merge_workspace_cli(db: &mut Connection, parsed: &ParsedArgs) -> Result<String, String> {
    let target = parsed
        .flag(&["into", "target"])
        .ok_or_else(|| tr!("缺少 --into"))?
        .to_string();
    let workspace_id = match parsed.flag(&["workspace", "workspace-id"]) {
        Some(id) => id.to_string(),
        None => default_merge_workspace(db)?,
    };
    let session_id = env::var("MULTARA_SESSION_ID").map_err(|_| tr!("只能在当前聊天里发起合并"))?;
    let (chat_target_type, chat_target_id): (String, String) = db
        .query_row(
            "SELECT target_type, target_id FROM chat_sessions WHERE id=?1",
            [session_id.trim()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| tr!("当前聊天不存在"))?;
    let result = crate::merge_flow::merge_into_branch_blocking(
        db,
        &app_data_dir()?,
        crate::merge_flow::MergeIntoInput {
            workspace_id,
            target,
            push: parsed.flags.contains_key("push"),
            chat_target_type,
            chat_target_id,
            skip_verify: parsed.flags.contains_key("skip-verify"),
        },
    )?;
    ops::json(&result)
}

fn leave_merge_cli(db: &mut Connection, parsed: &ParsedArgs) -> Result<String, String> {
    let ids = match parsed.flag(&["id", "merge"]) {
        Some(id) => vec![id.to_string()],
        None => resolving_merges_for_session(db)?,
    };
    if ids.is_empty() {
        return Err(tr!("没有进行中的合并"));
    }
    let mut left = Vec::new();
    let mut pending = Vec::new();
    for id in ids {
        match crate::merge_flow::leave_merge_blocking(db, &id) {
            Ok(()) => left.push(id),
            Err(error) => pending.push(serde_json::json!({ "id": id, "error": error })),
        }
    }
    if left.is_empty() {
        let message = pending
            .iter()
            .filter_map(|item| item.get("error").and_then(|value| value.as_str()))
            .collect::<Vec<_>>()
            .join("\n");
        return Err(if message.is_empty() {
            tr!("没有进行中的合并")
        } else {
            message
        });
    }
    ops::json(&serde_json::json!({ "left": left, "pending": pending }))
}

fn resolving_merges_for_session(db: &Connection) -> Result<Vec<String>, String> {
    let session_id =
        env::var("MULTARA_SESSION_ID").map_err(|_| tr!("只能在当前聊天里回到原来的工作区"))?;
    let project_ids = crate::session::linked_project_ids(db, session_id.trim())?;
    let mut ids = Vec::new();
    for project_id in project_ids {
        let mut statement = db
            .prepare(
                "SELECT id FROM merge_sessions
                 WHERE project_id=?1 AND status='resolving'
                 ORDER BY created_at",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([project_id], |row| row.get::<_, String>(0))
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        ids.extend(rows);
    }
    Ok(ids)
}

fn default_merge_workspace(db: &Connection) -> Result<String, String> {
    let session_id = env::var("MULTARA_SESSION_ID").map_err(|_| tr!("只能在当前聊天里发起合并"))?;
    let project_ids = crate::session::linked_project_ids(db, session_id.trim())?;
    let mut ids = Vec::new();
    for project_id in project_ids {
        let mut statement = db
            .prepare(
                "SELECT id FROM workspaces
                 WHERE project_id=?1 AND session_id IS NULL
                 ORDER BY created_at",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([project_id], |row| row.get::<_, String>(0))
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        ids.extend(rows);
    }
    match ids.len() {
        1 => Ok(ids.remove(0)),
        0 => Err(tr!("当前需求没有可合并的工作区")),
        _ => Err(tr!(
            "当前需求有多个工作区，请指定 --workspace。可选：{ids}",
            ids = ids.join(", ")
        )),
    }
}

fn add_workspace_cli(db: &Connection, parsed: &ParsedArgs) -> Result<String, String> {
    let project_id = parsed
        .flag(&["project-id", "project"])
        .ok_or_else(|| tr!("缺少 --project"))?;
    let path = parsed.flag(&["path"]).ok_or_else(|| tr!("缺少 --path"))?;
    let mode = parsed.flag(&["mode"]).unwrap_or("worktree-new");
    ops::require_project(db, project_id)?;
    let git_command = crate::commands::setting_value(db, "gitExecutable", "git");
    let candidates = crate::workspace::discover(path, &git_command)?;
    if candidates.len() != 1 {
        let listed = candidates
            .iter()
            .map(|item| item.path.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        return Err(tr!(
            "这个目录里有多个仓库，请分别传入其中一个路径：\n{listed}",
            listed = listed
        ));
    }
    let candidate = &candidates[0];
    let (storage_mode, create_branch, checkout_name, base_ref) = match mode {
        "current" | "direct" => ("direct", false, None, None),
        "worktree-existing" | "existing" => {
            if candidate.kind != "git" {
                return Err(tr!("普通文件夹不能迁出 Worktree，请改用 --mode current"));
            }
            let branch = parsed
                .flag(&["branch"])
                .filter(|name| !name.trim().is_empty())
                .ok_or_else(|| tr!("迁出已有分支需要 --branch"))?;
            ("isolated", false, Some(branch), Some(branch))
        }
        "worktree-new" | "new" => {
            if candidate.kind != "git" {
                return Err(tr!("普通文件夹不能新建 Worktree，请改用 --mode current"));
            }
            let branch = parsed
                .flag(&["branch"])
                .filter(|name| !name.trim().is_empty())
                .ok_or_else(|| tr!("新建 Worktree 需要 --branch"))?;
            let base = parsed.flag(&["base", "base-ref"]).unwrap_or("HEAD");
            ("isolated", true, Some(branch), Some(base))
        }
        _ => {
            return Err(tr!(
                "--mode 只能是 worktree-new、worktree-existing 或 current"
            ))
        }
    };
    let configured = db
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'isolationRoot'",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap_or_default();
    let prepared = crate::workspace::prepare(
        &app_data_dir()?,
        project_id,
        &candidate.path,
        storage_mode,
        crate::commands::expand_user_path(&configured),
        &git_command,
        base_ref,
        checkout_name,
        create_branch,
    )?;
    let workspace =
        crate::commands::commit_workspace(db, prepared, &git_command, create_branch, base_ref)?;
    ops::json(&workspace)
}

fn create_automation(db: &mut Connection, parsed: &ParsedArgs) -> Result<String, String> {
    if parsed.flag(&["mode"]) == Some("plan") {
        return Err(tr!("自动化不支持规划模式"));
    }
    let name = parsed.flag(&["name"]).ok_or_else(|| tr!("缺少 --name"))?;
    let agent_id = parsed
        .flag(&["agent-id", "assignee", "assignee-id"])
        .ok_or_else(|| tr!("缺少 --agent-id"))?;
    let prompt = parsed
        .flag(&["prompt"])
        .ok_or_else(|| tr!("缺少 --prompt"))?;
    let project_id = parsed
        .flag(&["project-id", "project"])
        .ok_or_else(|| tr!("缺少 --project-id"))?;
    ops::require_agent(db, agent_id)?;
    ops::require_project(db, project_id)?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = chrono::Utc::now().to_rfc3339();
    let enabled = parsed
        .flag(&["enabled"])
        .map(|value| value != "false")
        .unwrap_or(true);
    let schedule = parsed
        .flag(&["schedule"])
        .map(|expression| {
            let timezone = parsed.flag(&["timezone"]).unwrap_or(DEFAULT_TIMEZONE);
            next_schedule_run(expression, timezone)
                .map(|next_run_at| (expression, timezone, next_run_at))
        })
        .transpose()?;
    // 与界面保存的计划自动化一致：automations 记 interval，真正的计划在触发器行里。
    let trigger_type = if schedule.is_some() {
        "interval"
    } else {
        "manual"
    };
    let transaction = db.transaction().map_err(|error| error.to_string())?;
    transaction
        .execute(
            "INSERT INTO automations
             (id, name, project_id, target_type, target_id, prompt, trigger_type,
              interval_minutes, event_name, enabled, last_run_at, created_at)
             VALUES (?1, ?2, ?3, 'agent', ?4, ?5, ?6, NULL, NULL, ?7, NULL, ?8)",
            rusqlite::params![
                id,
                name,
                project_id,
                agent_id,
                prompt,
                trigger_type,
                enabled,
                now
            ],
        )
        .map_err(|error| error.to_string())?;
    if let Some((expression, timezone, next_run_at)) = schedule {
        transaction
            .execute(
                "INSERT INTO automation_triggers
                 (id, automation_id, kind, enabled, cron_expression, timezone, next_run_at, created_at)
                 VALUES (?1, ?2, 'schedule', ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    uuid::Uuid::new_v4().to_string(),
                    id,
                    enabled,
                    expression.trim(),
                    timezone,
                    next_run_at,
                    now
                ],
            )
            .map_err(|error| error.to_string())?;
    }
    transaction.commit().map_err(|error| error.to_string())?;
    ops::json(&ops::automation::get(db, &id)?)
}

fn update_automation(db: &mut Connection, parsed: &ParsedArgs) -> Result<String, String> {
    if parsed.flag(&["mode"]) == Some("plan") {
        return Err(tr!("自动化不支持规划模式"));
    }
    let id = parsed
        .positional
        .get(2)
        .ok_or_else(|| tr!("缺少自动化 id"))?;
    let _ = ops::automation::get(db, id)?;
    let mut changed = false;
    if let Some(name) = parsed.flag(&["name"]) {
        if name.trim().is_empty() {
            return Err(tr!("自动化名称和任务内容不能为空"));
        }
        db.execute(
            "UPDATE automations SET name=?1 WHERE id=?2",
            rusqlite::params![name, id],
        )
        .map_err(|error| error.to_string())?;
        changed = true;
    }
    if let Some(prompt) = parsed.flag(&["prompt"]) {
        if prompt.trim().is_empty() {
            return Err(tr!("自动化名称和任务内容不能为空"));
        }
        db.execute(
            "UPDATE automations SET prompt=?1 WHERE id=?2",
            rusqlite::params![prompt, id],
        )
        .map_err(|error| error.to_string())?;
        changed = true;
    }
    if let Some(agent_id) = parsed.flag(&["agent-id", "assignee", "assignee-id"]) {
        ops::require_agent(db, agent_id)?;
        db.execute(
            "UPDATE automations SET target_type='agent', target_id=?1 WHERE id=?2",
            rusqlite::params![agent_id, id],
        )
        .map_err(|error| error.to_string())?;
        changed = true;
    }
    if let Some(project_id) = parsed.flag(&["project-id", "project"]) {
        ops::require_project(db, project_id)?;
        db.execute(
            "UPDATE automations SET project_id=?1 WHERE id=?2",
            rusqlite::params![project_id, id],
        )
        .map_err(|error| error.to_string())?;
        changed = true;
    }
    if let Some(enabled) = parsed.flag(&["enabled"]) {
        db.execute(
            "UPDATE automations SET enabled=?1 WHERE id=?2",
            rusqlite::params![enabled != "false", id],
        )
        .map_err(|error| error.to_string())?;
        changed = true;
    }
    let schedule = parsed.flag(&["schedule"]);
    if schedule.is_none() && parsed.flags.contains_key("manual") {
        db.execute(
            "UPDATE automations SET trigger_type='manual', interval_minutes=NULL WHERE id=?1",
            [id],
        )
        .map_err(|error| error.to_string())?;
        db.execute(
            "DELETE FROM automation_triggers WHERE automation_id=?1 AND kind='schedule'",
            [id],
        )
        .map_err(|error| error.to_string())?;
        changed = true;
    }
    if let Some(expression) = schedule {
        let timezone = parsed.flag(&["timezone"]).unwrap_or(DEFAULT_TIMEZONE);
        let next_run_at = next_schedule_run(expression, timezone)?;
        let enabled: bool = db
            .query_row("SELECT enabled FROM automations WHERE id=?1", [id], |row| {
                row.get(0)
            })
            .map_err(|error| error.to_string())?;
        db.execute(
            "UPDATE automations SET trigger_type='interval' WHERE id=?1",
            [id],
        )
        .map_err(|error| error.to_string())?;
        db.execute(
            "DELETE FROM automation_triggers WHERE automation_id=?1 AND kind='schedule'",
            [id],
        )
        .map_err(|error| error.to_string())?;
        db.execute(
            "INSERT INTO automation_triggers
             (id, automation_id, kind, enabled, cron_expression, timezone, next_run_at, created_at)
             VALUES (?1, ?2, 'schedule', ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                uuid::Uuid::new_v4().to_string(),
                id,
                enabled,
                expression.trim(),
                timezone,
                next_run_at,
                chrono::Utc::now().to_rfc3339()
            ],
        )
        .map_err(|error| error.to_string())?;
        changed = true;
    }
    if !changed {
        return Err(tr!("没有要修改的字段"));
    }
    ops::json(&ops::automation::get(db, id)?)
}

const DEFAULT_TIMEZONE: &str = "UTC";

/// `--schedule` 是 5 字段 Cron（分 时 日 月 周），按 `--timezone`（IANA，默认 UTC）推算首次运行。
fn next_schedule_run(expression: &str, timezone: &str) -> Result<String, String> {
    use std::str::FromStr;
    let timezone =
        chrono_tz::Tz::from_str(timezone).map_err(|_| tr!("--timezone 需要 IANA 时区"))?;
    let schedule = cron::Schedule::from_str(&format!("0 {}", expression.trim()))
        .map_err(|error| tr!("--schedule 需要 5 字段 Cron 表达式：{error}", error = error))?;
    schedule
        .after(&chrono::Utc::now().with_timezone(&timezone))
        .next()
        .map(|next| next.with_timezone(&chrono::Utc).to_rfc3339())
        .ok_or_else(|| tr!("Cron 无法计算下一次运行时间"))
}

fn description_from(parsed: &ParsedArgs) -> Result<String, String> {
    if let Some(text) = parsed.flag(&["description"]) {
        return Ok(text.to_string());
    }
    description_file(parsed)
}

fn description_file(parsed: &ParsedArgs) -> Result<String, String> {
    let path = parsed
        .flag(&["description-file"])
        .ok_or_else(|| tr!("缺少 --description 或 --description-file"))?;
    ensure_description_file_allowed(path)?;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| {
            file.take(MAX_DESCRIPTION_FILE_BYTES + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| tr!("读取 description-file 失败：{error}", error = error))?;
    if bytes.len() as u64 > MAX_DESCRIPTION_FILE_BYTES {
        return Err(tr!(
            "description-file 超过 {size} KB",
            size = MAX_DESCRIPTION_FILE_BYTES / 1024
        ));
    }
    String::from_utf8(bytes)
        .map_err(|error| tr!("读取 description-file 失败：{error}", error = error))
}

const MAX_DESCRIPTION_FILE_BYTES: u64 = 1024 * 1024;

/// 描述内容之后能通过 `task get` 读出来，所以只允许读当前目录（智能体的工作区）和系统临时目录里的文件，
/// 不能拿它去读 `~/.ssh/*` 之类的任意路径。
fn ensure_description_file_allowed(path: &str) -> Result<(), String> {
    let target = fs::canonicalize(path)
        .map_err(|error| tr!("读取 description-file 失败：{error}", error = error))?;
    let allowed = [env::current_dir().ok(), Some(env::temp_dir())]
        .into_iter()
        .flatten()
        .filter_map(|root| fs::canonicalize(root).ok())
        .any(|root| target.starts_with(root));
    if allowed {
        Ok(())
    } else {
        Err(tr!("description-file 只能位于当前目录或系统临时目录内"))
    }
}

fn open_db() -> Result<Connection, String> {
    let path = db_path()?;
    let db = database::open_file_light(&path)?;
    crate::app_locale::refresh_from_db(&db);
    Ok(db)
}

fn app_data_dir() -> Result<PathBuf, String> {
    Ok(db_path()?
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf())
}

pub fn db_path() -> Result<PathBuf, String> {
    if let Ok(path) = env::var("MULTARA_DB") {
        return Ok(PathBuf::from(path));
    }
    if let Ok(dir) = env::var("MULTARA_APP_DATA") {
        return Ok(PathBuf::from(dir).join("multara.sqlite3"));
    }
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .ok_or_else(|| tr!("无法确定主目录，请设置 MULTARA_DB"))?;
    let mut path = PathBuf::from(home);
    if cfg!(target_os = "macos") {
        path.push("Library/Application Support/com.multara.desktop/multara.sqlite3");
    } else if cfg!(windows) {
        path.push("AppData/Roaming/com.multara.desktop/multara.sqlite3");
    } else {
        path.push(".local/share/com.multara.desktop/multara.sqlite3");
    }
    Ok(path)
}

pub fn ensure_shim(app_data_dir: &std::path::Path) -> PathBuf {
    let bin_dir = app_data_dir.join("bin");
    let _ = fs::create_dir_all(&bin_dir);
    let dest = bin_dir.join(if cfg!(windows) {
        "multara.exe"
    } else {
        "multara"
    });
    if let Some(source) = cli_binary_source() {
        install_cli_binary(&source, &dest);
    }
    bin_dir
}

/// 给智能体用的 CLI。独立的 `multara-cli` 比当前进程旧时，不能再拿去覆盖。
/// 旧二进制打开数据库时会把正在运行的任务标成失败。
fn cli_binary_source() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    match sidecar_path() {
        Some(sidecar) if !binary_is_older(&sidecar, &exe) => Some(sidecar),
        _ => Some(exe),
    }
}

fn binary_is_older(candidate: &std::path::Path, than: &std::path::Path) -> bool {
    let candidate_mtime = fs::metadata(candidate)
        .and_then(|meta| meta.modified())
        .ok();
    let than_mtime = fs::metadata(than).and_then(|meta| meta.modified()).ok();
    match (candidate_mtime, than_mtime) {
        (Some(candidate_mtime), Some(than_mtime)) => candidate_mtime < than_mtime,
        _ => true,
    }
}

fn install_cli_binary(source: &std::path::Path, dest: &std::path::Path) {
    let Ok(meta) = fs::metadata(source) else {
        return;
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|time| time.as_secs())
        .unwrap_or(0);
    let stamp = dest.with_extension("stamp");
    let key = format!("{}:{}:{modified}", source.display(), meta.len());
    if dest.is_file() && fs::read_to_string(&stamp).ok().as_deref() == Some(key.as_str()) {
        return;
    }
    // 先写同目录临时文件再改名：正在执行的旧 CLI 保留原 inode，并发 exec 不会撞上半截文件。
    let staging = dest.with_extension(format!("{}.tmp", process::id()));
    if fs::copy(source, &staging).is_err() {
        let _ = fs::remove_file(&staging);
        return;
    }
    if fs::rename(&staging, dest).is_err() {
        let _ = fs::remove_file(&staging);
        return;
    }
    let _ = fs::write(stamp, key);
}

pub fn sidecar_path() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let dir = exe.parent()?;
    for name in ["multara-cli", "multara-cli.exe"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn path_env(bin_dir: &std::path::Path) -> String {
    let prefix = bin_dir.to_string_lossy();
    let rest = runtime::augmented_path_env();
    let rest = rest.to_string_lossy();
    if rest.is_empty() {
        return prefix.into_owned();
    }
    if cfg!(windows) {
        format!("{prefix};{rest}")
    } else {
        format!("{prefix}:{rest}")
    }
}

struct ParsedArgs {
    positional: Vec<String>,
    flags: HashMap<String, String>,
}

impl ParsedArgs {
    fn flag(&self, names: &[&str]) -> Option<&str> {
        names
            .iter()
            .find_map(|name| self.flags.get(*name).map(String::as_str))
    }

    fn list_flag(&self, name: &str) -> Vec<String> {
        self.flags
            .get(name)
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn parse_args(args: &[String]) -> ParsedArgs {
    let mut positional = Vec::new();
    let mut flags = HashMap::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if let Some(name) = arg.strip_prefix("--").filter(|_| is_flag(arg)) {
            if let Some(value) = args.get(index + 1).filter(|item| !is_flag(item)) {
                flags.insert(name.to_string(), value.clone());
                index += 2;
                continue;
            }
            flags.insert(name.to_string(), "true".to_string());
            index += 1;
            continue;
        }
        positional.push(arg.clone());
        index += 1;
    }
    ParsedArgs { positional, flags }
}

/// 只有 `--名字` 才是标志；`-x`、`- 列表项`、`---` 这类都是值。
fn is_flag(arg: &str) -> bool {
    arg.strip_prefix("--")
        .and_then(|name| name.chars().next())
        .is_some_and(|first| first.is_ascii_alphabetic())
}

fn changed_resources(
    current: &[String],
    kind: &str,
    add: bool,
    add_tokens: &[String],
    remove: bool,
    remove_tokens: &[String],
) -> Result<Vec<String>, String> {
    let mut ids = current.to_vec();
    if add {
        for id in resolve_resources(kind, add_tokens)? {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    if remove {
        let gone = resolve_resources(kind, remove_tokens)?;
        ids.retain(|id| !gone.contains(id));
    }
    Ok(ids)
}

fn resolve_resources(kind: &str, tokens: &[String]) -> Result<Vec<String>, String> {
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let scanned = crate::resources::scan();
    let mut ids = Vec::new();
    for token in tokens {
        let id = resolve_resource(&scanned, kind, token)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

fn resolve_resource(
    resources: &[crate::models::GlobalResource],
    kind: &str,
    token: &str,
) -> Result<String, String> {
    let token = token.trim();
    let pool: Vec<_> = resources.iter().filter(|item| item.kind == kind).collect();
    if let Some(found) = pool.iter().find(|item| item.id == token) {
        return Ok(found.id.clone());
    }
    if let Some((owner, name)) = token.rsplit_once(':') {
        let matched: Vec<_> = pool
            .iter()
            .copied()
            .filter(|item| item.owner == owner && item.name == name)
            .collect();
        if matched.len() == 1 {
            return Ok(matched[0].id.clone());
        }
        if matched.len() > 1 {
            return Err(ambiguous_resource(kind, token, &matched));
        }
    }
    let matched: Vec<_> = pool
        .iter()
        .copied()
        .filter(|item| item.name == token)
        .collect();
    if matched.len() == 1 {
        return Ok(matched[0].id.clone());
    }
    if matched.is_empty() {
        return Err(tr!("找不到 {kind}：{name}", kind = kind, name = token));
    }
    Err(ambiguous_resource(kind, token, &matched))
}

fn ambiguous_resource(
    kind: &str,
    token: &str,
    matched: &[&crate::models::GlobalResource],
) -> String {
    let ids = matched
        .iter()
        .map(|item| item.id.as_str())
        .collect::<Vec<_>>()
        .join("、");
    tr!(
        "找到多个 {kind}「{name}」，请改用完整 id：{ids}",
        kind = kind,
        name = token,
        ids = ids
    )
}

fn channel_json(installation: &crate::channel::Installation) -> serde_json::Value {
    serde_json::json!({
        "id": installation.id,
        "channelType": installation.channel_type,
        "name": installation.name,
        "targetType": installation.target_type,
        "targetId": installation.target_id,
        "projectId": installation.project_id,
        "appId": installation.config.app_id,
        "region": installation.config.region(),
        "botName": installation.config.bot_name,
        "groupEnabled": installation.config.group_enabled,
        "enabled": installation.enabled,
        "status": installation.status,
        "lastError": installation.last_error,
    })
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{execute, resolve_resource};
    use crate::database;
    use crate::models::GlobalResource;

    fn resource(kind: &'static str, owner: &str, name: &str) -> GlobalResource {
        GlobalResource {
            id: format!("{kind}:{owner}:{name}"),
            kind,
            owner: owner.into(),
            scope: "global",
            source_label: owner.into(),
            name: name.into(),
            description: String::new(),
            source_path: String::new(),
            enabled: true,
            updated_at: String::new(),
            transport: String::new(),
            summary: String::new(),
            needs_auth: false,
            config_status: String::new(),
        }
    }

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        database::migrate(&db).unwrap();
        database::seed(&db).unwrap();
        db
    }

    #[test]
    fn resolve_resource_by_name_owner_or_id() {
        let resources = vec![
            resource("skill", "cursor", "fsw-repo-catalog"),
            resource("skill", "multara", "shared"),
            resource("skill", "cursor", "shared"),
            resource("mcp", "cursor", "feishu-project"),
        ];
        assert_eq!(
            resolve_resource(&resources, "skill", "fsw-repo-catalog").unwrap(),
            "skill:cursor:fsw-repo-catalog"
        );
        assert_eq!(
            resolve_resource(&resources, "mcp", "cursor:feishu-project").unwrap(),
            "mcp:cursor:feishu-project"
        );
        assert_eq!(
            resolve_resource(&resources, "skill", "skill:cursor:shared").unwrap(),
            "skill:cursor:shared"
        );
        assert!(resolve_resource(&resources, "skill", "shared").is_err());
        assert!(resolve_resource(&resources, "mcp", "missing").is_err());
    }

    #[test]
    fn task_create_todo_json_contains_id_and_run() {
        let mut db = db();
        let json = execute(
            &[
                "task".into(),
                "create".into(),
                "--title".into(),
                "整理目标".into(),
                "--description".into(),
                "列出当前目标并建成任务".into(),
                "--assignee".into(),
                "miku".into(),
                "--status".into(),
                "todo".into(),
            ],
            &mut db,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let id = value["id"].as_str().expect("id");
        assert!(!id.is_empty());
        let count: u32 = db
            .query_row("SELECT COUNT(*) FROM agent_runs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn opening_the_cli_database_keeps_live_runs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multara.sqlite3");
        {
            let db = database::open_file(&path).unwrap();
            db.execute(
                "INSERT INTO agent_runs
                 (id, session_id, agent_id, runtime_id, assignment, status, created_at, started_at)
                 VALUES ('live', 'welcome', 'miku', 'cursor', 'task', 'running',
                         '2026-09-23T00:00:00Z', '2026-09-23T00:00:00Z')",
                [],
            )
            .unwrap();
        }
        let db = database::open_file(&path).unwrap();
        let (status, completed_at): (String, Option<String>) = db
            .query_row(
                "SELECT status, completed_at FROM agent_runs WHERE id='live'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "running");
        assert!(completed_at.is_none());
    }

    #[test]
    fn task_create_backlog_does_not_enqueue() {
        let mut db = db();
        execute(
            &[
                "task".into(),
                "create".into(),
                "--title".into(),
                "以后再说".into(),
                "--description".into(),
                "先记下来".into(),
                "--status".into(),
                "backlog".into(),
            ],
            &mut db,
        )
        .unwrap();
        let count: u32 = db
            .query_row("SELECT COUNT(*) FROM agent_runs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn session_resume_enqueues_the_saved_cursor_chat() {
        let mut db = db();
        db.execute("UPDATE agents SET runtime_id='cursor' WHERE id='miku'", [])
            .unwrap();
        crate::conversation::save_id(&db, "welcome", "miku", "cursor", "chat-old").unwrap();
        let json = execute(
            &["session".into(), "resume".into(), "welcome".into()],
            &mut db,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["conversationId"], "chat-old");
        assert_eq!(value["runtimeId"], "cursor");
        assert_eq!(value["assignment"], "继续");
        let status: String = db
            .query_row("SELECT status FROM agent_runs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(status, "queued");
        assert_eq!(
            crate::conversation::load_id(&db, "welcome", "miku", "cursor")
                .unwrap()
                .as_deref(),
            Some("chat-old")
        );
    }

    #[test]
    fn flag_values_may_start_with_a_dash() {
        let parsed = super::parse_args(&[
            "task".into(),
            "create".into(),
            "--description".into(),
            "- 第一项".into(),
            "--title".into(),
            "-h".into(),
            "--prompt".into(),
            "---".into(),
            "--enabled".into(),
            "--name".into(),
            "x".into(),
        ]);
        assert_eq!(parsed.flag(&["description"]), Some("- 第一项"));
        assert_eq!(parsed.flag(&["title"]), Some("-h"));
        assert_eq!(parsed.flag(&["prompt"]), Some("---"));
        assert_eq!(parsed.flag(&["enabled"]), Some("true"));
        assert_eq!(parsed.flag(&["name"]), Some("x"));
        assert_eq!(parsed.positional, ["task", "create"]);
    }

    #[test]
    fn short_help_only_counts_as_the_first_argument() {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        super::run_args(&["-h".into()], &mut stdout, &mut stderr).unwrap();
        assert!(String::from_utf8_lossy(&stderr).contains("用法"));
        assert!(stdout.is_empty());
    }

    #[test]
    fn workspace_add_keeps_a_plain_folder_on_its_real_path() {
        let mut db = db();
        let created = execute(
            &[
                "project".into(),
                "create".into(),
                "--name".into(),
                "需求".into(),
            ],
            &mut db,
        )
        .unwrap();
        let project_id = serde_json::from_str::<serde_json::Value>(&created).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let dir = tempfile::tempdir().unwrap();
        let added = execute(
            &[
                "workspace".into(),
                "add".into(),
                "--project".into(),
                project_id.clone(),
                "--path".into(),
                dir.path().display().to_string(),
                "--mode".into(),
                "current".into(),
            ],
            &mut db,
        )
        .unwrap();
        let workspace: serde_json::Value = serde_json::from_str(&added).unwrap();
        assert_eq!(workspace["projectId"], project_id);
        assert_eq!(workspace["isolationMode"], "direct");
        assert_eq!(workspace["kind"], "folder");
        let listed = execute(
            &[
                "workspace".into(),
                "list".into(),
                "--project".into(),
                project_id,
            ],
            &mut db,
        )
        .unwrap();
        let rows: serde_json::Value = serde_json::from_str(&listed).unwrap();
        assert_eq!(rows.as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn workspace_add_rejects_a_new_worktree_without_a_branch_name() {
        let mut db = db();
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .arg("init")
            .status()
            .unwrap();
        assert!(status.success());
        db.execute(
            "INSERT INTO projects (id, name, created_at, opened_at) VALUES ('p', 'P', 'now', 'now')",
            [],
        )
        .unwrap();
        let error = execute(
            &[
                "workspace".into(),
                "add".into(),
                "--project".into(),
                "p".into(),
                "--path".into(),
                dir.path().display().to_string(),
                "--mode".into(),
                "worktree-new".into(),
            ],
            &mut db,
        )
        .unwrap_err();
        assert!(error.contains("--branch"), "{error}");
    }

    #[test]
    fn automation_schedule_creates_a_due_trigger() {
        let mut db = db();
        db.execute(
            "INSERT INTO projects (id, name, created_at, opened_at) VALUES ('p', 'P', 'now', 'now')",
            [],
        )
        .unwrap();
        let args = |schedule: &str| -> Vec<String> {
            [
                "automation",
                "create",
                "--name",
                "日报",
                "--agent-id",
                "miku",
                "--prompt",
                "写日报",
                "--project-id",
                "p",
                "--schedule",
                schedule,
            ]
            .map(String::from)
            .to_vec()
        };
        execute(&args("0 9 * * *"), &mut db).unwrap();
        let (cron, next): (String, String) = db
            .query_row(
                "SELECT cron_expression, next_run_at FROM automation_triggers WHERE kind='schedule'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(cron, "0 9 * * *");
        assert!(chrono::DateTime::parse_from_rfc3339(&next).is_ok());
        assert!(execute(&args("每天"), &mut db).is_err());
        let id: String = db
            .query_row("SELECT id FROM automations WHERE name='日报'", [], |row| {
                row.get(0)
            })
            .unwrap();
        execute(
            &[
                "automation".into(),
                "update".into(),
                id.clone(),
                "--name".into(),
                "晚报".into(),
                "--prompt".into(),
                "写晚报".into(),
            ],
            &mut db,
        )
        .unwrap();
        let (name, prompt): (String, String) = db
            .query_row(
                "SELECT name, prompt FROM automations WHERE id=?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "晚报");
        assert_eq!(prompt, "写晚报");
    }

    #[test]
    fn automation_rejects_plan_mode() {
        let mut db = db();
        let error = execute(
            &[
                "automation".into(),
                "create".into(),
                "--mode".into(),
                "plan".into(),
            ],
            &mut db,
        )
        .unwrap_err();
        assert_eq!(error, "自动化不支持规划模式");
    }

    #[test]
    fn session_resume_requires_a_saved_conversation() {
        let mut db = db();
        db.execute("UPDATE agents SET runtime_id='cursor' WHERE id='miku'", [])
            .unwrap();
        let error = execute(
            &["session".into(), "resume".into(), "welcome".into()],
            &mut db,
        )
        .unwrap_err();
        assert!(error.contains("conversation id"));
    }

    #[test]
    fn ui_flag_wraps_lists_in_a_table_block() {
        let args = |list: &[&str]| list.iter().map(|item| item.to_string()).collect::<Vec<_>>();
        let raw = r#"[{"title":"修登录","status":"todo","agentId":"miku","priority":"high","updatedAt":"2026-11-01T00:00:00Z"}]"#.to_string();
        // 不带 --ui：原样
        assert_eq!(super::with_ui(&args(&["task", "list"]), raw.clone()), raw);
        let wrapped: serde_json::Value = serde_json::from_str(&super::with_ui(
            &args(&["task", "list", "--ui"]),
            raw.clone(),
        ))
        .unwrap();
        assert_eq!(wrapped["items"][0]["title"], "修登录");
        assert_eq!(wrapped["_ui"]["type"], "table");
        assert_eq!(wrapped["_ui"]["props"]["rows"][0]["status"], "todo");
        assert_eq!(wrapped["_ui"]["props"]["columns"][4]["format"], "date");
        // 不支持的命令带 --ui 也原样
        assert_eq!(
            super::with_ui(&args(&["squad", "list", "--ui"]), raw.clone()),
            raw
        );
    }

    #[test]
    fn plan_run_cannot_execute_write_commands() {
        let db = db();
        db.execute(
            "INSERT INTO agent_runs
             (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES ('plan-run', 'welcome', 'miku', 'claude', 'plan', 'running', 'now', 'plan')",
            [],
        )
        .unwrap();
        assert!(
            super::ensure_write_allowed(&db, Some("plan-run"), "task", "create")
                .unwrap_err()
                .contains("规划模式")
        );
        assert!(super::ensure_write_allowed(&db, Some("plan-run"), "task", "list").is_ok());
    }

    #[test]
    fn workflow_node_cannot_touch_other_features() {
        let db = db();
        db.execute(
            "INSERT INTO chat_sessions (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('wf-node:n1', '节点', 'agent', 'miku', 'now', 'now')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO agent_runs
             (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES ('node-run', 'wf-node:n1', 'miku', 'claude', 'answer', 'running', 'now', 'auto')",
            [],
        )
        .unwrap();
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "task", "create")
                .unwrap_err()
                .contains("没有允许")
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "workflow", "run").is_err()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "workflow", "node").is_err()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "workflow", "list").is_ok()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "session", "resume").is_err()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "session", "reply").is_err()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "feishu", "send").is_err()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "canvas", "open").is_err()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "terminal", "run").is_ok()
        );
        assert!(
            super::ensure_workflow_node_scope(&db, Some("node-run"), "surface", "list").is_ok()
        );
        assert!(super::ensure_workflow_node_scope(&db, Some("node-run"), "node", "output").is_ok());
        assert!(super::ensure_workflow_node_scope(&db, Some("node-run"), "task", "list").is_ok());
        db.execute(
            "INSERT INTO agent_runs
             (id, session_id, agent_id, runtime_id, assignment, status, created_at, mode)
             VALUES ('chat-run', 'welcome', 'miku', 'claude', 'hi', 'running', 'now', 'auto')",
            [],
        )
        .unwrap();
        assert!(super::ensure_workflow_node_scope(&db, Some("chat-run"), "task", "create").is_ok());
    }

    #[test]
    fn description_file_rejects_paths_outside_cwd_and_temp() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        assert!(super::ensure_description_file_allowed(temp.path().to_str().unwrap()).is_ok());
        let home = std::env::var("HOME").unwrap_or_else(|_| "/etc".into());
        let outside = if std::path::Path::new("/etc/hosts").exists() {
            "/etc/hosts".to_string()
        } else {
            home
        };
        assert!(super::ensure_description_file_allowed(&outside).is_err());
    }
}

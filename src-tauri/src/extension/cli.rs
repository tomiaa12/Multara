//! `multara ext ...`

use std::{io, path::PathBuf};

use serde_json::{json, Value};

pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn ok(value: Value) -> Output {
    Output {
        code: 0,
        stdout: format!("{value}\n"),
        stderr: String::new(),
    }
}

fn fail(message: String) -> Output {
    Output {
        code: 1,
        stdout: String::new(),
        stderr: format!("{message}\n"),
    }
}

fn flag(args: &[String], names: &[&str]) -> Option<String> {
    args.windows(2).find_map(|pair| {
        names
            .iter()
            .any(|name| pair[0] == format!("--{name}") || pair[0] == format!("-{name}"))
            .then(|| pair[1].clone())
    })
}

fn help() -> Output {
    Output {
        code: 0,
        stdout: String::new(),
        stderr: "\
multara ext
  list
  get <id>
  validate <dir>
  scaffold --id publisher.name --template view|renderer|mcp|hook|command|agent-pack|workflow-node|runtime --dir <path> [--title 名称]
  dev <dir>
  install <github:owner/repo[@tag]|url|zip|目录> [--yes]
  commit <stagingId>
  uninstall <id>
  fork <id>
  rollback <id>
  enable|disable <id>
  item <id> <kind> <item> enable|disable
  override <id> <kind> <item> --json '{...}'
  export <id> --out <file> [--with-overrides]
  export-bundle --out <dir>
  import-bundle <multara-extensions.json>
  views [--location workbench.tab]
  mcp-launch --id <id> --name <server>
  runtime-launch --id <id> --name <runtime>
  secret set|get --id <id> --name <name> [--value <值>]
  restore-example
"
        .into(),
    }
}

pub fn run(args: &[String]) -> Output {
    if args.len() < 2 || args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return help();
    }
    let verb = args[1].as_str();
    if matches!(verb, "mcp-launch" | "runtime-launch") {
        return launch(verb, args);
    }
    let db = match super::open_db() {
        Ok(db) => db,
        Err(error) => return fail(error),
    };
    match verb {
        "list" => {
            let _ = super::example::ensure(&db);
            ok(json!(super::load_all(&db)
                .iter()
                .map(|item| super::describe(&db, item))
                .collect::<Vec<_>>()))
        }
        "restore-example" => match super::example::restore(&db) {
            Ok(loaded) => ok(super::describe(&db, &loaded)),
            Err(error) => fail(error),
        },
        "get" => {
            let Some(id) = args.get(2) else {
                return fail(tr!("缺少扩展 id"));
            };
            match super::find(&db, id) {
                Ok(loaded) => ok(super::describe(&db, &loaded)),
                Err(error) => fail(error),
            }
        }
        "validate" => {
            let Some(dir) = args.get(2) else {
                return fail(tr!("缺少目录"));
            };
            match super::manifest::read(PathBuf::from(dir).as_path()) {
                Ok(manifest) => {
                    let problems =
                        super::manifest::validate(&manifest, PathBuf::from(dir).as_path());
                    ok(
                        json!({ "ok": problems.is_empty(), "problems": problems, "summary": manifest.summary() }),
                    )
                }
                Err(error) => fail(error),
            }
        }
        "scaffold" => {
            let Some(id) = flag(args, &["id"]) else {
                return fail(tr!("缺少 --id"));
            };
            let Some(template) = flag(args, &["template"]) else {
                return fail(tr!("缺少 --template"));
            };
            let Some(dir) = flag(args, &["dir"]) else {
                return fail(tr!("缺少 --dir"));
            };
            let title = flag(args, &["title"]).unwrap_or_default();
            match super::scaffold::scaffold(PathBuf::from(&dir).as_path(), &id, &template, &title) {
                Ok(()) => ok(json!({ "dir": dir, "id": id, "template": template })),
                Err(error) => fail(error),
            }
        }
        "dev" => {
            let Some(dir) = args.get(2) else {
                return fail(tr!("缺少目录"));
            };
            match super::register_dev(&db, PathBuf::from(dir).as_path(), super::store::State::Dev) {
                Ok(loaded) => ok(super::describe(&db, &loaded)),
                Err(error) => fail(error),
            }
        }
        "install" => {
            let Some(source) = args.get(2) else {
                return fail(tr!("缺少安装来源"));
            };
            let staged = match super::install::preview(source) {
                Ok(staged) => staged,
                Err(error) => return fail(error),
            };
            if !args.iter().any(|arg| arg == "--yes") {
                return ok(staged);
            }
            if staged["problems"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
            {
                return fail(staged["problems"].to_string());
            }
            match super::install::commit(&db, staged["stagingId"].as_str().unwrap_or("")) {
                Ok(loaded) => ok(super::describe(&db, &loaded)),
                Err(error) => fail(error),
            }
        }
        "commit" => {
            let Some(id) = args.get(2) else {
                return fail(tr!("缺少暂存 id"));
            };
            match super::install::commit(&db, id) {
                Ok(loaded) => ok(super::describe(&db, &loaded)),
                Err(error) => fail(error),
            }
        }
        "uninstall" => match args.get(2) {
            Some(id) => match super::install::uninstall(&db, id) {
                Ok(()) => ok(json!({ "ok": true })),
                Err(error) => fail(error),
            },
            None => fail(tr!("缺少扩展 id")),
        },
        "fork" => match args.get(2) {
            Some(id) => match super::install::fork(&db, id) {
                Ok(loaded) => ok(super::describe(&db, &loaded)),
                Err(error) => fail(error),
            },
            None => fail(tr!("缺少扩展 id")),
        },
        "rollback" => match args.get(2) {
            Some(id) => match super::install::rollback(&db, id) {
                Ok(loaded) => ok(super::describe(&db, &loaded)),
                Err(error) => fail(error),
            },
            None => fail(tr!("缺少扩展 id")),
        },
        "enable" | "disable" => match args.get(2) {
            Some(id) => match super::set_enabled(&db, id, verb == "enable") {
                Ok(()) => ok(json!({ "ok": true, "enabled": verb == "enable" })),
                Err(error) => fail(error),
            },
            None => fail(tr!("缺少扩展 id")),
        },
        "item" => {
            let Some(id) = args.get(2) else {
                return fail(tr!("缺少扩展 id"));
            };
            let Some(kind) = args.get(3) else {
                return fail(tr!("缺少类型"));
            };
            let Some(item) = args.get(4) else {
                return fail(tr!("缺少项目"));
            };
            let enabled = args.get(5).map(String::as_str) == Some("enable");
            match super::set_item_enabled(&db, id, kind, item, enabled) {
                Ok(()) => ok(json!({ "ok": true })),
                Err(error) => fail(error),
            }
        }
        "override" => {
            let Some(id) = args.get(2) else {
                return fail(tr!("缺少扩展 id"));
            };
            let Some(kind) = args.get(3) else {
                return fail(tr!("缺少类型"));
            };
            let Some(item) = args.get(4) else {
                return fail(tr!("缺少项目"));
            };
            let Some(text) = flag(args, &["json"]) else {
                return fail(tr!("缺少 --json"));
            };
            let value: Value = match serde_json::from_str(&text) {
                Ok(value) => value,
                Err(error) => return fail(error.to_string()),
            };
            match super::overrides::set(&db, id, kind, item, &value) {
                Ok(patch) => {
                    super::invalidate();
                    ok(patch)
                }
                Err(error) => fail(error),
            }
        }
        "export" => {
            let Some(id) = args.get(2) else {
                return fail(tr!("缺少扩展 id"));
            };
            let Some(out) = flag(args, &["out"]) else {
                return fail(tr!("缺少 --out"));
            };
            match super::export::export_zip(
                &db,
                id,
                PathBuf::from(&out).as_path(),
                args.iter().any(|arg| arg == "--with-overrides"),
            ) {
                Ok(path) => ok(json!({ "path": path })),
                Err(error) => fail(error),
            }
        }
        "export-bundle" => {
            let Some(out) = flag(args, &["out"]) else {
                return fail(tr!("缺少 --out"));
            };
            match super::export::export_bundle(&db, PathBuf::from(&out).as_path()) {
                Ok(bundle) => ok(bundle),
                Err(error) => fail(error),
            }
        }
        "import-bundle" => match args.get(2) {
            Some(path) => match super::export::import_bundle(&db, PathBuf::from(path).as_path()) {
                Ok(value) => ok(value),
                Err(error) => fail(error),
            },
            None => fail(tr!("缺少清单路径")),
        },
        "views" => {
            let location = flag(args, &["location"]).unwrap_or_else(|| "workbench.tab".into());
            match super::site::views(&db, &location) {
                Ok(views) => ok(json!(views)),
                Err(error) => fail(error),
            }
        }
        "secret" => secret(&db, args),
        "caps" => ok(json!(super::caps::CAPS)),
        _ => fail(tr!("未知的 ext 子命令 {verb}", verb = verb)),
    }
}

fn launch(verb: &str, args: &[String]) -> Output {
    let Some(id) = flag(args, &["id"]) else {
        return fail(tr!("缺少 --id"));
    };
    let Some(name) = flag(args, &["name"]) else {
        return fail(tr!("缺少 --name"));
    };
    let db = match super::open_db() {
        Ok(db) => db,
        Err(error) => return fail(error),
    };
    let kind = if verb == "mcp-launch" {
        "mcp"
    } else {
        "runtime"
    };
    match super::launch(&db, kind, &id, &name) {
        Ok(code) => Output {
            code,
            stdout: String::new(),
            stderr: String::new(),
        },
        Err(error) => fail(error),
    }
}

fn secret(db: &rusqlite::Connection, args: &[String]) -> Output {
    let Some(action) = args.get(2) else {
        return fail(tr!("secret 需要 set 或 get"));
    };
    let Some(id) = flag(args, &["id"]) else {
        return fail(tr!("缺少 --id"));
    };
    let Some(name) = flag(args, &["name"]) else {
        return fail(tr!("缺少 --name"));
    };
    if action == "get" {
        return match super::host::secret_get(&id, &name) {
            Ok(value) => ok(json!({ "value": value })),
            Err(error) => fail(error),
        };
    }
    let value = if let Some(value) = flag(args, &["value"]) {
        value
    } else {
        let mut text = String::new();
        let _ = io::Read::read_to_string(&mut io::stdin(), &mut text);
        text
    };
    let _ = db;
    match super::host::secret_set(&id, &name, &value) {
        Ok(()) => ok(json!({ "ok": true })),
        Err(error) => fail(error),
    }
}

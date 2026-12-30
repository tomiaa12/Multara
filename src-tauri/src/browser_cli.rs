//! `multara browser ...`：操作 Multara 内置浏览器。

use std::{env, fs, io::Read, path::PathBuf, time::Duration};

use serde_json::{json, Map, Value};

use crate::{canvas_cli, surface_cli::CliOutput, surface_ctl::SurfaceCtlError};

pub const HELP: &str = "Multara built-in browser. Every command accepts --tab <tabId>; without it the active tab is used.
Target an element with --ref <e1 from snapshot>, --selector <css> or --text <visible text>.

multara browser open --url <url> [--new] [--wait-until complete|commit] [--timeout-ms N]
multara browser goto --url <url>
multara browser back|forward|reload|info|close
multara browser tabs list|new|select|close [--url <url>] [--tab <tabId>]
multara browser snapshot [--max-nodes N]
multara browser click <target> | --x N --y N [--button left|right|middle] [--click-count N]
multara browser hover <target> | --x N --y N
multara browser fill <target> --value <text>
multara browser fill-form --fields '[{\"selector\":\"#a\",\"value\":\"1\"}]'
multara browser type --ref <ref>|--selector <css> --text <text> [--delay N] [--clear=false]
multara browser press --key <Enter|Tab|Escape|Meta+A|...> [<target>]
multara browser scroll [<target>] [--x N] [--y N] [--block start|center|end|nearest]
multara browser drag --from-ref|--from-selector|--from-text|--from-x/--from-y --to-ref|--to-selector|--to-text|--to-x/--to-y [--steps N]
multara browser upload [<target>] --path <file> [--files '[\"a\",\"b\"]']
multara browser wait [--selector <css>|--ref <ref>|--text <text>|--url <substring>|--kind network-idle] [--quiet-ms N] [--timeout-ms N]
multara browser eval --code <js> | --code-file <path|->
multara browser automate --code <js using Automation.*> | --code-file <path|->
multara browser console [--level log|info|warn|error|debug] [--limit N] [--clear]
multara browser network [--url-pattern <s>] [--method GET] [--kind fetch|xhr|script|image|document] [--since-ms N] [--limit N] [--include-body=false]
multara browser screenshot [--viewport] [--out <file.png>]
multara browser viewport [--width 390] [--height 812] [--reset]
multara browser dom-snapshot [--max-nodes N]
multara browser dialog [--action accept|dismiss] [--prompt-text <text>] [--peek]";

const COMMANDS: &[&str] = &[
    "open",
    "goto",
    "back",
    "forward",
    "reload",
    "info",
    "close",
    "list",
    "tabs",
    "snapshot",
    "dom-snapshot",
    "click",
    "hover",
    "fill",
    "fill-form",
    "type",
    "press",
    "scroll",
    "drag",
    "upload",
    "wait",
    "eval",
    "automate",
    "console",
    "network",
    "screenshot",
    "viewport",
    "dialog",
];

const NUMBERS: &[&str] = &[
    "x",
    "y",
    "fromX",
    "fromY",
    "toX",
    "toY",
    "steps",
    "clickCount",
    "delay",
    "maxNodes",
    "limit",
    "sinceMs",
    "quietMs",
    "timeoutMs",
    "width",
    "height",
];

const BOOLS: &[&str] = &[
    "new",
    "clear",
    "ctrlKey",
    "metaKey",
    "altKey",
    "shiftKey",
    "includeBody",
    "accept",
    "peek",
    "reset",
    "viewport",
];

const STRINGS: &[&str] = &[
    "url",
    "tabId",
    "waitUntil",
    "action",
    "ref",
    "selector",
    "text",
    "value",
    "key",
    "button",
    "block",
    "fromRef",
    "fromSelector",
    "fromText",
    "toRef",
    "toSelector",
    "toText",
    "path",
    "kind",
    "code",
    "level",
    "urlPattern",
    "method",
    "out",
    "promptText",
];

fn invalid(message: impl Into<String>) -> SurfaceCtlError {
    SurfaceCtlError::new("surface.invalid_args", message)
}

fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for ch in name.chars() {
        if ch == '-' || ch == '_' {
            upper = true;
        } else if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    match out.as_str() {
        "tab" => "tabId".into(),
        "ctrl" => "ctrlKey".into(),
        "meta" | "cmd" => "metaKey".into(),
        "alt" => "altKey".into(),
        "shift" => "shiftKey".into(),
        _ => out,
    }
}

fn absolute(path: &str) -> String {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        return path.to_string_lossy().into_owned();
    }
    env::current_dir()
        .map(|dir| dir.join(&path).to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

fn read_code(path: &str) -> Result<String, SurfaceCtlError> {
    if path == "-" {
        let mut code = String::new();
        std::io::stdin()
            .read_to_string(&mut code)
            .map_err(|e| invalid(e.to_string()))?;
        return Ok(code);
    }
    fs::read_to_string(path).map_err(|e| invalid(format!("{path}: {e}")))
}

fn positional_key(verb: &str, value: &str) -> Option<&'static str> {
    match verb {
        "open" | "goto" => Some("url"),
        "tabs" => Some("action"),
        "press" => Some("key"),
        "eval" | "automate" => Some("code"),
        "upload" => Some("path"),
        "wait" => Some("selector"),
        "click" | "hover" | "fill" | "type" | "scroll" => {
            let is_ref = value.len() > 1
                && value.starts_with('e')
                && value[1..].chars().all(|c| c.is_ascii_digit());
            Some(if is_ref { "ref" } else { "selector" })
        }
        _ => None,
    }
}

fn parse(args: &[String]) -> Result<(String, Value), SurfaceCtlError> {
    let verb = args
        .first()
        .map(|v| v.replace('_', "-"))
        .ok_or_else(|| invalid("missing browser command"))?;
    if !COMMANDS.contains(&verb.as_str()) {
        return Err(invalid(format!("unknown browser command: {verb}")));
    }
    let mut body = Map::new();
    let mut index = 1;
    while index < args.len() {
        let arg = &args[index];
        index += 1;
        let Some(raw) = arg.strip_prefix("--").filter(|name| !name.is_empty()) else {
            let key = positional_key(&verb, arg)
                .filter(|key| !body.contains_key(*key))
                .ok_or_else(|| invalid(format!("unexpected argument: {arg}")))?;
            body.insert(key.into(), json!(arg));
            continue;
        };
        let (name, inline) = match raw.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (raw, None),
        };
        let key = camel(name);
        let value = if let Some(value) = inline {
            value
        } else if BOOLS.contains(&key.as_str()) {
            match args.get(index).map(String::as_str) {
                Some(next @ ("true" | "false")) => {
                    index += 1;
                    next.to_string()
                }
                _ => "true".into(),
            }
        } else {
            let next = args
                .get(index)
                .ok_or_else(|| invalid(format!("--{name} needs a value")))?;
            index += 1;
            next.clone()
        };
        let parsed = if BOOLS.contains(&key.as_str()) {
            match value.as_str() {
                "true" | "1" => json!(true),
                "false" | "0" => json!(false),
                _ => return Err(invalid(format!("--{name} must be true or false"))),
            }
        } else if NUMBERS.contains(&key.as_str()) {
            let n: f64 = value
                .parse()
                .ok()
                .filter(|n: &f64| n.is_finite())
                .ok_or_else(|| invalid(format!("--{name} must be a number")))?;
            json!(n)
        } else if key == "fields" || key == "files" {
            let list: Value = serde_json::from_str(&value)
                .map_err(|e| invalid(format!("--{name} must be a JSON array: {e}")))?;
            if !list.is_array() {
                return Err(invalid(format!("--{name} must be a JSON array")));
            }
            list
        } else if key == "codeFile" {
            body.insert("code".into(), json!(read_code(&value)?));
            continue;
        } else if STRINGS.contains(&key.as_str()) {
            json!(value)
        } else {
            return Err(invalid(format!("unknown flag --{name}")));
        };
        body.insert(key, parsed);
    }
    for key in ["path", "out"] {
        if let Some(Value::String(path)) = body.get_mut(key) {
            *path = absolute(path);
        }
    }
    if let Some(Value::Array(files)) = body.get_mut("files") {
        for file in files {
            if let Value::String(path) = file {
                *path = absolute(path);
            }
        }
    }
    Ok((verb, Value::Object(body)))
}

fn fail(error: SurfaceCtlError) -> CliOutput {
    CliOutput {
        stdout: error.to_json().to_string(),
        stderr: vec![error.message.clone()],
        code: error.exit_code(),
    }
}

/// `args` starts at the browser command itself.
pub fn run(args: &[String]) -> CliOutput {
    if args.is_empty() || args.iter().any(|arg| arg == "--help") {
        return CliOutput {
            stdout: json!({ "ok": true, "value": HELP }).to_string(),
            stderr: vec![HELP.to_string()],
            code: 0,
        };
    }
    let (verb, body) = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => return fail(error),
    };
    let Some(url) = env::var("MULTARA_CTL").ok().filter(|url| !url.is_empty()) else {
        return fail(SurfaceCtlError::new(
            "surface.app_not_running",
            tr!("需要 Multara 应用在运行（缺少 MULTARA_CTL）"),
        ));
    };
    let wait = body
        .get("timeoutMs")
        .and_then(Value::as_f64)
        .map_or(150, |ms| (ms.min(120_000.0) / 1000.0) as u64 + 40);
    match canvas_cli::post(
        &url,
        &format!("browser.{verb}"),
        &body,
        Duration::from_secs(wait),
    ) {
        Ok(value) => {
            let ok = value.get("ok").and_then(Value::as_bool) == Some(true);
            let stderr = if ok {
                Vec::new()
            } else {
                value
                    .get("message")
                    .and_then(Value::as_str)
                    .map(|m| vec![m.to_string()])
                    .unwrap_or_default()
            };
            CliOutput {
                stdout: value.to_string(),
                stderr,
                code: if ok { 0 } else { 2 },
            }
        }
        Err(message) => fail(SurfaceCtlError::new(
            "surface.app_not_running",
            tr!("连不上 Multara：{message}", message = message),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_typed_flags() {
        let (verb, body) = parse(&args(&[
            "type",
            "e3",
            "--text",
            "--hello",
            "--delay=0",
            "--clear=false",
            "--tab",
            "browser:1",
        ]))
        .unwrap();
        assert_eq!(verb, "type");
        assert_eq!(body["ref"], "e3");
        assert_eq!(body["text"], "--hello");
        assert_eq!(body["delay"], 0.0);
        assert_eq!(body["clear"], false);
        assert_eq!(body["tabId"], "browser:1");
    }

    #[test]
    fn accepts_negative_numbers_and_json_lists() {
        let (_, body) = parse(&args(&["scroll", "--y", "-200"])).unwrap();
        assert_eq!(body["y"], -200.0);
        let (verb, body) = parse(&args(&[
            "fill_form",
            "--fields",
            "[{\"ref\":\"e1\",\"value\":true}]",
        ]))
        .unwrap();
        assert_eq!(verb, "fill-form");
        assert_eq!(body["fields"][0]["value"], true);
    }

    #[test]
    fn rejects_unknown_input() {
        assert!(parse(&args(&["nope"])).is_err());
        assert!(parse(&args(&["click", "--wat", "1"])).is_err());
        assert!(parse(&args(&["click", "--x", "left"])).is_err());
        assert!(parse(&args(&["fill", "--value"])).is_err());
    }
}

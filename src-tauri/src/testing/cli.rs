use serde_json::{json, Map, Value};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read},
    time::Duration,
};

const HELP: &str = "multara test create --name <name> --platform <web|android|ios> --target <target> (--goal <text>|--goal-file <path|->) [options]
multara test list [--project <id>]
multara test get <testId>
multara test update <testId> [options]
multara test run <testId> [--request-id <id>]
multara test runs <testId>
multara test status <runId>
multara test cancel <runId>
multara test report <runId> [--format json|markdown]

Configuration options: --name, --platform, --target, --project (ID), --goal, --goal-file,
--agent, --devices (comma-separated IDs), --personas (comma-separated IDs), --engine,
--repeat, --timeout. Create also accepts --request-id.
JSON is the default. Commands run inside an active Multara agent session.";

fn parse(args: &[String]) -> Result<(&str, Value, bool), String> {
    let verb = args.first().map(String::as_str).unwrap_or("");
    let needs_id = match verb {
        "create" | "list" => false,
        "get" | "update" | "run" | "runs" | "status" | "cancel" | "report" => true,
        _ => {
            return Err(format!(
                "Unknown test command: {verb}. See multara test --help."
            ))
        }
    };
    let mut flags = BTreeMap::new();
    let mut id = None;
    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        if arg == "--json" {
            continue;
        }
        if let Some(flag) = arg.strip_prefix("--") {
            let (name, value) = if let Some((name, value)) = flag.split_once('=') {
                (name, value)
            } else {
                let value = rest
                    .next()
                    .filter(|value| !value.starts_with("--"))
                    .ok_or_else(|| format!("Missing value for --{flag}"))?;
                (flag, value.as_str())
            };
            if flags.insert(name, value).is_some() {
                return Err(format!("Duplicate flag --{name}"));
            }
        } else if !needs_id || id.replace(arg.as_str()).is_some() {
            return Err(format!("Unexpected argument: {arg}"));
        }
    }
    if needs_id && id.is_none() {
        return Err(format!("Missing ID for test {verb}"));
    }
    let mut changes = Map::new();
    let mut body = json!({ "id": id });
    let mut markdown = false;
    for (name, value) in &flags {
        let value = *value;
        match (verb, *name) {
            ("create" | "run", "request-id") if !value.trim().is_empty() && value.len() <= 128 => {
                body["operationId"] = json!(value);
            }
            ("list", "project") => body["project"] = json!(value),
            ("report", "format") if value == "json" || value == "markdown" => {
                markdown = value == "markdown";
            }
            (
                "create" | "update",
                "name" | "target" | "project" | "platform" | "goal" | "engine",
            ) => {
                changes.insert((*name).to_string(), json!(value));
            }
            ("create" | "update", "agent") => {
                changes.insert("agentId".into(), json!(value));
            }
            ("create" | "update", "goal-file") => {
                if flags.contains_key("goal") {
                    return Err("Use only one of --goal and --goal-file".into());
                }
                let mut text = String::new();
                const LIMIT: u64 = 256 * 1024;
                if value == "-" {
                    io::stdin().lock().take(LIMIT + 1).read_to_string(&mut text)
                } else {
                    fs::File::open(value)
                        .and_then(|file| file.take(LIMIT + 1).read_to_string(&mut text))
                }
                .map_err(|error| format!("Cannot read --goal-file: {error}"))?;
                if text.len() as u64 > LIMIT {
                    return Err("--goal-file exceeds 256 KiB".into());
                }
                changes.insert("goal".into(), json!(text));
            }
            ("create" | "update", "devices" | "personas") => {
                let values: Vec<_> = value
                    .split(',')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .collect();
                changes.insert((*name).into(), json!(values));
            }
            ("create" | "update", "repeat" | "timeout") => {
                let value = value
                    .parse::<u32>()
                    .map_err(|_| format!("--{name} must be an integer"))?;
                changes.insert((*name).into(), json!(value));
            }
            _ => return Err(format!("Unsupported flag or value: --{name}")),
        }
    }
    if verb == "create" || verb == "update" {
        body["changes"] = Value::Object(changes);
    }
    Ok((verb, body, markdown))
}

pub fn run(args: &[String]) -> Result<String, String> {
    let (verb, body, markdown) = parse(args)?;
    let url = env::var("MULTARA_CTL").map_err(|_| {
        "Run this command from an active Multara agent session (MULTARA_CTL is missing)."
    })?;
    let response = crate::canvas_cli::post(
        &url,
        &format!("test.{verb}"),
        &body,
        Duration::from_secs(40),
    )?;
    if response["ok"] != true {
        return Err(response["message"]
            .as_str()
            .or_else(|| response["reason"].as_str())
            .unwrap_or("Test command failed.")
            .to_string());
    }
    let value = &response["value"];
    if markdown {
        return Ok(markdown_report(value));
    }
    Ok(value.to_string())
}

fn markdown_report(value: &Value) -> String {
    use std::fmt::Write;
    let mut output = format!(
        "# Test run {}\n\nStatus: {}\n\nReport: {}\n",
        value["runId"].as_str().unwrap_or(""),
        value["status"].as_str().unwrap_or(""),
        value["reportStatus"].as_str().unwrap_or("unavailable")
    );
    if let Some(report) = value["report"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
    {
        let _ = writeln!(output, "\n{}", report.trim());
    }
    if let Some(error) = value["error"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
    {
        let _ = writeln!(output, "\nError: {error}");
    }
    for (key, heading, title_key) in [
        ("findings", "Findings", "title"),
        ("issues", "Step issues", "text"),
    ] {
        if let Some(items) = value[key].as_array().filter(|items| !items.is_empty()) {
            let _ = writeln!(output, "\n## {heading}\n");
            for item in items {
                let title = item[title_key].as_str().unwrap_or("");
                let severity = item["severity"].as_str().unwrap_or("unrated");
                let _ = writeln!(output, "- [{severity}] {title}");
                if let Some(evidence) = item["evidence"].as_array() {
                    for step in evidence {
                        let id = step["stepId"].as_str().unwrap_or("");
                        let action = step["action"].as_str().unwrap_or("");
                        let _ = writeln!(output, "  - Evidence: {action} (`{id}`)");
                    }
                }
            }
        }
    }
    output
}

pub fn help() -> &'static str {
    HELP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_test_configuration_and_report_format() {
        let args = [
            "create",
            "--name",
            "Login",
            "--goal=Check login",
            "--devices",
            "ios:a,ios:b",
            "--repeat",
            "2",
            "--request-id",
            "op-1",
        ]
        .map(str::to_string);
        let (_, body, _) = parse(&args).unwrap();
        assert_eq!(body["changes"]["devices"], json!(["ios:a", "ios:b"]));
        assert_eq!(body["changes"]["repeat"], 2);
        assert_eq!(body["operationId"], "op-1");
        assert!(
            parse(&["report", "run-id", "--format", "markdown"].map(str::to_string))
                .unwrap()
                .2
        );
        assert!(parse(&["run", "test-id", "--repeat", "2"].map(str::to_string)).is_err());
    }
}

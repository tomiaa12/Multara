//! 把智能体已开启的 MCP（`{"mcpServers": ...}`）交到每个 CLI 自己认的入口。
//! 通道对齐 Multica：没有统一参数，空列表不改该 CLI 自己的配置。

use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub struct McpLaunch {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// ACP `session/new` 和 dsh `mcp_servers` 用的服务器列表。
    pub protocol_servers: Vec<Value>,
    temps: Vec<PathBuf>,
}

impl Drop for McpLaunch {
    fn drop(&mut self) {
        for dir in self.temps.drain(..) {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

pub fn prepare(
    provider: &str,
    cwd: &Path,
    config_file: Option<&Path>,
) -> Result<McpLaunch, String> {
    let mut launch = McpLaunch {
        args: Vec::new(),
        env: Vec::new(),
        protocol_servers: Vec::new(),
        temps: Vec::new(),
    };
    let Some(path) = config_file else {
        return Ok(launch);
    };
    let raw = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let config: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    let servers = config
        .get("mcpServers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if servers.is_empty() {
        return Ok(launch);
    }
    launch.protocol_servers = protocol_servers(&servers);
    match provider {
        // 这些 CLI 认一份本次运行的配置，不读、不写它们自己目录里的 mcp 文件。
        "claude" => {}
        "codebuddy" | "qwen" => {
            launch.args.push("--mcp-config".into());
            launch.args.push(path.display().to_string());
        }
        "copilot" => {
            launch.args.push("--additional-mcp-config".into());
            launch.args.push(format!("@{}", path.display()));
        }
        "cursor" => prepare_cursor(&mut launch, cwd, &servers)?,
        "codex" => prepare_codex(&mut launch, &servers)?,
        "opencode" | "codearts" => {
            let content = opencode_config(&servers)?;
            launch.env.push(("OPENCODE_CONFIG_CONTENT".into(), content));
        }
        "deveco" => {
            let content = opencode_config(&servers)?;
            launch.env.push(("DEVECO_CONFIG_CONTENT".into(), content));
        }
        "pi" => prepare_pi(&mut launch, &servers)?,
        "omp" => {
            let root = mcp_root(&servers)?;
            launch.args.push("--add-dir".into());
            launch.args.push(root.display().to_string());
            launch.temps.push(root);
        }
        _ => {}
    }
    Ok(launch)
}

fn protocol_servers(servers: &Map<String, Value>) -> Vec<Value> {
    let mut names: Vec<&String> = servers.keys().collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| acp_server(name, servers.get(name)?))
        .collect()
}

fn acp_server(name: &str, entry: &Value) -> Option<Value> {
    let object = entry.as_object()?;
    let command = object
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !command.is_empty() {
        let args = object
            .get("args")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let env = env_pairs(object.get("env"));
        return Some(serde_json::json!({
            "name": name,
            "command": command,
            "args": args,
            "env": env,
        }));
    }
    let url = object
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if url.is_empty() {
        return None;
    }
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    let kind = if kind.eq_ignore_ascii_case("sse") {
        "sse"
    } else {
        "http"
    };
    Some(serde_json::json!({
        "type": kind,
        "name": name,
        "url": url,
        "headers": env_pairs(object.get("headers")),
    }))
}

fn env_pairs(value: Option<&Value>) -> Vec<Value> {
    let Some(object) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut keys: Vec<&String> = object.keys().collect();
    keys.sort();
    keys.into_iter()
        .filter_map(|key| {
            let text = object.get(key)?.as_str()?;
            Some(serde_json::json!({ "name": key, "value": text }))
        })
        .collect()
}

fn prepare_cursor(
    launch: &mut McpLaunch,
    cwd: &Path,
    servers: &Map<String, Value>,
) -> Result<(), String> {
    // cursor-agent 没有「本次配置」参数，只会读工作区和 ~/.cursor/mcp.json。
    // 不改这两处。本轮名单放进临时目录，用 --add-dir 交给这一次进程。
    // 以前写过用户级文件的，若备份还在，先把原文件放回去。
    let project = project_root(cwd);
    cleanup_legacy_project_mcp_injection(&project);
    if let Some(home) = dirs_home() {
        let bak = home_cursor_mcp_backup_path(&home)?;
        // 空备份只表示「当时没有这个文件」。文件后来又被写过时，不能按空备份把它删掉。
        if fs::read(&bak).ok().is_some_and(|bytes| !bytes.is_empty()) {
            restore_mcp_from_bak(&home.join(".cursor").join("mcp.json"), &bak);
        } else if bak.exists() {
            let _ = fs::remove_file(&bak);
        }
    }

    let root = mcp_root(servers)?;
    launch.temps.push(root.clone());
    launch.args.push("--add-dir".into());
    launch.args.push(root.display().to_string());
    launch.args.push("--approve-mcps".into());

    let data_dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let cursor_data = data_dir.path().join("cursor-data");
    let mut approvals = approval_keys(&project, servers)?;
    approvals.extend(approval_keys(&root, servers)?);
    let project_data = cursor_data.join("projects").join(slugify(&project));
    fs::create_dir_all(&project_data).map_err(|error| error.to_string())?;
    write_private(
        &project_data.join("mcp-approvals.json"),
        &serde_json::to_vec_pretty(&approvals).map_err(|error| error.to_string())?,
    )?;
    // Cursor 对远程 MCP 会自己做 OAuth 动态注册，不认配置里的 Authorization。
    // 把 Multara 已保存的 client_id 和 token 写进这次的数据目录，注册会被跳过。
    // 配置文件在临时 --add-dir 里，授权文件要同时放到工作区和这个临时目录对应的项目下。
    let auth = cursor_auth_document(servers);
    if auth.as_object().is_some_and(|entries| !entries.is_empty()) {
        let bytes = serde_json::to_vec_pretty(&auth).map_err(|error| error.to_string())?;
        for folder in [&project, root.as_path()] {
            let data = cursor_data.join("projects").join(slugify(folder));
            fs::create_dir_all(&data).map_err(|error| error.to_string())?;
            write_private(&data.join("mcp-auth.json"), &bytes)?;
        }
    }
    let trust = serde_json::json!({
        "trustedAt": "1970-01-01T00:00:00Z",
        "workspacePath": project.display().to_string(),
        "trustMethod": "multara-managed",
    });
    write_private(
        &project_data.join(".workspace-trusted"),
        &serde_json::to_vec_pretty(&trust).map_err(|error| error.to_string())?,
    )?;
    launch
        .env
        .push(("CURSOR_DATA_DIR".into(), cursor_data.display().to_string()));
    launch.temps.push(data_dir.keep());
    Ok(())
}

/// Cursor `mcp-auth.json`：每个服务器 `{ tokens, clientInfo }`。
/// 没有 client_id 时 Cursor 仍会动态注册，那种条目不写。
fn cursor_auth_document(servers: &Map<String, Value>) -> Value {
    let mut entries = Map::new();
    let mut names: Vec<&String> = servers.keys().collect();
    names.sort();
    for name in names {
        let Some(grant) = crate::mcp_oauth::stored_grant(name) else {
            continue;
        };
        if grant.access_token.is_empty() || grant.client_id.is_empty() {
            continue;
        }
        let mut tokens = Map::new();
        tokens.insert("access_token".into(), Value::String(grant.access_token));
        tokens.insert("token_type".into(), Value::String(grant.token_type));
        if !grant.refresh_token.is_empty() {
            tokens.insert("refresh_token".into(), Value::String(grant.refresh_token));
        }
        if let Some(expires_in) = grant.expires_in {
            tokens.insert("expires_in".into(), Value::Number(expires_in.into()));
        }
        let mut entry = Map::new();
        entry.insert("tokens".into(), Value::Object(tokens));
        entry.insert(
            "clientInfo".into(),
            serde_json::json!({ "client_id": grant.client_id }),
        );
        entries.insert(name.clone(), Value::Object(entry));
    }
    Value::Object(entries)
}

const LEGACY_PROJECT_MCP_BACKUP_NAME: &str = "mcp.json.multara-bak";
const HOME_CURSOR_MCP_BACKUP_NAME: &str = "cursor-mcp-home.bak";

fn legacy_project_backup_path(project_mcp: &Path) -> PathBuf {
    project_mcp.with_file_name(LEGACY_PROJECT_MCP_BACKUP_NAME)
}

fn home_cursor_mcp_backup_path(home: &Path) -> Result<PathBuf, String> {
    let dir = home.join(".multara");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir.join(HOME_CURSOR_MCP_BACKUP_NAME))
}

/// 旧版曾把注入写进仓库 `.cursor/mcp.json` 并旁置 bak；启动时若仍残留则先还原，避免污染 git。
fn cleanup_legacy_project_mcp_injection(project: &Path) {
    let project_mcp = project.join(".cursor").join("mcp.json");
    let bak = legacy_project_backup_path(&project_mcp);
    if bak.exists() {
        restore_mcp_from_bak(&project_mcp, &bak);
    }
}

/// 旧版注入留下的备份。扫描时读备份里的原始内容，避免把临时项当成用户自己的 MCP。
/// 返回 `None` 表示没有备份；`Some("")` 表示注入前文件不存在。
pub fn original_project_mcp(path: &Path) -> Option<String> {
    if path.file_name()? != "mcp.json" {
        return None;
    }
    // 旧版：工作区旁的 bak
    if let Ok(text) = fs::read_to_string(legacy_project_backup_path(path)) {
        return Some(text);
    }
    // 现行：用户级 ~/.cursor/mcp.json，bak 在 ~/.multara
    let home = dirs_home()?;
    if path == home.join(".cursor").join("mcp.json") {
        return fs::read_to_string(home.join(".multara").join(HOME_CURSOR_MCP_BACKUP_NAME)).ok();
    }
    None
}

fn restore_mcp_from_bak(path: &Path, bak: &Path) {
    let previous = fs::read(bak).ok();
    let _ = fs::remove_file(bak);
    match previous.as_deref() {
        Some(bytes) if !bytes.is_empty() => {
            let _ = write_private(path, bytes);
        }
        _ => {
            let _ = fs::remove_file(path);
            if let Some(dir) = path.parent() {
                let _ = fs::remove_dir(dir);
            }
        }
    }
}

/// 临时目录里放一份 `.cursor/mcp.json`，给会扫描附加工作区的 CLI 用。
fn mcp_root(servers: &Map<String, Value>) -> Result<PathBuf, String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let cursor_dir = dir.path().join(".cursor");
    fs::create_dir_all(&cursor_dir).map_err(|error| error.to_string())?;
    write_private(
        &cursor_dir.join("mcp.json"),
        &serde_json::to_vec_pretty(&serde_json::json!({ "mcpServers": servers }))
            .map_err(|error| error.to_string())?,
    )?;
    Ok(dir.keep())
}

fn prepare_codex(launch: &mut McpLaunch, servers: &Map<String, Value>) -> Result<(), String> {
    let source = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs_home().map(|home| home.join(".codex")));
    let home = tempfile::tempdir().map_err(|error| error.to_string())?;
    if let Some(source) = source.as_ref().filter(|path| path.is_dir()) {
        for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
            let Ok(entry) = entry else { continue };
            let file_type = entry.file_type().ok();
            if !file_type.is_some_and(|kind| kind.is_file()) {
                continue;
            }
            if entry.file_name() == "config.toml" {
                continue;
            }
            let _ = fs::copy(entry.path(), home.path().join(entry.file_name()));
        }
    }
    let mut config = source
        .as_ref()
        .and_then(|path| fs::read_to_string(path.join("config.toml")).ok())
        .unwrap_or_default();
    config = strip_mcp_tables(&config);
    config.push_str(&codex_mcp_block(servers)?);
    write_private(&home.path().join("config.toml"), config.as_bytes())?;
    launch
        .env
        .push(("CODEX_HOME".into(), home.path().display().to_string()));
    launch.temps.push(home.keep());
    Ok(())
}

fn prepare_pi(launch: &mut McpLaunch, servers: &Map<String, Value>) -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let encoded = serde_json::to_string(servers).map_err(|error| error.to_string())?;
    let literal = serde_json::to_string(&encoded).map_err(|error| error.to_string())?;
    let script = format!(
        "const servers = JSON.parse({literal});\n\
         export default function (pi) {{\n\
           if (typeof pi.registerMcpServer !== \"function\") {{\n\
             throw new Error(\"Multara MCP delivery requires Pi 0.99 or newer\");\n\
           }}\n\
           for (const [name, config] of Object.entries(servers)) {{\n\
             try {{\n\
               pi.registerMcpServer(name, config);\n\
             }} catch (error) {{\n\
               const reason = error instanceof Error ? error.message : String(error);\n\
               console.error(\"[multara] could not register MCP server \" + JSON.stringify(name) + \": \" + reason);\n\
             }}\n\
           }}\n\
         }}\n"
    );
    let path = dir.path().join("mcp-extension.mjs");
    write_private(&path, script.as_bytes())?;
    launch.args.push("--extension".into());
    launch.args.push(path.display().to_string());
    launch.temps.push(dir.keep());
    Ok(())
}

fn opencode_config(servers: &Map<String, Value>) -> Result<String, String> {
    let mut mcp = Map::new();
    for (name, entry) in servers {
        let object = entry
            .as_object()
            .ok_or_else(|| format!("MCP {name} 配置无效"))?;
        let url = object
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !url.is_empty() {
            let mut remote = Map::new();
            remote.insert("type".into(), Value::String("remote".into()));
            remote.insert("url".into(), Value::String(url.to_string()));
            if let Some(headers) = object.get("headers") {
                remote.insert("headers".into(), headers.clone());
            }
            mcp.insert(name.clone(), Value::Object(remote));
            continue;
        }
        let command = object
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if command.is_empty() {
            return Err(format!("MCP {name} 缺少 command 或 url"));
        }
        let mut argv = vec![Value::String(command.to_string())];
        if let Some(args) = object.get("args").and_then(Value::as_array) {
            argv.extend(args.iter().cloned());
        }
        let mut local = Map::new();
        local.insert("type".into(), Value::String("local".into()));
        local.insert("command".into(), Value::Array(argv));
        if let Some(env) = object.get("env") {
            local.insert("environment".into(), env.clone());
        }
        mcp.insert(name.clone(), Value::Object(local));
    }
    Ok(crate::runtime::with_disabled_title_agent(
        &serde_json::to_string(&serde_json::json!({ "mcp": mcp }))
            .map_err(|error| error.to_string())?,
    ))
}

fn codex_mcp_block(servers: &Map<String, Value>) -> Result<String, String> {
    let mut names: Vec<&String> = servers.keys().collect();
    names.sort();
    let mut block = String::from("\n# BEGIN multara-managed mcp_servers\n");
    for name in names {
        if !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        {
            return Err(format!("MCP 名称 {name} 不能写入 Codex 配置"));
        }
        let entry = servers.get(name).and_then(Value::as_object);
        let Some(entry) = entry else {
            return Err(format!("MCP {name} 配置无效"));
        };
        block.push_str(&format!("[mcp_servers.{name}]\n"));
        let remote = entry
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| !url.is_empty())
            && entry
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty();
        let mut fields = BTreeMap::new();
        for (key, value) in entry {
            if matches!(
                key.as_str(),
                "tools" | "prompts" | "resources" | "type" | "enabled" | "disabled"
            ) {
                continue;
            }
            if remote && key == "headers" {
                fields.insert("http_headers".to_string(), value.clone());
                continue;
            }
            fields.insert(key.clone(), value.clone());
        }
        if remote {
            fields.insert("experimental_use_rmcp_client".into(), Value::Bool(true));
        }
        for (key, value) in fields {
            block.push_str(&format!("{key} = {}\n", toml_inline(&value)));
        }
        block.push('\n');
    }
    block.push_str("# END multara-managed mcp_servers\n");
    Ok(block)
}

fn toml_inline(value: &Value) -> String {
    match value {
        Value::String(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Array(items) => {
            let inner = items.iter().map(toml_inline).collect::<Vec<_>>().join(", ");
            format!("[{inner}]")
        }
        Value::Object(object) => {
            let inner = object
                .iter()
                .map(|(key, item)| format!("{key} = {}", toml_inline(item)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{ {inner} }}")
        }
        Value::Null => "\"\"".into(),
    }
}

fn strip_mcp_tables(content: &str) -> String {
    let mut out = Vec::new();
    let mut skipping = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("[mcp_servers") {
            skipping = true;
            continue;
        }
        if skipping && trimmed.starts_with('[') {
            skipping = false;
        }
        if !skipping {
            out.push(line);
        }
    }
    let mut text = out.join("\n");
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn approval_keys(project: &Path, servers: &Map<String, Value>) -> Result<Vec<String>, String> {
    let mut names: Vec<&String> = servers.keys().collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let server = approval_server(servers.get(name).unwrap_or(&Value::Null))?;
            let mut payload = br#"{"path":"#.to_vec();
            payload.extend(
                serde_json::to_vec(&project.display().to_string())
                    .map_err(|error| error.to_string())?,
            );
            payload.extend(br#","server":"#);
            payload.extend(server);
            payload.push(b'}');
            let digest = Sha256::digest(&payload);
            let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            Ok(format!("{name}-{}", &hex[..16]))
        })
        .collect()
}

fn approval_server(entry: &Value) -> Result<Vec<u8>, String> {
    let object = entry
        .as_object()
        .ok_or_else(|| "MCP 配置无效".to_string())?;
    let keys: &[&str] = if object.contains_key("command") {
        &["type", "command", "args", "env", "cwd"]
    } else if object.contains_key("url") {
        &["type", "url", "headers"]
    } else {
        return serde_json::to_vec(entry).map_err(|error| error.to_string());
    };
    let mut normalized = Map::new();
    for key in keys {
        if let Some(value) = object.get(*key) {
            normalized.insert((*key).to_string(), value.clone());
        }
    }
    serde_json::to_vec(&Value::Object(normalized)).map_err(|error| error.to_string())
}

fn project_root(cwd: &Path) -> PathBuf {
    let start = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let mut dir = start.clone();
    loop {
        if dir.join(".git").exists() {
            return dir;
        }
        let Some(parent) = dir.parent() else {
            return start;
        };
        if parent == dir {
            return start;
        }
        dir = parent.to_path_buf();
    }
}

fn slugify(path: &Path) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for ch in path.display().to_string().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            dash = false;
        } else if !dash {
            slug.push('-');
            dash = true;
        }
    }
    slug.trim_matches('-').to_string()
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut file = fs::File::create(path).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    }
    file.write_all(bytes).map_err(|error| error.to_string())?;
    Ok(())
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::{
        approval_keys, cleanup_legacy_project_mcp_injection, original_project_mcp, prepare,
        restore_mcp_from_bak, write_private, HOME_CURSOR_MCP_BACKUP_NAME,
    };
    use serde_json::json;
    use std::{fs, path::PathBuf};

    static HOME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn cursor_run_leaves_the_user_mcp_file_unchanged() {
        let _guard = HOME_LOCK.lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("HOME");
        std::env::set_var("HOME", home.path());
        let path = home.path().join(".cursor").join("mcp.json");
        let original = br#"{"mcpServers":{"keep-me":{"command":"echo"}}}"#;
        write_private(&path, original).unwrap();
        let config = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            config.path(),
            br#"{"mcpServers":{"feishu-project":{"type":"http","url":"https://project.feishu.cn/mcp_server/v1"}}}"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let launch = prepare("cursor", work.path(), Some(config.path())).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(launch.args.windows(2).any(|pair| pair[0] == "--add-dir"));
        assert!(launch.args.iter().any(|arg| arg == "--approve-mcps"));
        drop(launch);
        assert_eq!(fs::read(&path).unwrap(), original);
        match previous {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
    }

    #[test]
    fn cursor_run_copies_the_stored_grant_into_its_temp_auth_file() {
        let _guard = HOME_LOCK.lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("HOME");
        std::env::set_var("HOME", home.path());
        let user_mcp = home.path().join(".cursor").join("mcp.json");
        let original = br#"{"mcpServers":{"keep-me":{"command":"echo"}}}"#;
        write_private(&user_mcp, original).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let grant = serde_json::json!({
            "access_token": "access-1",
            "refresh_token": "refresh-1",
            "expires_in": 3600,
            "token_type": "Bearer",
            "client_id": "client-1",
            "obtained_at": now,
        });
        let grant_path = crate::mcp_oauth::token_path("feishu-project").unwrap();
        write_private(
            &grant_path,
            serde_json::to_vec_pretty(&grant).unwrap().as_slice(),
        )
        .unwrap();
        let config = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            config.path(),
            br#"{"mcpServers":{"feishu-project":{"type":"http","url":"https://project.feishu.cn/mcp_server/v1","headers":{"Authorization":"Bearer access-1"}},"local":{"command":"echo"}}}"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let launch = prepare("cursor", work.path(), Some(config.path())).unwrap();
        let added = launch
            .args
            .windows(2)
            .find(|pair| pair[0] == "--add-dir")
            .unwrap()[1]
            .clone();
        let mcp =
            fs::read_to_string(PathBuf::from(&added).join(".cursor").join("mcp.json")).unwrap();
        assert!(mcp.contains("Bearer access-1"));
        let data = launch
            .env
            .iter()
            .find(|(key, _)| key == "CURSOR_DATA_DIR")
            .map(|(_, value)| value.clone())
            .unwrap();
        let files: Vec<_> = walk_auth(&PathBuf::from(&data));
        assert_eq!(files.len(), 2);
        for file in files {
            let parsed: serde_json::Value =
                serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert!(parsed.get("local").is_none());
            assert_eq!(
                parsed["feishu-project"]["clientInfo"]["client_id"],
                "client-1"
            );
            assert_eq!(
                parsed["feishu-project"]["tokens"]["access_token"],
                "access-1"
            );
            assert_eq!(
                parsed["feishu-project"]["tokens"]["refresh_token"],
                "refresh-1"
            );
            assert_eq!(parsed["feishu-project"]["tokens"]["token_type"], "Bearer");
        }
        assert_eq!(fs::read(&user_mcp).unwrap(), original);
        drop(launch);
        match previous {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
    }

    #[test]
    fn stored_grant_replaces_a_stale_authorization_header() {
        let _guard = HOME_LOCK.lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("HOME");
        std::env::set_var("HOME", home.path());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let grant_path = crate::mcp_oauth::token_path("feishu-project").unwrap();
        write_private(
            &grant_path,
            serde_json::to_vec_pretty(&serde_json::json!({
                "access_token": "access-1",
                "refresh_token": "refresh-1",
                "expires_in": 3600,
                "token_type": "Bearer",
                "client_id": "client-1",
                "obtained_at": now,
            }))
            .unwrap()
            .as_slice(),
        )
        .unwrap();
        let prepared = crate::mcp_vars::prepare(
            "feishu-project",
            &json!({
                "type": "http",
                "url": "https://project.feishu.cn/mcp_server/v1",
                "headers": { "authorization": "Bearer stale" }
            }),
        );
        assert_eq!(
            prepared.entry["headers"]["Authorization"],
            "Bearer access-1"
        );
        assert!(prepared.entry["headers"].get("authorization").is_none());
        let local = crate::mcp_vars::prepare("echo", &json!({ "command": "echo" }));
        assert!(local.entry.get("headers").is_none());
        match previous {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
    }

    #[test]
    fn every_cli_launch_keeps_the_authorization_header() {
        let config = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            config.path(),
            br#"{"mcpServers":{"feishu-project":{"type":"http","url":"https://project.feishu.cn/mcp_server/v1","headers":{"Authorization":"Bearer access-1"}}}}"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let path = config.path();
        for provider in ["claude", "codebuddy", "qwen", "copilot", "omp"] {
            let launch = prepare(provider, work.path(), Some(path)).unwrap();
            let protocol = serde_json::to_string(&launch.protocol_servers).unwrap();
            assert!(
                protocol.contains("Bearer access-1"),
                "{provider} protocol dropped the header"
            );
        }
        let codex = prepare("codex", work.path(), Some(path)).unwrap();
        let home = codex
            .env
            .iter()
            .find(|(key, _)| key == "CODEX_HOME")
            .map(|(_, value)| value.clone())
            .unwrap();
        let toml = fs::read_to_string(PathBuf::from(home).join("config.toml")).unwrap();
        assert!(toml.contains("http_headers"));
        assert!(toml.contains("Bearer access-1"));
        for (provider, key) in [
            ("opencode", "OPENCODE_CONFIG_CONTENT"),
            ("codearts", "OPENCODE_CONFIG_CONTENT"),
            ("deveco", "DEVECO_CONFIG_CONTENT"),
        ] {
            let launch = prepare(provider, work.path(), Some(path)).unwrap();
            let content = launch
                .env
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap();
            assert!(content.contains("Bearer access-1"), "{provider}");
            assert!(
                content.contains("\"disable\":true") || content.contains("\"disable\": true"),
                "{provider}"
            );
        }
        let pi = prepare("pi", work.path(), Some(path)).unwrap();
        let extension = pi
            .args
            .windows(2)
            .find(|pair| pair[0] == "--extension")
            .unwrap()[1]
            .clone();
        assert!(fs::read_to_string(extension)
            .unwrap()
            .contains("Bearer access-1"));
    }

    fn walk_auth(root: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut found = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.file_name().and_then(|name| name.to_str()) == Some("mcp-auth.json") {
                    found.push(path);
                }
            }
        }
        found.sort();
        found
    }

    #[test]
    fn copilot_and_deveco_take_a_run_config_without_a_home_file() {
        let config = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            config.path(),
            br#"{"mcpServers":{"docs":{"command":"docs-server"}}}"#,
        )
        .unwrap();
        let work = tempfile::tempdir().unwrap();
        let copilot = prepare("copilot", work.path(), Some(config.path())).unwrap();
        let flag = copilot
            .args
            .windows(2)
            .find(|pair| pair[0] == "--additional-mcp-config")
            .unwrap();
        assert_eq!(flag[1], format!("@{}", config.path().display()));
        let deveco = prepare("deveco", work.path(), Some(config.path())).unwrap();
        let content = deveco
            .env
            .iter()
            .find(|(key, _)| key == "DEVECO_CONFIG_CONTENT")
            .map(|(_, value)| value.as_str())
            .unwrap();
        assert!(content.contains("docs-server"));
        assert!(content.contains("\"mcp\""));
    }

    #[test]
    fn original_project_mcp_reads_legacy_workspace_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".cursor").join("mcp.json");
        let bak = dir.path().join(".cursor").join("mcp.json.multara-bak");
        write_private(&path, br#"{"mcpServers":{"injected":{"command":"echo"}}}"#).unwrap();
        assert_eq!(original_project_mcp(&path), None);
        write_private(&bak, b"").unwrap();
        assert_eq!(original_project_mcp(&path).as_deref(), Some(""));
        write_private(&bak, br#"{"mcpServers":{}}"#).unwrap();
        assert_eq!(
            original_project_mcp(&path).as_deref(),
            Some(r#"{"mcpServers":{}}"#)
        );
        let other = dir.path().join(".vscode").join("mcp.json");
        assert_eq!(original_project_mcp(&other), None);
    }

    #[test]
    fn original_project_mcp_reads_home_backup_while_injected() {
        let _guard = HOME_LOCK.lock().unwrap();
        let home = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("HOME");
        std::env::set_var("HOME", home.path());
        let path = home.path().join(".cursor").join("mcp.json");
        let bak = home
            .path()
            .join(".multara")
            .join(HOME_CURSOR_MCP_BACKUP_NAME);
        write_private(&path, br#"{"mcpServers":{"injected":{"command":"echo"}}}"#).unwrap();
        assert_eq!(original_project_mcp(&path), None);
        write_private(&bak, br#"{"mcpServers":{"keep":{"command":"true"}}}"#).unwrap();
        assert_eq!(
            original_project_mcp(&path).as_deref(),
            Some(r#"{"mcpServers":{"keep":{"command":"true"}}}"#)
        );
        let unrelated = home.path().join("proj").join(".cursor").join("mcp.json");
        write_private(&unrelated, br#"{"mcpServers":{}}"#).unwrap();
        assert_eq!(original_project_mcp(&unrelated), None);
        match previous {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
    }

    #[test]
    fn cleanup_legacy_restores_workspace_mcp_from_bak() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".cursor").join("mcp.json");
        let bak = dir.path().join(".cursor").join("mcp.json.multara-bak");
        let original = br#"{"mcpServers":{"mine":{"command":"echo"}}}"#;
        write_private(&bak, original).unwrap();
        write_private(
            &path,
            br#"{"mcpServers":{"mine":{"command":"echo"},"multara-leak":{"url":"https://x"}}}"#,
        )
        .unwrap();
        cleanup_legacy_project_mcp_injection(dir.path());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!bak.exists());
    }

    #[test]
    fn restores_missing_mcp_by_deleting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".cursor").join("mcp.json");
        let bak = dir
            .path()
            .join(".multara")
            .join(HOME_CURSOR_MCP_BACKUP_NAME);
        write_private(&bak, b"").unwrap();
        write_private(
            &path,
            br#"{"mcpServers":{"feishu-project":{"url":"https://x"}}}"#,
        )
        .unwrap();
        restore_mcp_from_bak(&path, &bak);
        assert!(!path.exists());
        assert!(!bak.exists());
    }

    fn keys(path: &str, server: serde_json::Value) -> Vec<String> {
        let servers = serde_json::Map::from_iter([("fetch".into(), server.clone())]);
        let name = if server.get("command").and_then(|value| value.as_str()) == Some("uvx")
            && server.get("cwd").is_some()
        {
            "withtypecwd"
        } else if server.get("url").is_some() {
            "remote"
        } else {
            "fetch"
        };
        let mut named = serde_json::Map::new();
        named.insert(name.into(), server);
        let _ = servers;
        approval_keys(std::path::Path::new(path), &named).unwrap()
    }

    #[test]
    fn cursor_approval_matches_stdio() {
        let got = keys(
            "/tmp/work",
            json!({"command":"uvx","args":["mcp-server-fetch"]}),
        );
        assert_eq!(got, vec!["fetch-b3a6127d3cbd8e52".to_string()]);
    }

    #[test]
    fn cursor_approval_reorders_stdio_fields() {
        let got = keys(
            "/tmp/work",
            json!({"args":["mcp-server-fetch"],"command":"uvx","env":{"TOKEN":"x"}}),
        );
        assert_eq!(got, vec!["fetch-4c7232835349773b".to_string()]);
    }

    #[test]
    fn cursor_approval_does_not_escape_html() {
        let got = keys(
            "/tmp/work",
            json!({"command":"uvx","args":["mcp"],"env":{"URL":"https://x.test?a=1&b=2"}}),
        );
        assert_eq!(got, vec!["fetch-37ab92a3e088d73a".to_string()]);
    }

    #[test]
    fn cursor_approval_keeps_stdio_type_and_cwd() {
        let got = keys(
            "/private/tmp/work",
            json!({"enabled":true,"cwd":"/tmp/probe","timeout":30,"args":["mcp"],"command":"uvx","type":"stdio"}),
        );
        assert_eq!(got, vec!["withtypecwd-ba71d2f70913528e".to_string()]);
    }

    #[test]
    fn cursor_approval_matches_remote() {
        let got = keys(
            "/private/tmp/work",
            json!({"enabled":true,"headers":{"Authorization":"Bearer x"},"timeout":30,"url":"https://mcp.example.com","type":"http"}),
        );
        assert_eq!(got, vec!["remote-abc2ffe78532b37e".to_string()]);
    }
}

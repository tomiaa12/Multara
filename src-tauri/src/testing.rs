use crate::{database::AppState, device};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::{Arc, LazyLock, Mutex, OnceLock},
    time::Duration,
};
use tauri::Manager;
use tauri::State;
mod jobs;
pub use jobs::*;

type Session = Arc<Mutex<Child>>;
static WEB: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);
static WEB_BRIDGE: OnceLock<u16> = OnceLock::new();
const WEB_IO_WAIT: Duration = Duration::from_secs(90);
fn err(e: impl ToString) -> String {
    e.to_string()
}

#[tauri::command]
pub fn test_data(
    state: State<'_, AppState>,
    key: String,
    data: Option<String>,
) -> Result<Option<String>, String> {
    let db = state.lock_db()?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS testing_data(id TEXT PRIMARY KEY, data TEXT NOT NULL)",
    )
    .map_err(err)?;
    if let Some(value) = data {
        if value.is_empty() {
            db.execute("DELETE FROM testing_data WHERE id=?1", [key])
                .map_err(err)?;
        } else {
            db.execute(
                "INSERT OR REPLACE INTO testing_data VALUES(?1,?2)",
                [key, value],
            )
            .map_err(err)?;
        }
        return Ok(None);
    }
    db.query_row("SELECT data FROM testing_data WHERE id=?1", [key], |r| {
        r.get(0)
    })
    .optional()
    .map_err(err)
}

#[tauri::command]
pub async fn test_advice(
    app: tauri::AppHandle,
    prompt: String,
    agent_id: Option<String>,
) -> Result<String, String> {
    let agent_id = {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        test_agent(&db, agent_id.as_deref())?
    };
    tauri::async_runtime::spawn_blocking(move || {
        crate::executor::generate_text(
            &app,
            &prompt,
            "QA",
            Duration::from_secs(120),
            Some(&agent_id),
        )
    })
    .await
    .map_err(err)?
}

fn test_agent(db: &rusqlite::Connection, requested: Option<&str>) -> Result<String, String> {
    let requested = requested
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("miku");
    let id=db.query_row(
        "SELECT id FROM agents WHERE id=?1 OR (system_key='miku' AND ?1='miku') ORDER BY CASE WHEN id=?1 THEN 0 ELSE 1 END LIMIT 1",
        [requested],|row|row.get::<_,String>(0)).optional().map_err(err)?;
    id.ok_or_else(|| format!("找不到测试智能体 {requested}，请重新选择"))
}

#[cfg(test)]
mod agent_tests {
    #[test]
    fn defaults_to_miku_and_respects_selected_agent() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE agents(id TEXT PRIMARY KEY,system_key TEXT); INSERT INTO agents VALUES('custom-miku','miku'),('reviewer',NULL);").unwrap();
        assert_eq!(super::test_agent(&db, None).unwrap(), "custom-miku");
        assert_eq!(super::test_agent(&db, Some("")).unwrap(), "custom-miku");
        assert_eq!(
            super::test_agent(&db, Some("reviewer")).unwrap(),
            "reviewer"
        );
        assert!(super::test_agent(&db, Some("deleted")).is_err());
    }
}

fn web_command() -> Result<Command, String> {
    let node = crate::device_hub::find_node().ok_or("找不到 Node.js")?;
    let mut cmd = crate::process::command(&node);
    #[cfg(debug_assertions)]
    cmd.current_dir(env!("CARGO_MANIFEST_DIR"));
    #[cfg(not(debug_assertions))]
    cmd.current_dir(
        std::env::current_exe()
            .map_err(err)?
            .parent()
            .ok_or("Missing app directory")?,
    );
    prepend_node_bin(&mut cmd, &node);
    if let Some(path) = modules_path() {
        cmd.env("NODE_PATH", path);
    } else if let Some(path) = std::env::var_os("MULTARA_PLAYWRIGHT_MODULES") {
        cmd.env("NODE_PATH", path);
    }
    Ok(cmd)
}

/// 安装版从 App 包目录启动，向上找不到仓库里的 node_modules。
/// 装好的 Playwright 固定放在应用数据目录，网页测试只从这里或 MULTARA_PLAYWRIGHT_MODULES 加载。
fn playwright_home() -> std::path::PathBuf {
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let mut path = std::path::PathBuf::from(home);
        if cfg!(target_os = "macos") {
            path.push("Library/Application Support/com.multara.desktop/playwright");
        } else if cfg!(windows) {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                return std::path::PathBuf::from(appdata).join("com.multara.desktop/playwright");
            }
            path.push("AppData/Roaming/com.multara.desktop/playwright");
        } else {
            path.push(".local/share/com.multara.desktop/playwright");
        }
        return path;
    }
    std::env::temp_dir().join("multara-playwright")
}

fn has_playwright(modules: &std::path::Path) -> bool {
    modules.join("playwright/package.json").is_file()
}

fn modules_path() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("MULTARA_PLAYWRIGHT_MODULES") {
        let path = std::path::PathBuf::from(path);
        if has_playwright(&path) {
            return Some(path);
        }
    }
    let bundled = playwright_home().join("node_modules");
    if has_playwright(&bundled) {
        return Some(bundled);
    }
    #[cfg(debug_assertions)]
    {
        let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../node_modules");
        if has_playwright(&repo) {
            return Some(repo);
        }
    }
    None
}

fn prepend_node_bin(cmd: &mut Command, node: &std::path::Path) {
    let Some(dir) = node.parent() else {
        return;
    };
    let mut path = dir.as_os_str().to_os_string();
    path.push(if cfg!(windows) { ";" } else { ":" });
    path.push(std::env::var_os("PATH").unwrap_or_default());
    cmd.env("PATH", path);
}

fn output_tail(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(stderr).trim().to_string();
    if text.is_empty() {
        text = String::from_utf8_lossy(stdout).trim().to_string();
    }
    let count = text.chars().count();
    if count <= 700 {
        return text;
    }
    text.chars().skip(count - 700).collect()
}

const BROWSER_PROBE: &str = r#"const {chromium,webkit}=require('playwright'),fs=require('fs');
(async()=>{
  const ready=[];
  for (const [name,driver] of [['chromium',chromium],['webkit',webkit]]) {
    let exe='';
    try { exe=driver.executablePath(); } catch { continue; }
    if (!fs.existsSync(exe)) continue;
    try {
      const browser=await driver.launch({timeout:20000});
      await browser.close();
      ready.push(name);
    } catch {}
  }
  console.log(ready.join(','));
})().catch(error=>{ console.error(error && error.message || error); process.exit(1); });"#;

fn probe_browsers() -> Result<Vec<String>, String> {
    let result = web_command()?
        .args(["-e", BROWSER_PROBE])
        .output()
        .map_err(err)?;
    if !result.status.success() {
        return Err(output_tail(&result.stdout, &result.stderr));
    }
    Ok(String::from_utf8_lossy(&result.stdout)
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|name| *name == "chromium" || *name == "webkit")
        .map(str::to_string)
        .collect())
}

fn install_web() -> Result<String, String> {
    let node = crate::device_hub::find_node().ok_or("找不到 Node.js")?;
    let modules = if let Some(path) = modules_path() {
        path
    } else {
        let home = playwright_home();
        std::fs::create_dir_all(&home).map_err(err)?;
        let npm_name = if cfg!(windows) { "npm.cmd" } else { "npm" };
        let npm = node.parent().ok_or("找不到 npm")?.join(npm_name);
        let mut cmd = crate::process::command(&npm);
        cmd.current_dir(&home);
        prepend_node_bin(&mut cmd, &node);
        let output = cmd
            .args(["install", "playwright@1.64.1", "--no-fund", "--no-audit"])
            .output()
            .map_err(err)?;
        if !output.status.success() {
            return Err(format!(
                "安装 Playwright 失败\n{}",
                output_tail(&output.stdout, &output.stderr)
            ));
        }
        home.join("node_modules")
    };
    let cli = modules.join("playwright/cli.js");
    if !cli.is_file() {
        return Err("Playwright 未安装完整".into());
    }
    let mut cmd = crate::process::command(&node);
    prepend_node_bin(&mut cmd, &node);
    cmd.env("NODE_PATH", &modules);
    let output = cmd
        .arg(&cli)
        .args(["install", "chromium", "webkit"])
        .output()
        .map_err(err)?;
    if !output.status.success() {
        return Err(format!(
            "安装浏览器失败\n{}",
            output_tail(&output.stdout, &output.stderr)
        ));
    }
    Ok("已安装 Playwright、Chromium 和 WebKit".into())
}

#[tauri::command]
pub async fn test_readiness() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let node = crate::device_hub::find_node().is_some();
        let modules = modules_path();
        let mut browsers = Vec::new();
        let playwright = if node && modules.is_some() {
            match probe_browsers() {
                Ok(found) => {
                    browsers = found;
                    true
                }
                Err(_) => false,
            }
        } else {
            false
        };
        let maestro = crate::process::command("maestro")
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);
        Ok(json!({
            "node": node,
            "playwright": playwright,
            "browsers": browsers,
            "maestro": maestro,
            "home": playwright_home(),
        }))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn test_install() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(install_web)
        .await
        .map_err(err)?
}
#[tauri::command]
pub fn test_findings(app: tauri::AppHandle, owner: String) -> Result<Value, String> {
    let path = output_dir(&app, &owner)?.join("findings.json");
    let meta = path.symlink_metadata().map_err(err)?;
    if !meta.is_file() || meta.len() > 4_194_304 {
        return Err("Invalid findings.json".into());
    }
    let text = std::fs::read_to_string(path).map_err(err)?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(err)
}

#[tauri::command]
pub fn test_reveal(app: tauri::AppHandle, owner: String) -> Result<(), String> {
    crate::files::reveal_path(&output_dir(&app, &owner)?)
}
#[tauri::command]
pub async fn test_environment(plan: Value, state: State<'_, AppState>) -> Result<String, String> {
    if !matches!(plan["mode"].as_str(), Some("步骤" | "机器人" | "ECR")) {
        let db = state.lock_db()?;
        test_agent(&db, plan["agentId"].as_str())?;
    }
    tauri::async_runtime::spawn_blocking(move||{
        if plan["platform"]=="web" {
            let result=web_command()?.args(["-e",r#"const pw=require('playwright'),fs=require('node:fs');
            const available=['chromium','webkit'].filter(k=>fs.existsSync(pw[k].executablePath()));
            if(process.platform==='win32'&&[process.env['ProgramFiles(x86)'],process.env.ProgramFiles,process.env.LOCALAPPDATA].some(dir=>dir&&fs.existsSync(dir+'/Microsoft/Edge/Application/msedge.exe')))available.push('chromium (Edge)');
            console.log(available.join(', '))"#]).output().map_err(err)?;
            if !result.status.success(){return Err("找不到 Playwright，请设置 MULTARA_PLAYWRIGHT_MODULES 指向含 playwright 的 node_modules 目录并重启".to_string())}
            let engines=String::from_utf8_lossy(&result.stdout);
            if engines.trim().is_empty()|| !engines.contains(plan["engine"].as_str().unwrap_or("")){return Err("缺少所选浏览器，请安装对应的 Playwright 浏览器".into())}
            return Ok(format!("可用浏览器 {}",engines.trim()))
        }
        if plan["mode"]=="ECR" {
            let root=std::path::Path::new(plan["ecr"].as_str().unwrap_or(""));
            if !root.join("packages/cli/src/main.ts").is_file()||!root.join("packages/adapter-maestro/src/index.ts").is_file(){return Err("未找到 ECR CLI 或 Maestro 适配器".into())}
            if crate::device_hub::find_node().is_none()||crate::process::command("maestro").arg("--version").output().map_or(true,|out|!out.status.success()){return Err("请安装 Node.js 和 Maestro CLI".into())}
        }
        if plan["command"]!=""{
            if !std::path::Path::new(plan["root"].as_str().unwrap_or("")).is_dir(){return Err("构建目录不存在".into())}
        }else if let Some(path)=plan["package"].as_str().filter(|x|!x.is_empty()){
            if plan["devices"].as_array().is_some_and(|ds|ds.iter().any(|d|!d.as_str().unwrap_or("").starts_with("ssh:")))&&!std::path::Path::new(path).exists(){return Err("安装包路径不存在".into())}
        }
        Ok("已检查设备和本机路径".into())
    }).await.map_err(err)?
}

fn browser(id: String, action: Value) -> Result<Value, String> {
    let session = {
        let mut sessions = WEB.lock().map_err(err)?;
        if action["op"] == "close" {
            let session = sessions.remove(&id);
            drop(sessions);
            if let Some(s) = session {
                let mut child = s.lock().map_err(err)?;
                drop(child.stdin.take());
                let status = child.wait().map_err(err)?;
                if !status.success() {
                    return Err(format!("浏览器退出异常 {status}"));
                }
            }
            return Ok(Value::Null);
        }
        if action["op"] == "open" {
            if sessions.contains_key(&id) {
                return Err("Session already exists".into());
            }
            let mut cmd = web_command()?;
            let child = cmd
                .args(["-e", include_str!("testing.cjs")])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(err)?;
            sessions.insert(id.clone(), Arc::new(Mutex::new(child)));
        }
        sessions.get(&id).cloned().ok_or("Session missing")?
    };
    let mut c = session.lock().map_err(err)?;
    writeln!(c.stdin.as_mut().ok_or("Session closed")?, "{}", action).map_err(err)?;
    let mut line = String::new();
    BufReader::new(c.stdout.as_mut().ok_or("Session closed")?)
        .read_line(&mut line)
        .map_err(err)?;
    if line.is_empty() {
        return Err("Browser stopped. Check Node.js, playwright and browser installation.".into());
    }
    serde_json::from_str(&line).map_err(err)
}

#[tauri::command]
pub async fn test_step(id: String, action: Value, app: tauri::AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || run_step(id, action, app))
        .await
        .map_err(err)?
}

fn run_step(id: String, action: Value, app: tauri::AppHandle) -> Result<Value, String> {
    let op = action["op"].as_str().ok_or("Missing action")?;
    let value = action["value"].as_str().unwrap_or("");
    if id.starts_with("web:") {
        if op == "open" && !["http://", "https://"].iter().any(|p| value.starts_with(p)) {
            return Err("HTTP(S) only".into());
        }
        let recording = op == "open" && action["record"] == true;
        let mut action = action;
        if recording {
            let dir = output_dir(&app, id.trim_start_matches("web:"))?;
            action["videoDir"] = json!(dir);
        }
        return browser(id, action);
    }
    let owner = action["owner"].as_str().ok_or("Missing lease")?;
    check_owner(&id, owner)?;
    let call = |verb: &str, args: &[&str]| {
        let mut a = vec!["device".to_string(), verb.to_string(), id.clone()];
        a.extend(args.iter().map(|s| s.to_string()));
        device::cli(&a)
    };
    match op {
        "record" => {
            let path = output_dir(&app, owner)?.join("capture.mp4");
            call("record", &["start", path.to_str().ok_or("Invalid path")?])?;
            return Ok(json!({"video":path}));
        }
        "stopRecord" => {
            call("record", &["stop"])?;
            return Ok(Value::Null);
        }
        "settings" => {
            call(
                "settings",
                &[value, action["setting"].as_str().ok_or("Invalid setting")?],
            )?;
            return Ok(Value::Null);
        }
        "open" => {
            if let Some(path) = action["package"].as_str().filter(|s| !s.is_empty()) {
                call("install", &[path])?;
            }
            call("open", &[value, "--relaunch"])?;
        }
        "click" => {
            call("press", &[value])?;
        }
        "fill" => {
            let (field, text) = value.split_once('=').ok_or("Expected @eN=text")?;
            call("fill", &[field, text])?;
        }
        "back" => {
            call("gesture", &["back"])?;
        }
        "scroll" => {
            call("gesture", &["scroll", "down"])?;
        }
        "snapshot" => (),
        _ => return Err("Unsupported action".into()),
    }
    std::thread::sleep(Duration::from_millis(if op == "open" { 1500 } else { 400 }));
    let shot = device::screenshot(&id)?;
    let tree = call("snapshot", &[]).unwrap_or_else(|e| format!("snapshot unavailable: {e}"));
    Ok(
        json!({"image":shot.png_base64,"tree":tree,"logs":[],"width":shot.width,"height":shot.height}),
    )
}

fn web_bridge() -> Result<u16, String> {
    if let Some(port) = WEB_BRIDGE.get() {
        return Ok(*port);
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(err)?;
    let port = listener.local_addr().map_err(err)?.port();
    if WEB_BRIDGE.set(port).is_ok() {
        std::thread::spawn(move || web_serve(listener));
    }
    Ok(*WEB_BRIDGE.get().unwrap_or(&port))
}

fn web_serve(listener: TcpListener) {
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else {
            continue;
        };
        let _ = stream.set_read_timeout(Some(WEB_IO_WAIT));
        let _ = stream.set_write_timeout(Some(WEB_IO_WAIT));
        let Ok(cloned) = stream.try_clone() else {
            continue;
        };
        let mut line = String::new();
        if BufReader::new(cloned).read_line(&mut line).is_err() {
            continue;
        }
        let action: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
        let id = action["id"].as_str().unwrap_or("").to_string();
        let shot = action["shot"] == true;
        let mut reply = browser(id, action).unwrap_or_else(|error| json!({"error": error}));
        if !shot {
            if let Some(obj) = reply.as_object_mut() {
                obj.remove("image");
            }
        }
        let _ = writeln!(stream, "{reply}");
    }
}

pub fn web_cli(args: &[String]) -> Result<String, String> {
    let port = std::env::var("MULTARA_WEB_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .filter(|port| *port > 0)
        .ok_or_else(|| "网页测试通道未开启".to_string())?;
    let verb = args.get(1).map(String::as_str).unwrap_or("");
    let id = args.get(2).map(String::as_str).ok_or_else(|| {
        "multara web snapshot|screen|click|fill|tap|type|enter|scroll|back <session>".to_string()
    })?;
    let mut action = json!({"id": id, "op": verb});
    match verb {
        "snapshot" => {}
        "screen" => {
            action["op"] = json!("snapshot");
            action["shot"] = json!(true);
        }
        "click" | "fill" | "tap" | "type" => {
            let value = args[3..].join(" ");
            if value.trim().is_empty() {
                return Err(format!("multara web {verb} <session> <text>"));
            }
            action["value"] = json!(value);
        }
        "scroll" => action["value"] = json!(args.get(3)),
        "back" | "enter" => {}
        _ => {
            return Err(
                "multara web snapshot|screen|click|fill|tap|type|enter|scroll|back <session>"
                    .into(),
            )
        }
    }
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(err)?;
    stream.set_read_timeout(Some(WEB_IO_WAIT)).map_err(err)?;
    stream.set_write_timeout(Some(WEB_IO_WAIT)).map_err(err)?;
    writeln!(stream, "{action}").map_err(err)?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(err)?;
    if line.is_empty() {
        return Err("网页测试通道没有响应".into());
    }
    let value: Value = serde_json::from_str(&line).map_err(err)?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(error.to_string());
    }
    if verb == "screen" {
        let file = args
            .get(3)
            .map(String::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| "multara web screen <session> <file.png>".to_string())?;
        let image = value.get("image").and_then(Value::as_str).unwrap_or("");
        let bytes = STANDARD.decode(image).map_err(err)?;
        std::fs::write(file, bytes).map_err(err)?;
        let tree = value["tree"].as_str().unwrap_or_default();
        return Ok(format!("saved {file}\n{tree}"));
    }
    if verb == "snapshot" {
        return Ok(value
            .get("tree")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string());
    }
    Ok(format!(
        "done: {verb}\n{}",
        value["tree"].as_str().unwrap_or_default()
    ))
}

#[tauri::command]
pub async fn test_drive(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    progress: Option<tauri::ipc::JavaScriptChannelId>,
    prompt: String,
    agent_id: Option<String>,
    owner: String,
    timeout_secs: u64,
) -> Result<Value, String> {
    let agent_id = {
        let state = app.state::<AppState>();
        let db = state.lock_db()?;
        test_agent(&db, agent_id.as_deref())?
    };
    let progress = progress.map(|id| id.channel_on(webview));
    let port = web_bridge()?;
    let dir = output_dir(&app, &owner)?;
    let work = dir.clone();
    let text = tauri::async_runtime::spawn_blocking(move || {
        crate::executor::drive_agent(
            &app,
            &prompt,
            &work,
            Duration::from_secs(timeout_secs.max(1)),
            Some(&agent_id),
            port,
            progress,
        )
    })
    .await
    .map_err(err)??;
    let report = std::fs::read_to_string(dir.join("report.md")).unwrap_or_default();
    let findings = std::fs::read_to_string(dir.join("findings.json")).unwrap_or_default();
    let mut files = std::fs::read_dir(&dir)
        .map_err(err)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        })
        .collect::<Vec<_>>();
    files.sort();
    let mut shots = Vec::new();
    for path in files {
        let bytes = std::fs::read(&path).map_err(err)?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("shot.png");
        shots.push(json!({"name": name, "image": STANDARD.encode(bytes)}));
    }
    Ok(json!({"report": report, "findings": findings, "shots": shots, "text": text}))
}

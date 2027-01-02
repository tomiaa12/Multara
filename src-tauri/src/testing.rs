use crate::{database::AppState, device};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex, OnceLock,
    },
    time::{Duration, SystemTime},
};
use tauri::{Emitter, Manager, State};
pub mod cli;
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

struct ProgressPiece {
    text: String,
    replace: bool,
}

#[derive(Default)]
struct ProgressSplitter {
    pending: Vec<u8>,
    cr: bool,
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn clip_progress(text: &str) -> String {
    let mut chars = text.chars();
    let clipped: String = chars.by_ref().take(240).collect();
    if chars.next().is_some() {
        format!("{clipped}…")
    } else {
        clipped
    }
}

impl ProgressSplitter {
    fn take(&mut self) -> String {
        let raw = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        clip_progress(strip_ansi(&raw).trim())
    }

    fn emit(&mut self, out: &mut Vec<ProgressPiece>, replace: bool) {
        let text = self.take();
        if text.is_empty() {
            return;
        }
        out.push(ProgressPiece { text, replace });
    }

    fn push_byte(&mut self, byte: u8, out: &mut Vec<ProgressPiece>) {
        if self.cr {
            self.cr = false;
            if byte == b'\n' {
                self.emit(out, false);
                return;
            }
            self.emit(out, true);
        }
        if byte == b'\r' {
            self.cr = true;
            return;
        }
        if byte == b'\n' {
            self.emit(out, false);
            return;
        }
        if self.pending.len() < 2048 {
            self.pending.push(byte);
        }
    }

    fn push(&mut self, chunk: &[u8]) -> Vec<ProgressPiece> {
        let mut out = Vec::new();
        for &byte in chunk {
            self.push_byte(byte, &mut out);
        }
        out
    }

    fn finish(&mut self) -> Vec<ProgressPiece> {
        let mut out = Vec::new();
        if self.cr {
            self.cr = false;
            self.emit(&mut out, true);
        } else if !self.pending.is_empty() {
            self.emit(&mut out, false);
        }
        out
    }
}

fn browser_download_label(filename: &str) -> &'static str {
    let lower = filename.to_ascii_lowercase();
    if lower.contains("headless-shell") {
        "Chromium Headless Shell"
    } else if lower.contains("chromium") {
        "Chromium"
    } else if lower.contains("webkit") {
        "WebKit"
    } else if lower.contains("firefox") {
        "Firefox"
    } else if lower.contains("ffmpeg") {
        "FFmpeg"
    } else {
        "Browser"
    }
}

fn executable_label(name: &str) -> &'static str {
    browser_download_label(&format!("playwright-download-{name}.zip"))
}

#[cfg(test)]
fn format_download_size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
}

struct ActiveDownload {
    label: &'static str,
    received: u64,
}

/// 临时目录里的 zip 是已经写到磁盘的字节，比 Playwright 每 10% 打一行更接近真实进度。
fn latest_download(started: SystemTime) -> Option<ActiveDownload> {
    let cutoff = started
        .checked_sub(Duration::from_secs(2))
        .unwrap_or(started);
    let mut best: Option<(SystemTime, ActiveDownload)> = None;
    let entries = std::fs::read_dir(std::env::temp_dir()).ok()?;
    for entry in entries.flatten() {
        let dir_name = entry.file_name();
        let dir_name = dir_name.to_string_lossy();
        if !dir_name.starts_with("playwright-download-") {
            continue;
        }
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let files = match std::fs::read_dir(&dir) {
            Ok(files) => files,
            Err(_) => continue,
        };
        for file in files.flatten() {
            let filename = file.file_name();
            let filename = filename.to_string_lossy();
            if !filename.ends_with(".zip") {
                continue;
            }
            let meta = match file.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if modified < cutoff {
                continue;
            }
            let current = ActiveDownload {
                label: browser_download_label(&filename),
                received: meta.len(),
            };
            if best
                .as_ref()
                .map(|(time, _)| modified >= *time)
                .unwrap_or(true)
            {
                best = Some((modified, current));
            }
        }
    }
    best.map(|(_, download)| download)
}

fn parse_download_url(line: &str) -> Option<&str> {
    let marker = " from https://";
    let start = line.rfind(marker)? + " from ".len();
    let url = line[start..]
        .split_whitespace()
        .next()?
        .trim_matches(|ch: char| matches!(ch, ')' | ']' | '>' | '"' | '\''));
    url.starts_with("https://").then_some(url)
}

fn parse_download_name(line: &str) -> Option<&str> {
    if !line.starts_with("Downloading ") {
        return None;
    }
    let rest = line.split("(playwright ").nth(1)?;
    let name = rest.split(" v").next()?.trim();
    (!name.is_empty()).then_some(name)
}

fn parse_download_total(line: &str) -> Option<u64> {
    let marker = "% of ";
    let start = line.find(marker)? + marker.len();
    let number: String = line[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect();
    let mib: f64 = number.parse().ok()?;
    if !(mib > 0.0) || !line[start + number.len()..].trim_start().starts_with("MiB") {
        return None;
    }
    Some((mib * 1024.0 * 1024.0).round() as u64)
}

fn download_finished(line: &str) -> bool {
    line.contains(" downloaded to ")
}

fn header_content_length(headers: &str) -> Option<u64> {
    let mut found = None;
    for line in headers.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if !name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        if let Ok(size) = value.trim().parse::<u64>() {
            if size > 0 {
                found = Some(size);
            }
        }
    }
    found
}

fn probe_content_length(url: &str) -> Option<u64> {
    if !url.starts_with("https://") {
        return None;
    }
    let output = crate::process::command("curl")
        .args(["-sI", "-L", "--max-time", "20", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    header_content_length(&String::from_utf8_lossy(&output.stdout))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlanPhase {
    Package,
    Download,
    Extract,
}

impl PlanPhase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Package => "package",
            Self::Download => "download",
            Self::Extract => "extract",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StepState {
    Wait,
    Run,
    Done,
}

impl StepState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Wait => "wait",
            Self::Run => "run",
            Self::Done => "done",
        }
    }
}

#[derive(Clone)]
struct PlanStep {
    label: String,
    state: StepState,
    received: u64,
    total: u64,
}

fn download_nearly_done(received: u64, total: u64) -> bool {
    total > 0 && received.saturating_mul(100) >= total.saturating_mul(98)
}

fn wait_step(label: &str) -> PlanStep {
    PlanStep {
        label: label.to_string(),
        state: StepState::Wait,
        received: 0,
        total: 0,
    }
}

fn plan_run(label: &str) -> PlanStep {
    PlanStep {
        label: label.to_string(),
        state: StepState::Run,
        received: 0,
        total: 0,
    }
}

struct InstallPlan {
    phase: PlanPhase,
    steps: Vec<PlanStep>,
}

impl InstallPlan {
    fn package_and_browsers() -> Self {
        Self {
            phase: PlanPhase::Package,
            steps: vec![
                plan_run("Playwright"),
                wait_step("Chromium"),
                wait_step("WebKit"),
            ],
        }
    }

    fn browsers() -> Self {
        Self {
            phase: PlanPhase::Download,
            steps: vec![wait_step("Chromium"), wait_step("WebKit")],
        }
    }

    fn finish_package(&mut self) {
        if let Some(step) = self
            .steps
            .iter_mut()
            .find(|step| step.label == "Playwright")
        {
            step.state = StepState::Done;
        }
        self.phase = PlanPhase::Download;
    }

    fn current_download(&self) -> Option<&PlanStep> {
        self.steps
            .iter()
            .find(|step| step.state == StepState::Run && step.label != "Playwright")
    }

    fn finish_running_download(&mut self) {
        if let Some(step) = self
            .steps
            .iter_mut()
            .find(|step| step.state == StepState::Run && step.label != "Playwright")
        {
            if step.total > 0 {
                step.received = step.received.max(step.total);
            }
            step.state = StepState::Done;
        }
        if self.phase != PlanPhase::Package {
            self.phase = PlanPhase::Download;
        }
    }

    fn activate(&mut self, label: &str) {
        if self
            .steps
            .iter()
            .any(|step| step.label == label && step.state == StepState::Run)
        {
            return;
        }
        self.finish_running_download();
        if let Some(index) = self.steps.iter().position(|step| step.label == label) {
            for step in self.steps.iter_mut().take(index) {
                if step.state == StepState::Wait {
                    step.state = StepState::Done;
                }
            }
            self.steps[index].state = StepState::Run;
            return;
        }
        let at = self
            .steps
            .iter()
            .position(|step| step.state == StepState::Wait)
            .unwrap_or(self.steps.len());
        self.steps.insert(
            at,
            PlanStep {
                label: label.to_string(),
                state: StepState::Run,
                received: 0,
                total: 0,
            },
        );
    }

    fn note_received(&mut self, label: &str, received: u64) {
        self.activate(label);
        let (got, total) = {
            let Some(step) = self
                .steps
                .iter_mut()
                .find(|step| step.label == label && step.state == StepState::Run)
            else {
                return;
            };
            if received > step.received || step.received > received.saturating_add(1024 * 1024) {
                step.received = received;
            }
            (step.received, step.total)
        };
        if self.phase == PlanPhase::Package {
            return;
        }
        if download_nearly_done(got, total) {
            self.phase = PlanPhase::Extract;
        } else {
            self.phase = PlanPhase::Download;
        }
    }

    fn note_total(&mut self, label: &str, total: u64) {
        self.set_total(label, total, true);
    }

    fn set_total(&mut self, label: &str, total: u64, exact: bool) {
        if total == 0 {
            return;
        }
        self.activate(label);
        if let Some(step) = self.steps.iter_mut().find(|step| step.label == label) {
            if exact || step.total == 0 {
                step.total = total;
            }
        }
        if self.phase == PlanPhase::Package {
            return;
        }
        if let Some(step) = self.current_download() {
            if step.label == label && download_nearly_done(step.received, step.total) {
                self.phase = PlanPhase::Extract;
            } else if step.label == label {
                self.phase = PlanPhase::Download;
            }
        }
    }

    fn note_total_running(&mut self, total: u64) {
        let Some(label) = self.current_download().map(|step| step.label.clone()) else {
            return;
        };
        self.set_total(&label, total, false);
    }

    fn note_finished(&mut self) {
        self.finish_running_download();
    }

    fn snapshot(&self) -> Value {
        let current = self.current_download();
        json!({
            "kind": "meter",
            "phase": self.phase.as_str(),
            "label": current.map(|step| step.label.as_str()).unwrap_or(""),
            "received": current.map(|step| step.received).unwrap_or(0),
            "total": current.map(|step| step.total).unwrap_or(0),
            "steps": self.steps.iter().map(|step| json!({
                "label": step.label,
                "state": step.state.as_str(),
                "received": step.received,
                "total": step.total,
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone)]
struct InstallProgress {
    app: tauri::AppHandle,
    tail: Arc<Mutex<VecDeque<String>>>,
    live: Arc<Mutex<String>>,
    plan: Arc<Mutex<InstallPlan>>,
    seen_urls: Arc<Mutex<HashSet<String>>>,
    published: Arc<Mutex<String>>,
}

impl InstallProgress {
    fn new(app: tauri::AppHandle, plan: InstallPlan) -> Self {
        let progress = Self {
            app,
            tail: Arc::new(Mutex::new(VecDeque::new())),
            live: Arc::new(Mutex::new(String::new())),
            plan: Arc::new(Mutex::new(plan)),
            seen_urls: Arc::new(Mutex::new(HashSet::new())),
            published: Arc::new(Mutex::new(String::new())),
        };
        progress.publish();
        progress
    }

    fn publish(&self) {
        let value = self.plan.lock().unwrap().snapshot();
        let encoded = value.to_string();
        let mut published = self.published.lock().unwrap();
        if *published == encoded {
            return;
        }
        *published = encoded;
        drop(published);
        let _ = self.app.emit("test-install-progress", value);
    }

    fn observe(&self, text: &str, replace: bool) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if let Some(total) = parse_download_total(text) {
            self.plan.lock().unwrap().note_total_running(total);
            self.publish();
            return;
        }
        if let Some(name) = parse_download_name(text) {
            let label = executable_label(name).to_string();
            self.plan.lock().unwrap().activate(&label);
            self.publish();
            if let Some(url) = parse_download_url(text) {
                self.probe_total(label, url.to_string());
            }
            return;
        }
        if download_finished(text) {
            self.plan.lock().unwrap().note_finished();
            self.publish();
            return;
        }
        self.emit_line(text, replace);
    }

    fn probe_total(&self, label: String, url: String) {
        if !self.seen_urls.lock().unwrap().insert(url.clone()) {
            return;
        }
        let progress = self.clone();
        std::thread::spawn(move || {
            let Some(total) = probe_content_length(&url) else {
                return;
            };
            progress.plan.lock().unwrap().note_total(&label, total);
            progress.publish();
        });
    }

    fn note_received(&self, label: &str, received: u64) {
        self.plan.lock().unwrap().note_received(label, received);
        self.publish();
    }

    fn finish_package(&self) {
        self.plan.lock().unwrap().finish_package();
        self.publish();
    }

    fn emit_line(&self, text: &str, replace: bool) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if replace {
            *self.live.lock().unwrap() = text.to_string();
        } else {
            let mut tail = self.tail.lock().unwrap();
            tail.push_back(text.to_string());
            while tail.len() > 12 {
                tail.pop_front();
            }
        }
        let _ = self.app.emit(
            "test-install-progress",
            json!({ "kind": "line", "text": text, "replace": replace }),
        );
    }

    fn failure(&self, title: &str) -> String {
        let tail = self.tail.lock().unwrap();
        let live = self.live.lock().unwrap();
        let mut lines: Vec<String> = tail.iter().cloned().collect();
        if !live.is_empty() && lines.last().map(String::as_str) != Some(live.as_str()) {
            lines.push(live.clone());
        }
        if lines.is_empty() {
            title.to_string()
        } else {
            format!("{title}\n{}", lines.join("\n"))
        }
    }
}

fn pump_stream(progress: &InstallProgress, reader: impl Read) {
    let mut reader = BufReader::new(reader);
    let mut splitter = ProgressSplitter::default();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                for piece in splitter.push(&chunk[..n]) {
                    progress.observe(&piece.text, piece.replace);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    for piece in splitter.finish() {
        progress.observe(&piece.text, piece.replace);
    }
}

fn watch_downloads(progress: InstallProgress, started: SystemTime, stop: Arc<AtomicBool>) {
    let mut last = (String::new(), 0u64);
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(200));
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Some(download) = latest_download(started) else {
            continue;
        };
        let key = (download.label.to_string(), download.received);
        if key == last {
            continue;
        }
        last = key;
        progress.note_received(download.label, download.received);
    }
}

static INSTALL_CANCEL: AtomicBool = AtomicBool::new(false);
static INSTALL_PID: Mutex<Option<u32>> = Mutex::new(None);

fn install_cancelled() -> bool {
    INSTALL_CANCEL.load(Ordering::SeqCst)
}

fn stop_install_pid(pid: u32) {
    #[cfg(unix)]
    {
        let group = format!("-{pid}");
        let killed = crate::process::command("kill")
            .args(["-KILL", "--", &group])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !killed {
            let _ = crate::process::command("kill")
                .args(["-KILL", &group])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    #[cfg(windows)]
    {
        let _ = crate::process::command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

struct ClearInstallPid;
impl Drop for ClearInstallPid {
    fn drop(&mut self) {
        *INSTALL_PID.lock().unwrap() = None;
    }
}

fn run_streamed(progress: &InstallProgress, mut cmd: Command, title: &str) -> Result<(), String> {
    if install_cancelled() {
        return Err("cancelled".into());
    }
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(err)?;
    let pid = child.id();
    *INSTALL_PID.lock().unwrap() = Some(pid);
    let _clear_pid = ClearInstallPid;
    if install_cancelled() {
        stop_install_pid(pid);
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stop = Arc::new(AtomicBool::new(false));
    let watcher = {
        let progress = progress.clone();
        let stop = stop.clone();
        let started = SystemTime::now();
        std::thread::spawn(move || watch_downloads(progress, started, stop))
    };
    let out_thread = {
        let progress = progress.clone();
        std::thread::spawn(move || {
            if let Some(stdout) = stdout {
                pump_stream(&progress, stdout);
            }
        })
    };
    let err_thread = {
        let progress = progress.clone();
        std::thread::spawn(move || {
            if let Some(stderr) = stderr {
                pump_stream(&progress, stderr);
            }
        })
    };
    let status = child.wait();
    stop.store(true, Ordering::Relaxed);
    let _ = out_thread.join();
    let _ = err_thread.join();
    let _ = watcher.join();
    let status = status.map_err(err)?;
    if install_cancelled() {
        return Err("cancelled".into());
    }
    if status.success() {
        Ok(())
    } else {
        Err(progress.failure(title))
    }
}

fn install_outcome(result: Result<(), String>) -> Result<String, String> {
    match result {
        Ok(()) => Ok(String::new()),
        Err(error) if error == "cancelled" => Ok("cancelled".into()),
        Err(error) => Err(error),
    }
}

fn install_web(app: &tauri::AppHandle) -> Result<String, String> {
    INSTALL_CANCEL.store(false, Ordering::SeqCst);
    *INSTALL_PID.lock().unwrap() = None;
    let node = crate::device_hub::find_node().ok_or("找不到 Node.js")?;
    let bundled = modules_path();
    let progress = InstallProgress::new(
        app.clone(),
        if bundled.is_some() {
            InstallPlan::browsers()
        } else {
            InstallPlan::package_and_browsers()
        },
    );
    let modules = if let Some(path) = bundled {
        path
    } else {
        let home = playwright_home();
        std::fs::create_dir_all(&home).map_err(err)?;
        let npm_name = if cfg!(windows) { "npm.cmd" } else { "npm" };
        let npm = node.parent().ok_or("找不到 npm")?.join(npm_name);
        let mut cmd = crate::process::command(&npm);
        cmd.current_dir(&home);
        prepend_node_bin(&mut cmd, &node);
        cmd.args(["install", "playwright@1.64.1", "--no-fund", "--no-audit"]);
        install_outcome(run_streamed(&progress, cmd, "安装 Playwright 失败"))?;
        if install_cancelled() {
            return Ok("cancelled".into());
        }
        progress.finish_package();
        home.join("node_modules")
    };
    let cli = modules.join("playwright/cli.js");
    if !cli.is_file() {
        return Err("Playwright 未安装完整".into());
    }
    let mut cmd = crate::process::command(&node);
    prepend_node_bin(&mut cmd, &node);
    cmd.env("NODE_PATH", &modules);
    cmd.arg(&cli);
    cmd.args(["install", "chromium", "webkit"]);
    install_outcome(run_streamed(&progress, cmd, "安装浏览器失败"))?;
    if install_cancelled() {
        return Ok("cancelled".into());
    }
    Ok("已安装 Playwright、Chromium 和 WebKit".into())
}

#[tauri::command]
pub fn test_install_cancel() {
    INSTALL_CANCEL.store(true, Ordering::SeqCst);
    if let Some(pid) = INSTALL_PID.lock().unwrap().take() {
        stop_install_pid(pid);
    }
}

#[cfg(test)]
mod progress_tests {
    use super::{browser_download_label, format_download_size, ProgressSplitter};

    fn texts(input: &str) -> Vec<(String, bool)> {
        let mut splitter = ProgressSplitter::default();
        let mut pieces = splitter.push(input.as_bytes());
        pieces.extend(splitter.finish());
        pieces
            .into_iter()
            .map(|piece| (piece.text, piece.replace))
            .collect()
    }

    #[test]
    fn splits_lines_and_keeps_carriage_return_as_one_updating_row() {
        assert_eq!(
            texts("Downloading Chromium\n|##| 10%\n"),
            vec![
                ("Downloading Chromium".to_string(), false),
                ("|##| 10%".to_string(), false),
            ]
        );
        assert_eq!(
            texts("4.0 MB\r4.1 MB\r"),
            vec![("4.0 MB".to_string(), true), ("4.1 MB".to_string(), true),]
        );
        assert_eq!(
            texts("done\r\nnext\n"),
            vec![("done".to_string(), false), ("next".to_string(), false),]
        );
    }

    #[test]
    fn strips_ansi_and_joins_chunks() {
        let mut splitter = ProgressSplitter::default();
        assert!(splitter.push(b"\x1b[2KDow").is_empty());
        let rest = splitter.push(b"nloading\n");
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].text, "Downloading");
        assert!(!rest[0].replace);
        assert_eq!(
            browser_download_label("playwright-download-webkit.zip"),
            "WebKit"
        );
        assert_eq!(
            browser_download_label("playwright-download-chromium-headless-shell.zip"),
            "Chromium Headless Shell"
        );
        assert_eq!(format_download_size(4_194_304), "4.0 MB");
    }

    #[test]
    fn reads_download_size_from_playwright_output_and_headers() {
        let line = "Downloading Chrome for Testing 156.0.8078.4 (playwright chromium v1248) from https://cdn.playwright.dev/builds/chromium/1248/chromium-mac-arm64.zip";
        assert_eq!(super::parse_download_name(line), Some("chromium"));
        assert_eq!(
            super::parse_download_url(line),
            Some("https://cdn.playwright.dev/builds/chromium/1248/chromium-mac-arm64.zip")
        );
        assert_eq!(
            super::parse_download_total("|■■■■■■■■        |  10% of 161.2 MiB"),
            Some((161.2_f64 * 1024.0 * 1024.0).round() as u64)
        );
        assert!(super::download_finished(
            "Chrome for Testing downloaded to /tmp/chromium"
        ));
        assert_eq!(
            super::header_content_length(
                "HTTP/1.1 200 OK\nContent-Length: 42\n\nContent-Length: 99\n"
            ),
            Some(99)
        );
    }

    #[test]
    fn install_plan_tracks_bytes_then_extract_then_the_next_browser() {
        let mut plan = super::InstallPlan::browsers();
        plan.note_total("Chromium", 1000);
        plan.note_received("Chromium", 250);
        let snap = plan.snapshot();
        assert_eq!(snap["phase"], "download");
        assert_eq!(snap["label"], "Chromium");
        assert_eq!(snap["received"], 250);
        assert_eq!(snap["total"], 1000);
        assert_eq!(snap["steps"][0]["state"], "run");
        assert_eq!(snap["steps"][1]["state"], "wait");
        plan.note_received("Chromium", 1000);
        assert_eq!(plan.snapshot()["phase"], "extract");
        plan.note_finished();
        plan.note_received("WebKit", 10);
        let snap = plan.snapshot();
        assert_eq!(snap["steps"][0]["state"], "done");
        assert_eq!(snap["label"], "WebKit");
        assert_eq!(snap["phase"], "download");
    }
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
pub async fn test_install(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || install_web(&app))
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

fn recording_name(name: &str) -> bool {
    if matches!(name, "capture.mp4" | "rrweb.jsonl") {
        return true;
    }
    let Some(stem) = name.strip_suffix(".webm") else {
        return false;
    };
    let guid = stem.strip_prefix("page@").unwrap_or(stem);
    !guid.is_empty() && guid.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

#[test]
fn recording_names_allow_playwright_but_not_paths() {
    for name in ["capture.mp4", "rrweb.jsonl", "page@83df46ecac189dfc12a8a3ec906c293f.webm", "abc.webm"] {
        assert!(recording_name(name));
    }
    for name in ["../capture.mp4", "page@.webm", "other/abc.webm", "report.md"] {
        assert!(!recording_name(name));
    }
}

// Only read known artifacts in this run. The UI never supplies an absolute path.
#[tauri::command]
pub async fn test_recording(
    app: tauri::AppHandle,
    owner: String,
    name: String,
    offset: u64,
) -> Result<tauri::ipc::Response, String> {
    use std::io::{Read, Seek, SeekFrom};
    let dir = output_dir(&app, &owner)?;
    if !recording_name(&name) {
        return Err("Invalid recording name".into());
    }
    let path = dir.join(name);
    if !path.symlink_metadata().map_err(err)?.is_file() {
        return Err("Invalid recording".into());
    }
    let mut file = std::fs::File::open(path).map_err(err)?;
    file.seek(SeekFrom::Start(offset)).map_err(err)?;
    let mut bytes = Vec::new();
    file.take(2 * 1024 * 1024).read_to_end(&mut bytes).map_err(err)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub fn test_report(app: tauri::AppHandle, owner: String) -> Result<Value, String> {
    let dir = output_dir(&app, &owner)?;
    let report = std::fs::read_to_string(dir.join("report.md")).unwrap_or_default();
    let findings = std::fs::read_to_string(dir.join("findings.json")).unwrap_or_default();
    Ok(json!({"report": report, "findings": findings, "text": ""}))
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

fn browser(
    id: String,
    action: Value,
    capture_dir: Option<std::path::PathBuf>,
) -> Result<Value, String> {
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
            cmd.env_remove("MULTARA_CAPTURE_DIR");
            if let Some(dir) = capture_dir {
                cmd.env("MULTARA_CAPTURE_DIR", dir);
            }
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
        let capture_dir = if op == "open" && action["captureActions"] == true {
            Some(output_dir(&app, id.trim_start_matches("web:"))?)
        } else {
            None
        };
        let recording = op == "open" && action["record"] == true;
        let mut action = action;
        if recording {
            let dir = output_dir(&app, id.trim_start_matches("web:"))?;
            action["videoDir"] = json!(dir);
        }
        return browser(id, action, capture_dir);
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
    let xml = device::android_screen_xml(&id).ok();
    Ok(
        json!({"image":shot.png_base64,"tree":tree,"xml":xml,"logs":[],"width":shot.width,"height":shot.height}),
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
        let mut reply = browser(id, action, None).unwrap_or_else(|error| json!({"error": error}));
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
        "multara web snapshot|click|fill|screen|tap|swipe|long-press|scroll|back|enter|reload|choose|type <session>"
            .to_string()
    })?;
    let mut action = json!({"id": id, "op": verb, "shot": false});
    match verb {
        "snapshot" => {}
        "screen" => {
            action["op"] = json!("snapshot");
            action["shot"] = json!(true);
        }
        "click" | "fill" | "tap" | "swipe" | "type" | "long-press" | "choose" => {
            let value = args[3..].join(" ");
            if value.trim().is_empty() && verb != "type" {
                return Err(format!("multara web {verb} <session> <text>"));
            }
            action["value"] = json!(value);
        }
        "scroll" => action["value"] = json!(args.get(3).map(String::as_str).unwrap_or("down")),
        "back" | "enter" | "reload" => {}
        _ => {
            return Err(
                "multara web snapshot|click|fill|screen|tap|swipe|long-press|scroll|back|enter|reload|choose|type <session>"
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
        if value["capture"].is_string() && std::path::Path::new(file).exists() {
            return Err("Screenshot already exists. Choose a new filename.".into());
        }
        std::fs::write(file, bytes).map_err(err)?;
        if let Some(tree) = value.get("tree").and_then(Value::as_str) {
            let _ = std::fs::write(std::path::Path::new(file).with_extension("tree"), tree);
        }
        return Ok(web_page(&value, Some(file)));
    }
    let query = if verb == "snapshot" {
        args[3..].join(" ")
    } else {
        String::new()
    };
    let mut state = web_state(&value, &query);
    if let Some(hit) = value["hit"].as_str() {
        state.insert_str(0, &format!("Element at tap before input: {hit}\n"));
    }
    if let Some(file) = value["capture"].as_str() {
        state.insert_str(
            0,
            &format!(
                "Screenshot: {file} ({}x{} CSS px)\n",
                value["width"], value["height"]
            ),
        );
    }
    Ok(state)
}

fn web_state(value: &Value, query: &str) -> String {
    let query = query.trim().to_lowercase();
    let mut out = String::new();
    for (key, limit) in [("controls", 2400), ("accessible", 1800)] {
        let lines = value[key].as_str().unwrap_or_default();
        let mut used = 0;
        for line in lines.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if !query.is_empty() && !line.to_lowercase().contains(&query) {
                continue;
            }
            let line: String = line.chars().take(240).collect();
            used += line.chars().count() + 1;
            if used > limit {
                out.push_str("… truncated; use snapshot <session> <search text>\n");
                break;
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    if out.is_empty() {
        out.push_str("No matching accessible controls or text. Try snapshot or screen.");
    }
    out
}

#[test]
fn web_state_filters_controls_and_accessible_text() {
    let state = json!({"controls":"@e1 Login\n@e2 Tab", "accessible":"columnheader: Status\nrow: Pending", "listing":"old coordinates"});
    let all = web_state(&state, "");
    assert!(all.contains("@e1 Login") && all.contains("columnheader: Status"));
    assert!(!all.contains("old coordinates"));
    assert_eq!(web_state(&state, "status"), "columnheader: Status\n");
    assert!(web_state(&json!({"controls":"many controls\n".repeat(3000)}), "").len() < 2600);
}

fn web_page(value: &Value, file: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(file) = file {
        let w = value.get("width").and_then(Value::as_u64).unwrap_or(0);
        let h = value.get("height").and_then(Value::as_u64).unwrap_or(0);
        out.push_str(&format!(
            "screenshot: {file} ({w}x{h} CSS px; positions on the image = positions to tap)\n"
        ));
    }
    if let Some(url) = value.get("url").and_then(Value::as_str) {
        let title: String = value
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(70)
            .collect();
        out.push_str(&format!("page: {url} \"{title}\"\n"));
        let scroll = value.get("scroll").and_then(Value::as_i64).unwrap_or(0);
        let max = value.get("max").and_then(Value::as_i64).unwrap_or(0);
        if max > 0 {
            out.push_str(&format!(
                "scrolled {scroll} of {max} px ({}%)\n",
                100 * scroll / max
            ));
        } else {
            out.push_str("the page itself does not scroll (a box on it may)\n");
        }
        let tabs = value.get("tabs").and_then(Value::as_u64).unwrap_or(1);
        if tabs > 1 {
            out.push_str(&format!(
                "{tabs} tabs open, the newest in front (back closes it)\n"
            ));
        }
    }
    if let Some(listing) = value.get("listing").and_then(Value::as_str) {
        if !listing.is_empty() {
            out.push_str(listing);
        }
    } else {
        out.push_str(value.get("tree").and_then(Value::as_str).unwrap_or(""));
    }
    if let Some(check) = value.get("a11y").and_then(Value::as_str) {
        if !check.is_empty() {
            out.push('\n');
            out.push_str(check);
        }
    }
    if let Some(logs) = value.get("logs").and_then(Value::as_array) {
        if !logs.is_empty() {
            out.push_str("\nSINCE THE LAST SCREENSHOT:\n");
            for log in logs {
                if let Some(text) = log.as_str() {
                    out.push_str("  ");
                    out.push_str(text);
                    out.push('\n');
                }
            }
        }
    }
    out
}

#[tauri::command]
pub async fn test_drive(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    progress: Option<tauri::ipc::JavaScriptChannelId>,
    prompt: String,
    agent_id: Option<String>,
    persona: Option<Value>,
    owner: String,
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
    std::fs::write(
        dir.join("AGENT_BRIEF.md"),
        include_str!("../../src/views/testing/specs/AGENT_BRIEF.md"),
    )
    .map_err(err)?;
    std::fs::write(
        dir.join("personas.json"),
        serde_json::to_vec(&persona.into_iter().collect::<Vec<_>>()).map_err(err)?,
    )
    .map_err(err)?;
    let briefs = dir.join("briefs");
    std::fs::create_dir_all(&briefs).map_err(err)?;
    std::fs::write(
        briefs.join("ankidroid.md"),
        include_str!("../../src/views/testing/specs/briefs/ankidroid.md"),
    )
    .map_err(err)?;
    std::fs::write(
        briefs.join("improve.md"),
        include_str!("../../src/views/testing/specs/briefs/improve.md"),
    )
    .map_err(err)?;
    std::fs::write(
        briefs.join("map.md"),
        include_str!("../../src/views/testing/specs/briefs/map.md"),
    )
    .map_err(err)?;
    std::fs::write(
        briefs.join("repair.md"),
        include_str!("../../src/views/testing/specs/briefs/repair.md"),
    )
    .map_err(err)?;
    std::fs::write(
        briefs.join("reproduce.md"),
        include_str!("../../src/views/testing/specs/briefs/reproduce.md"),
    )
    .map_err(err)?;
    let stop = begin_drive(&owner)?;
    struct DriveGuard(String);
    impl Drop for DriveGuard {
        fn drop(&mut self) {
            end_drive(&self.0);
        }
    }
    let _guard = DriveGuard(owner.clone());
    crate::diag::write(&format!("DRIVE test start {owner}"));
    let text = tauri::async_runtime::spawn_blocking(move || {
        crate::executor::drive_agent(
            &app,
            &prompt,
            &work,
            Some(&agent_id),
            port,
            progress,
            Some(stop),
        )
    })
    .await
    .map_err(err);
    let text = text??;
    let report = std::fs::read_to_string(dir.join("report.md")).unwrap_or_default();
    let findings = std::fs::read_to_string(dir.join("findings.json")).unwrap_or_default();
    crate::diag::write(&format!("DRIVE test end {owner}"));
    Ok(json!({"report": report, "findings": findings, "text": text}))
}

fn read_shots(dir: &std::path::Path, known: &HashSet<String>) -> Result<Vec<Value>, String> {
    let mut files = std::fs::read_dir(dir)
        .map_err(err)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        })
        .collect::<Vec<_>>();
    files.sort_by_key(|path| {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        (name.parse::<u64>().unwrap_or(u64::MAX), name.to_owned())
    });
    let mut shots = Vec::new();
    for path in files {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("shot.png");
        if known.contains(name) {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(err)?;
        let xml = std::fs::read_to_string(path.with_extension("xml")).unwrap_or_default();
        let tree = std::fs::read_to_string(path.with_extension("tree")).unwrap_or_default();
        let click = std::fs::read(path.with_extension("click.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        shots.push(json!({
            "name": name,
            "click": click,
            "image": STANDARD.encode(bytes),
            "tree": tree,
            "xml": xml,
        }));
    }
    Ok(shots)
}

#[tauri::command]
pub fn test_shots(
    app: tauri::AppHandle,
    owner: String,
    known: Option<HashSet<String>>,
) -> Result<Value, String> {
    Ok(json!(read_shots(
        &output_dir(&app, &owner)?,
        &known.unwrap_or_default()
    )?))
}

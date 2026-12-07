//! 把本机已经装好的 iOS 模拟器、Android 模拟器和真机画面接到工作台。
//! 不内置模拟器：iOS 走 Xcode 的 simctl，Android 走 adb / emulator。

use std::cell::RefCell;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub kind: String,
    pub state: String,
    pub detail: String,
    /// 空字符串表示这台 Multara 自己的电脑。否则是 SSH 主机别名。
    pub host: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceList {
    pub devices: Vec<DeviceInfo>,
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceShot {
    pub png_base64: String,
    pub width: u32,
    pub height: u32,
}

pub fn list_devices() -> DeviceList {
    let mut devices = Vec::new();
    let mut notes = Vec::new();
    collect_here(&mut devices, &mut notes);
    for host in load_hosts() {
        let found = with_host(Some(host.target.clone()), || {
            let mut remote = Vec::new();
            let mut remote_notes = Vec::new();
            collect_here(&mut remote, &mut remote_notes);
            (remote, remote_notes)
        });
        devices.extend(tag_host(&host.alias, found.0));
        notes.extend(
            found
                .1
                .into_iter()
                .map(|note| format!("{}: {note}", host.alias)),
        );
    }
    DeviceList { devices, notes }
}

fn collect_here(devices: &mut Vec<DeviceInfo>, notes: &mut Vec<String>) {
    match list_ios() {
        Ok(mut found) => devices.append(&mut found),
        Err(note) => notes.push(note),
    }
    match list_android() {
        Ok(found) => {
            if current_host().is_none() {
                notes.extend(local_android_notes(&found));
                if let Some(warning) = avdmanager_discovery_note() {
                    notes.push(warning);
                }
            }
            devices.extend(found);
        }
        Err(note) => notes.push(note),
    }
}

pub fn set_power(id: &str, on: bool) -> Result<(), String> {
    let (host, id) = unprefix(id)?;
    with_host(host, || set_power_here(&id, on))
}

fn set_power_here(id: &str, on: bool) -> Result<(), String> {
    let (kind, value) = split_id(id)?;
    match (kind, on) {
        ("ios", true) => simctl(&["boot", value]).map(|_| ()),
        ("ios", false) => simctl(&["shutdown", value]).map(|_| ()),
        ("android", false) => shutdown_serial(value),
        ("avd", true) => launch_avd(value),
        ("avd", false) => shutdown_avd(value),
        ("android", true) => Ok(()),
        _ => Err("device.unknown".into()),
    }
}

pub fn screenshot(id: &str) -> Result<DeviceShot, String> {
    let (host, id) = unprefix(id)?;
    with_host(host, || screenshot_here(&id))
}

fn screenshot_here(id: &str) -> Result<DeviceShot, String> {
    let (kind, value) = split_id(id)?;
    let bytes = match kind {
        "ios" => ios_screenshot(value)?,
        "android" => adb_bytes(&[value, "exec-out", "screencap", "-p"])?,
        "avd" => {
            let serial = serial_for_avd(value)?;
            adb_bytes(&[&serial, "exec-out", "screencap", "-p"])?
        }
        _ => return Err("device.notRunning".into()),
    };
    let bytes = strip_adb_png_prefix(&bytes);
    let (width, height) = png_size(bytes).ok_or_else(|| "device.shot".to_string())?;
    Ok(DeviceShot {
        png_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        width,
        height,
    })
}

pub fn input(
    id: &str,
    action: &str,
    x: Option<u32>,
    y: Option<u32>,
    x2: Option<u32>,
    y2: Option<u32>,
    text: Option<&str>,
) -> Result<(), String> {
    let (host, id) = unprefix(id)?;
    with_host(host, || input_here(&id, action, x, y, x2, y2, text))
}

fn input_here(
    id: &str,
    action: &str,
    x: Option<u32>,
    y: Option<u32>,
    x2: Option<u32>,
    y2: Option<u32>,
    text: Option<&str>,
) -> Result<(), String> {
    let (kind, value) = split_id(id)?;
    match kind {
        "android" => android_input(value, action, x, y, x2, y2, text),
        "avd" => android_input(&serial_for_avd(value)?, action, x, y, x2, y2, text),
        "ios" => ios_input(value, action, x, y, x2, y2, text),
        _ => Err("device.notRunning".into()),
    }
}

fn list_ios() -> Result<Vec<DeviceInfo>, String> {
    if current_host().is_none() && (cfg!(not(target_os = "macos")) || resolve_xcrun().is_none()) {
        return Err("device.noXcode".into());
    }
    let devices = parse_simctl(&simctl(&["list", "devices", "available", "-j"])?)
        .map_err(|_| "device.iosDiscovery".to_string())?;
    if devices.is_empty() {
        return Err("device.iosNoRuntime".into());
    }
    // 跟 expo-device-hub 一样：只用过（device.plist 里有开机或使用时间）的 iOS 模拟器才进列表。
    Ok(retain_used_simulators(devices))
}

fn list_android() -> Result<Vec<DeviceInfo>, String> {
    if current_host().is_some() {
        let attached = ssh_named("adb", &["devices", "-l"])?;
        let mut devices = parse_adb(&attached);
        let running = running_avd_names_remote(&mut devices);
        if let Ok(list) = ssh_named("emulator", &["-list-avds"]) {
            for name in parse_avds(&list) {
                if running.iter().any(|item| item == &name) {
                    continue;
                }
                devices.push(DeviceInfo {
                    id: format!("avd:{name}"),
                    name: name.clone(),
                    platform: "android".into(),
                    kind: "emulator".into(),
                    state: "off".into(),
                    detail: name,
                    host: String::new(),
                });
            }
        }
        return Ok(devices);
    }
    let Some(adb_bin) = resolve_adb() else {
        return Err(android_toolchain_note());
    };
    let attached = command_stdout(&adb_bin, &["devices", "-l"])?;
    let mut devices = Vec::new();
    let mut phones = Vec::new();
    let mut running = Vec::new();
    for device in parse_adb(&attached) {
        if device.kind != "emulator" {
            phones.push(device);
            continue;
        }
        if device.state != "booted" {
            continue;
        }
        let Some(serial) = device.id.strip_prefix("android:") else {
            continue;
        };
        let Some(name) = avd_name_of(&adb_bin, serial) else {
            continue;
        };
        running.push((serial.to_string(), name));
    }
    if let Some(emulator) = resolve_emulator() {
        if let Ok(list) = command_stdout(&emulator, &["-list-avds"]) {
            for name in parse_avds(&list) {
                let serial = running
                    .iter()
                    .find(|(_, running_name)| running_name == &name)
                    .map(|(serial, _)| serial.clone());
                if let Some(serial) = serial.clone() {
                    remember_serial(&name, &serial);
                }
                devices.push(DeviceInfo {
                    id: format!("avd:{name}"),
                    name: name.clone(),
                    platform: "android".into(),
                    kind: "emulator".into(),
                    state: if serial.is_some() { "booted" } else { "off" }.into(),
                    detail: serial.unwrap_or_else(|| name.clone()),
                    host: String::new(),
                });
            }
        }
    }
    devices.extend(phones);
    Ok(devices)
}

fn android_toolchain_note() -> String {
    let roots = sdk_roots();
    if roots.is_empty() {
        return "device.noSdk".into();
    }
    let has_tools = roots.iter().any(|root| {
        root.join("platform-tools/adb").is_file() || root.join("platform-tools/adb.exe").is_file()
    });
    if has_tools {
        "device.noAdb".into()
    } else {
        "device.noPlatformTools".into()
    }
}

fn sdk_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for key in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(value) = std::env::var_os(key) {
            roots.push(PathBuf::from(value));
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        roots.push(home.join("Library/Android/sdk"));
        roots.push(home.join("Android/Sdk"));
    }
    roots.into_iter().filter(|root| root.is_dir()).collect()
}

fn local_android_notes(devices: &[DeviceInfo]) -> Vec<String> {
    let mut notes = Vec::new();
    if resolve_emulator().is_none() {
        notes.push("device.noEmulator".into());
    }
    if devices.is_empty() {
        notes.push("device.androidNoDevice".into());
    }
    // ffmpeg 是点「启动 / 打开」时的操作错误，不放进发现警告。
    if !ffmpeg_ready() {
        notes.push("device.noFfmpeg".into());
    }
    notes
}

/// 装了 emulator 时，avdmanager 失败仍要原样报出来。设备列表改由 adb 和 `emulator -list-avds` 补上。
fn avdmanager_discovery_note() -> Option<String> {
    if resolve_emulator().is_none() {
        return None;
    }
    let Some(bin) = resolve_avdmanager() else {
        return Some(avdmanager_failure_note("avdmanager"));
    };
    if command_stdout_timeout(&bin, &["list", "avd"], Duration::from_secs(12)).is_ok() {
        return None;
    }
    Some(avdmanager_failure_note(&bin.to_string_lossy()))
}

fn avdmanager_failure_note(bin: &str) -> String {
    format!("[android-utils] Failed to run `avdmanager list avd`: Error: Command failed: {bin} list avd")
}

fn resolve_avdmanager() -> Option<PathBuf> {
    sdk_tool("cmdline-tools/latest/bin/avdmanager").or_else(|| which("avdmanager"))
}

fn ffmpeg_ready() -> bool {
    let mut bins = Vec::new();
    if let Some(custom) = std::env::var_os("SERVE_EMU_FFMPEG") {
        bins.push(PathBuf::from(custom));
    }
    if let Some(found) = which("ffmpeg") {
        bins.push(found);
    }
    bins.push(PathBuf::from("/opt/homebrew/bin/ffmpeg"));
    bins.push(PathBuf::from("/usr/local/bin/ffmpeg"));
    bins.into_iter().any(|bin| ffmpeg_has_libx264(&bin))
}

fn ffmpeg_has_libx264(bin: &Path) -> bool {
    let Ok(output) = Command::new(bin)
        .args(["-hide_banner", "-encoders"])
        .output()
    else {
        return false;
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    text.lines().any(|line| {
        let rest = line.trim_start();
        rest.starts_with('V') && rest.split_whitespace().nth(1) == Some("libx264")
    })
}

fn avd_serials() -> &'static Mutex<Vec<(String, String)>> {
    static SERIALS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    &SERIALS
}

fn remember_serial(name: &str, serial: &str) {
    let mut serials = avd_serials()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    serials.retain(|(saved, _)| saved != name);
    serials.push((name.to_string(), serial.to_string()));
}

fn forget_serial(name: &str) {
    let mut serials = avd_serials()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    serials.retain(|(saved, _)| saved != name);
}

fn serial_for_avd(name: &str) -> Result<String, String> {
    if let Some((_, serial)) = avd_serials()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .find(|(saved, _)| saved == name)
    {
        return Ok(serial.clone());
    }
    let adb_bin = resolve_adb().ok_or_else(|| "device.noAdb".to_string())?;
    let attached = command_stdout(&adb_bin, &["devices", "-l"])?;
    for device in parse_adb(&attached) {
        if device.kind != "emulator" || device.state != "booted" {
            continue;
        }
        let Some(serial) = device.id.strip_prefix("android:") else {
            continue;
        };
        if avd_name_of(&adb_bin, serial).as_deref() == Some(name) {
            remember_serial(name, serial);
            return Ok(serial.to_string());
        }
    }
    Err("device.notRunning".into())
}

fn avd_name_of(adb_bin: &Path, serial: &str) -> Option<String> {
    let text = command_stdout_timeout(
        adb_bin,
        &["-s", serial, "emu", "avd", "name"],
        Duration::from_millis(1500),
    )
    .ok()?;
    avd_name_line(&text)
}

fn shutdown_avd(name: &str) -> Result<(), String> {
    let serial = serial_for_avd(name)?;
    forget_serial(name);
    shutdown_serial(&serial)
}

fn shutdown_serial(serial: &str) -> Result<(), String> {
    let adb_bin = resolve_adb().ok_or_else(|| "device.noAdb".to_string())?;
    let _ = command_stdout_timeout(
        &adb_bin,
        &["-s", serial, "emu", "kill"],
        Duration::from_secs(3),
    );
    let _ = command_stdout_timeout(&adb_bin, &["disconnect", serial], Duration::from_secs(2));
    Ok(())
}

fn launch_avd(name: &str) -> Result<(), String> {
    if !safe_token(name) {
        return Err("device.unknown".into());
    }
    if !ffmpeg_ready() {
        return Err("device.noFfmpeg".into());
    }
    if current_host().is_some() {
        let script = format!(
            "emulator -avd {name} >/tmp/multara-emu.log 2>&1 & pid=$!; sleep 3; if kill -0 $pid 2>/dev/null; then exit 0; fi; cat /tmp/multara-emu.log; exit 1"
        );
        return ssh_script(&script).map(|_| ());
    }
    let emulator = resolve_emulator().ok_or_else(|| "device.noEmulator".to_string())?;
    let mut command = Command::new(&emulator);
    command
        .args(["-avd", name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(root) = emulator.parent() {
        if let Some(sdk) = root.parent() {
            command.env("ANDROID_SDK_ROOT", sdk);
            command.env("ANDROID_HOME", sdk);
        }
        // QEMU 只在 @rpath 里找库。真正的文件在 emulator/lib64，由启动器的库路径带进去。
        let lib = root.join("lib64");
        let qt = lib.join("qt/lib");
        let joined = std::env::join_paths([&lib, &qt]).unwrap_or(lib.into_os_string());
        command.env("DYLD_LIBRARY_PATH", joined);
    }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let mut stderr = child.stderr.take();
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Err(emulator_failure(&read_stderr(stderr.as_mut()))),
            Ok(None) if started.elapsed() >= Duration::from_secs(4) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                    let _ = read_stderr(stderr.as_mut());
                });
                return Ok(());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn ios_screenshot(udid: &str) -> Result<Vec<u8>, String> {
    if current_host().is_some() {
        let script = format!(
            "xcrun simctl io {udid} screenshot --type=png /tmp/multara-device.png && base64 < /tmp/multara-device.png"
        );
        let text = ssh_script(&script)?;
        return base64::engine::general_purpose::STANDARD
            .decode(
                text.chars()
                    .filter(|ch| !ch.is_whitespace())
                    .collect::<String>(),
            )
            .map_err(|error| error.to_string());
    }
    let path = std::env::temp_dir().join(format!("multara-device-{udid}.png"));
    let path_text = path.to_string_lossy().to_string();
    simctl(&["io", udid, "screenshot", &path_text])?;
    let bytes = fs::read(&path).map_err(|error| error.to_string());
    let _ = fs::remove_file(&path);
    bytes
}

fn android_input(
    serial: &str,
    action: &str,
    x: Option<u32>,
    y: Option<u32>,
    x2: Option<u32>,
    y2: Option<u32>,
    text: Option<&str>,
) -> Result<(), String> {
    let point = |value: Option<u32>| value.map(|item| item.to_string());
    match action {
        "tap" => adb(&[
            serial,
            "shell",
            "input",
            "tap",
            point(x).as_deref().unwrap_or("0"),
            point(y).as_deref().unwrap_or("0"),
        ])
        .map(|_| ()),
        "swipe" | "long-press" => adb(&[
            serial,
            "shell",
            "input",
            "swipe",
            point(x).as_deref().unwrap_or("0"),
            point(y).as_deref().unwrap_or("0"),
            point(x2.or(x)).as_deref().unwrap_or("0"),
            point(y2.or(y)).as_deref().unwrap_or("0"),
            if action == "long-press" { "800" } else { "300" },
        ])
        .map(|_| ()),
        "text" => {
            let encoded = encode_adb_text(text.unwrap_or(""));
            if encoded.is_empty() {
                return Ok(());
            }
            adb(&[serial, "shell", "input", "text", &encoded]).map(|_| ())
        }
        "home" => adb(&[serial, "shell", "input", "keyevent", "3"]).map(|_| ()),
        "back" => adb(&[serial, "shell", "input", "keyevent", "4"]).map(|_| ()),
        "recents" => adb(&[serial, "shell", "input", "keyevent", "187"]).map(|_| ()),
        "rotate" => {
            let rotation = match text.unwrap_or("portrait") {
                "landscape_left" | "landscapeLeft" | "landscape" => "1",
                "portrait_upside_down" | "portraitUpsideDown" => "2",
                "landscape_right" | "landscapeRight" => "3",
                _ => "0",
            };
            adb(&[serial, "shell", "settings", "put", "system", "accelerometer_rotation", "0"])?;
            adb(&[serial, "shell", "settings", "put", "system", "user_rotation", rotation]).map(|_| ())
        }
        _ => Err("device.unknown".into()),
    }
}

fn ios_input(
    udid: &str,
    action: &str,
    x: Option<u32>,
    y: Option<u32>,
    x2: Option<u32>,
    y2: Option<u32>,
    text: Option<&str>,
) -> Result<(), String> {
    if action == "rotate" {
        return simctl(&["ui", udid, "orientation", text.unwrap_or("portrait")]).map(|_| ());
    }
    let Some(idb) = resolve_idb() else {
        return Err("device.iosTouch".into());
    };
    let xs = x.unwrap_or(0).to_string();
    let ys = y.unwrap_or(0).to_string();
    match action {
        "tap" => command_status(&idb, &["ui", "tap", "--udid", udid, &xs, &ys]),
        "swipe" | "long-press" => command_status(
            &idb,
            &[
                "ui",
                "swipe",
                "--udid",
                udid,
                &xs,
                &ys,
                &x2.unwrap_or(0).to_string(),
                &y2.unwrap_or(0).to_string(),
            ],
        ),
        "text" => {
            let value = text.unwrap_or("");
            if value.is_empty() {
                return Ok(());
            }
            command_status(&idb, &["ui", "text", "--udid", udid, value])
        }
        "home" => command_status(&idb, &["ui", "button", "--udid", udid, "HOME"]),
        "back" | "recents" => Ok(()),
        _ => Err("device.unknown".into()),
    }
}

fn simctl(args: &[&str]) -> Result<String, String> {
    let mut full = vec!["simctl"];
    full.extend_from_slice(args);
    if current_host().is_some() {
        return ssh_named("xcrun", &full);
    }
    let bin = resolve_xcrun().ok_or_else(|| "device.noXcode".to_string())?;
    command_stdout(&bin, &full)
}

fn adb(args: &[&str]) -> Result<String, String> {
    let mut full = vec!["-s"];
    full.extend_from_slice(args);
    if current_host().is_some() {
        return ssh_named("adb", &full);
    }
    let bin = resolve_adb().ok_or_else(|| "device.noAdb".to_string())?;
    command_stdout(&bin, &full)
}

fn adb_bytes(args: &[&str]) -> Result<Vec<u8>, String> {
    let mut full = vec!["-s"];
    full.extend_from_slice(args);
    if current_host().is_some() {
        let text = ssh_named("adb", &full)?;
        return base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .map_err(|error| error.to_string());
    }
    let bin = resolve_adb().ok_or_else(|| "device.noAdb".to_string())?;
    let output = Command::new(bin)
        .args(full)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(tool_note(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(output.stdout)
}

fn command_stdout(bin: &Path, args: &[&str]) -> Result<String, String> {
    command_stdout_timeout(bin, args, Duration::from_secs(20))
}

fn command_stdout_timeout(bin: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "device.failed".to_string())?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = stdout.read_to_string(&mut out);
                }
                if status.success() {
                    return Ok(out);
                }
                let mut err = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut err);
                }
                return Err(tool_note(&err));
            }
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("device.failed".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn command_status(bin: &Path, args: &[&str]) -> Result<(), String> {
    command_stdout(bin, args).map(|_| ())
}

fn read_stderr(stderr: Option<&mut ChildStderr>) -> String {
    let Some(stderr) = stderr else {
        return String::new();
    };
    let mut buf = String::new();
    let _ = stderr.read_to_string(&mut buf);
    buf
}

pub fn tool_note(stderr: &str) -> String {
    if stderr.contains("unable to find utility \"simctl\"") {
        return "device.noXcode".into();
    }
    let text = stderr.trim();
    if text.is_empty() {
        "device.failed".into()
    } else {
        text.chars().take(400).collect()
    }
}

pub fn emulator_failure(log: &str) -> String {
    let interesting = log.lines().rev().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        if !(lower.contains("fatal")
            || lower.contains("error")
            || lower.contains("not loaded")
            || lower.contains("failed")
            || lower.contains("cannot"))
        {
            return None;
        }
        let message = line.split('|').next_back().unwrap_or(line).trim();
        if message.is_empty() {
            None
        } else {
            Some(message.to_string())
        }
    });
    if let Some(message) = interesting {
        return message;
    }
    let tail = log
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>();
    if tail.is_empty() {
        return "device.emulatorQuit".into();
    }
    let start = tail.len().saturating_sub(6);
    format!("device.emulatorQuit\n{}", tail[start..].join("\n"))
}

fn running_avd_names_remote(devices: &mut [DeviceInfo]) -> Vec<String> {
    devices
        .iter_mut()
        .filter_map(|device| {
            if device.kind != "emulator" || device.state != "booted" {
                return None;
            }
            let serial = device.id.strip_prefix("android:")?;
            let text = adb(&[serial, "emu", "avd", "name"]).ok()?;
            let name = avd_name_line(&text)?;
            device.name = name.clone();
            Some(name)
        })
        .collect()
}

fn avd_name_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && *line != "OK")
        .map(str::to_string)
}

thread_local! {
    static SSH_TARGET: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn current_host() -> Option<String> {
    SSH_TARGET.with(|slot| slot.borrow().clone())
}

fn with_host<T>(host: Option<String>, body: impl FnOnce() -> T) -> T {
    SSH_TARGET.with(|slot| {
        let previous = slot.replace(host);
        let value = body();
        slot.replace(previous);
        value
    })
}

#[derive(Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshHost {
    pub alias: String,
    pub target: String,
    #[serde(default)]
    pub label: String,
}

fn hosts_file() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/com.multara.desktop")
    } else if cfg!(windows) {
        home.join("AppData/Roaming/com.multara.desktop")
    } else {
        home.join(".local/share/com.multara.desktop")
    };
    dir.join("device-hosts.json")
}

pub fn ssh_target(alias: &str) -> Result<String, String> {
    load_hosts()
        .into_iter()
        .find(|host| host.alias == alias)
        .map(|host| host.target)
        .ok_or_else(|| "device.sshMissing".into())
}

pub fn load_hosts() -> Vec<SshHost> {
    let Ok(text) = fs::read_to_string(hosts_file()) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn add_host(target: &str, label: &str) -> Result<SshHost, String> {
    let target = target.trim();
    if !safe_ssh_target(target) {
        return Err("device.sshTarget".into());
    }
    let alias = target
        .split('@')
        .next_back()
        .unwrap_or(target)
        .split('.')
        .next()
        .unwrap_or(target)
        .to_string();
    if !safe_token(&alias) {
        return Err("device.sshTarget".into());
    }
    let mut hosts = load_hosts();
    hosts.retain(|host| host.alias != alias);
    let host = SshHost {
        alias,
        target: target.to_string(),
        label: label.trim().chars().take(64).collect(),
    };
    hosts.push(host.clone());
    save_hosts(&hosts)?;
    Ok(host)
}

pub fn remove_host(alias: &str) -> Result<(), String> {
    let mut hosts = load_hosts();
    hosts.retain(|host| host.alias != alias);
    save_hosts(&hosts)
}

fn save_hosts(hosts: &[SshHost]) -> Result<(), String> {
    let path = hosts_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(
        path,
        serde_json::to_string_pretty(hosts).unwrap_or_else(|_| "[]".into()),
    )
    .map_err(|error| error.to_string())
}

fn tag_host(alias: &str, mut devices: Vec<DeviceInfo>) -> Vec<DeviceInfo> {
    for device in &mut devices {
        device.host = alias.to_string();
        device.id = format!("ssh:{alias}/{}", device.id);
        device.detail = format!("{alias} · {}", device.detail);
    }
    devices
}

fn unprefix(id: &str) -> Result<(Option<String>, String), String> {
    let Some(rest) = id.strip_prefix("ssh:") else {
        return Ok((None, id.to_string()));
    };
    let (alias, inner) = rest
        .split_once('/')
        .ok_or_else(|| "device.unknown".to_string())?;
    let target = load_hosts()
        .into_iter()
        .find(|host| host.alias == alias)
        .map(|host| host.target)
        .ok_or_else(|| "device.sshMissing".to_string())?;
    Ok((Some(target), inner.to_string()))
}

fn safe_ssh_target(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 120
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '@' | '.' | '-' | '_' | ':'))
}

fn ssh_named(bin: &str, args: &[&str]) -> Result<String, String> {
    let target = current_host().ok_or_else(|| "device.sshMissing".to_string())?;
    let mut command = std::iter::once(bin)
        .chain(args.iter().copied())
        .map(shell_quote)
        .collect::<Vec<_>>()
        .join(" ");
    if args.iter().any(|arg| *arg == "screencap") {
        command.push_str(" | base64");
    }
    ssh_script_to(&target, &command)
}

fn ssh_script(script: &str) -> Result<String, String> {
    let target = current_host().ok_or_else(|| "device.sshMissing".to_string())?;
    ssh_script_to(&target, script)
}

fn ssh_script_to(target: &str, script: &str) -> Result<String, String> {
    let wrapped = format!(
        r#"export PATH="$HOME/Library/Android/sdk/platform-tools:$HOME/Library/Android/sdk/emulator:$HOME/Android/Sdk/platform-tools:$HOME/Android/Sdk/emulator:/opt/homebrew/bin:/usr/local/bin:$PATH"; {script}"#
    );
    let output = Command::new("ssh")
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=12",
            target,
            "bash",
            "-lc",
            &wrapped,
        ])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(tool_note(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn shell_quote(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':' | '='))
    {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn split_id(id: &str) -> Result<(&str, &str), String> {
    let (kind, value) = id
        .split_once(':')
        .ok_or_else(|| "device.unknown".to_string())?;
    if !matches!(kind, "ios" | "android" | "avd") || !safe_token(value) {
        return Err("device.unknown".into());
    }
    Ok((kind, value))
}

fn safe_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':'))
}

fn retain_used_simulators(devices: Vec<DeviceInfo>) -> Vec<DeviceInfo> {
    if current_host().is_some() {
        let Ok(used) = remote_used_udids() else {
            return devices;
        };
        return devices
            .into_iter()
            .filter(|device| {
                device
                    .id
                    .strip_prefix("ios:")
                    .is_some_and(|udid| used.iter().any(|item| item == udid))
            })
            .collect();
    }
    devices
        .into_iter()
        .filter(|device| {
            device
                .id
                .strip_prefix("ios:")
                .is_some_and(simulator_was_used)
        })
        .collect()
}

fn remote_used_udids() -> Result<Vec<String>, String> {
    let script = r#"for d in "$HOME"/Library/Developer/CoreSimulator/Devices/*; do
  plist="$d/device.plist"
  [ -f "$plist" ] || continue
  if plutil -extract lastBootedAt raw "$plist" >/dev/null 2>&1 || plutil -extract lastUsedAt raw "$plist" >/dev/null 2>&1; then
    basename "$d"
  fi
done
exit 0"#;
    Ok(ssh_script(script)?
        .lines()
        .map(str::trim)
        .filter(|udid| safe_token(udid))
        .map(str::to_string)
        .collect())
}

fn simulator_was_used(udid: &str) -> bool {
    if !safe_token(udid) {
        return false;
    }
    let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) else {
        return false;
    };
    let plist = PathBuf::from(home).join(format!(
        "Library/Developer/CoreSimulator/Devices/{udid}/device.plist"
    ));
    let Ok(bytes) = fs::read(&plist) else {
        return false;
    };
    if bytes.starts_with(b"bplist") {
        return plutil_has_date(&plist);
    }
    simulator_plist_used(&String::from_utf8_lossy(&bytes))
}

fn plutil_has_date(plist: &Path) -> bool {
    ["lastBootedAt", "lastUsedAt"].into_iter().any(|key| {
        Command::new("plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(plist)
            .output()
            .is_ok_and(|output| output.status.success())
    })
}

fn simulator_plist_used(plist: &str) -> bool {
    plist_has_date(plist, "lastUsedAt") || plist_has_date(plist, "lastBootedAt")
}

fn plist_has_date(plist: &str, key: &str) -> bool {
    let needle = format!("<key>{key}</key>");
    let Some(at) = plist.find(&needle) else {
        return false;
    };
    plist[at + needle.len()..]
        .trim_start()
        .starts_with("<date>")
}

fn is_ios_runtime(runtime: &str) -> bool {
    let name = runtime.rsplit('.').next().unwrap_or(runtime);
    name.starts_with("iOS-") || name.starts_with("iOS ")
}

pub fn parse_simctl(raw: &str) -> Result<Vec<DeviceInfo>, ()> {
    let json: Value = serde_json::from_str(raw).map_err(|_| ())?;
    let mut devices = Vec::new();
    let Some(runtimes) = json.get("devices").and_then(Value::as_object) else {
        return Err(());
    };
    for (runtime, entries) in runtimes {
        if !is_ios_runtime(runtime) {
            continue;
        }
        let Some(entries) = entries.as_array() else {
            continue;
        };
        let detail = runtime_label(runtime);
        for entry in entries {
            if entry.get("isAvailable").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let Some(udid) = entry.get("udid").and_then(Value::as_str) else {
                continue;
            };
            if !safe_token(udid)
                || devices
                    .iter()
                    .any(|device: &DeviceInfo| device.id == format!("ios:{udid}"))
            {
                continue;
            }
            let state = entry.get("state").and_then(Value::as_str).unwrap_or("");
            devices.push(DeviceInfo {
                id: format!("ios:{udid}"),
                name: entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("iPhone")
                    .to_string(),
                platform: "ios".into(),
                kind: "simulator".into(),
                state: if state.eq_ignore_ascii_case("Booted") {
                    "booted".into()
                } else {
                    "off".into()
                },
                detail: detail.clone(),
                host: String::new(),
            });
        }
    }
    Ok(devices)
}

fn runtime_label(runtime: &str) -> String {
    let version = runtime.rsplit('.').next().unwrap_or(runtime);
    let version = version.trim_start_matches("iOS-").replace('-', ".");
    if version == runtime {
        "iOS".into()
    } else {
        format!("iOS {version}")
    }
}

pub fn parse_adb(raw: &str) -> Vec<DeviceInfo> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            let state = parts.next()?;
            if serial == "List" || !safe_token(serial) {
                return None;
            }
            let rest = parts.collect::<Vec<_>>().join(" ");
            let emulator = serial.starts_with("emulator-");
            let model = rest
                .split_whitespace()
                .find_map(|item| item.strip_prefix("model:"))
                .unwrap_or(serial)
                .replace('_', " ");
            Some(DeviceInfo {
                id: format!("android:{serial}"),
                name: model,
                platform: "android".into(),
                kind: if emulator { "emulator" } else { "phone" }.into(),
                state: if state == "device" { "booted" } else { "off" }.into(),
                detail: serial.to_string(),
                host: String::new(),
            })
        })
        .collect()
}

pub fn parse_avds(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("INFO") && safe_token(line))
        .map(str::to_string)
        .collect()
}

pub fn encode_adb_text(text: &str) -> String {
    text.chars()
        .take(120)
        .filter(|ch| ch.is_ascii() && !ch.is_control())
        .map(|ch| match ch {
            ' ' => "%s".into(),
            '%' => "%%".into(),
            _ => ch.to_string(),
        })
        .collect()
}

pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}

fn strip_adb_png_prefix(bytes: &[u8]) -> &[u8] {
    bytes
        .iter()
        .position(|byte| *byte == 0x89)
        .map(|index| &bytes[index..])
        .unwrap_or(bytes)
}

fn resolve_xcrun() -> Option<PathBuf> {
    existing("/usr/bin/xcrun").or_else(|| which("xcrun"))
}

fn resolve_adb() -> Option<PathBuf> {
    sdk_tool("platform-tools/adb").or_else(|| which("adb"))
}

fn resolve_emulator() -> Option<PathBuf> {
    sdk_tool("emulator/emulator").or_else(|| which("emulator"))
}

fn resolve_idb() -> Option<PathBuf> {
    which("idb")
}

fn sdk_tool(relative: &str) -> Option<PathBuf> {
    let relative = if cfg!(windows) && !relative.ends_with(".exe") {
        format!("{relative}.exe")
    } else {
        relative.to_string()
    };
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("ANDROID_HOME") {
        roots.push(PathBuf::from(home));
    }
    if let Some(home) = std::env::var_os("ANDROID_SDK_ROOT") {
        roots.push(PathBuf::from(home));
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        roots.push(home.join("Library/Android/sdk"));
        roots.push(home.join("Android/Sdk"));
    }
    roots
        .into_iter()
        .find_map(|root| existing(root.join(relative.as_str())))
}

fn which(name: &str) -> Option<PathBuf> {
    let name = if cfg!(windows) && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let extra = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(extra.into_iter().map(PathBuf::from))
        .find_map(|dir| existing(dir.join(&name)))
}

fn existing(path: impl AsRef<Path>) -> Option<PathBuf> {
    let path = path.as_ref();
    path.is_file().then(|| path.to_path_buf())
}

pub fn cli(args: &[String]) -> Result<String, String> {
    let verb = args.get(1).map(String::as_str).unwrap_or("");
    let id = args.get(2).map(String::as_str);
    match verb {
        "list" => serde_json::to_string(&list_devices()).map_err(|error| error.to_string()),
        "boot" => {
            let id = id.ok_or_else(|| "multara device boot <id>".to_string())?;
            set_power(id, true)?;
            Ok(r#"{"ok":true}"#.into())
        }
        "screen" => {
            let id = id.ok_or_else(|| "multara device screen <id> [file.png]".to_string())?;
            agent_screen(id, args.get(3).map(String::as_str))
        }
        "gesture" => {
            let id = id.ok_or_else(|| "multara device gesture <id> tap|swipe|scroll|back|home ...".to_string())?;
            agent_gesture(id, &args[3..])
        }
        "type" | "text" => {
            let id = id.ok_or_else(|| "multara device type <id> <text>".to_string())?;
            let text = args[3..].join(" ");
            input(id, "text", None, None, None, None, Some(&text))?;
            Ok("typed: check it on the next screenshot".into())
        }
        "tap" => {
            let id = id.ok_or_else(|| "multara device tap <id> <x> <y>".to_string())?;
            let x = args.get(3).and_then(|value| value.parse().ok());
            let y = args.get(4).and_then(|value| value.parse().ok());
            input(id, "tap", x, y, None, None, None)?;
            Ok(r#"{"ok":true}"#.into())
        }
        "home" => {
            let id = id.ok_or_else(|| "multara device home <id>".to_string())?;
            input(id, "home", None, None, None, None, None)?;
            Ok(r#"{"ok":true}"#.into())
        }
        _ => Err(
            "multara device list|boot <id>|screen <id> [file.png]|gesture <id> tap <x> <y>|gesture <id> swipe <x1> <y1> <x2> <y2>|gesture <id> scroll down|up|gesture <id> back|home|type <id> <text>"
                .into(),
        ),
    }
}

fn agent_screen(id: &str, file: Option<&str>) -> Result<String, String> {
    let shot = screenshot(id)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(shot.png_base64.trim())
        .map_err(|error| error.to_string())?;
    let path = screen_file(file);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
    }
    fs::write(&path, &bytes).map_err(|error| error.to_string())?;
    let (lines, note) = element_report(id, shot.width, shot.height).unwrap_or_else(|error| {
        (Vec::new(), format!("elements unavailable: {error}"))
    });
    let mut out = format!(
        "screenshot: {} ({})\n{}",
        path.display(),
        note,
        lines.join("\n")
    );
    if lines.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

fn screen_file(file: Option<&str>) -> PathBuf {
    let name = file.unwrap_or("device-screen.png");
    let path = PathBuf::from(name);
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(path)
    }
}

fn agent_gesture(id: &str, args: &[String]) -> Result<String, String> {
    let action = args.first().map(String::as_str).unwrap_or("");
    let number = |index: usize| args.get(index).and_then(|value| value.parse::<u32>().ok());
    match action {
        "tap" => input(id, "tap", number(1), number(2), None, None, None)?,
        "swipe" => input(id, "swipe", number(1), number(2), number(3), number(4), None)?,
        "long-press" => input(id, "long-press", number(1), number(2), number(1), number(2), None)?,
        "scroll" => {
            let (width, height) = device_point_size(id)?;
            let x = width / 2;
            let (y1, y2) = if args.get(1).map(String::as_str) == Some("up") {
                (height / 4, height * 3 / 4)
            } else {
                (height * 3 / 4, height / 4)
            };
            input(id, "swipe", Some(x), Some(y1), Some(x), Some(y2), None)?;
        }
        "back" => {
            let (width, height) = device_point_size(id).unwrap_or((390, 844));
            if device_kind(id)?.0 == "ios" {
                input(id, "swipe", Some(8), Some(height / 2), Some(width / 3), Some(height / 2), None)?;
            } else {
                input(id, "back", None, None, None, None, None)?;
            }
        }
        "home" => input(id, "home", None, None, None, None, None)?,
        _ => return Err("gesture: tap|swipe|long-press|scroll|back|home".into()),
    }
    Ok(format!("done: {action}"))
}

fn device_kind(id: &str) -> Result<(String, String), String> {
    let (host, id) = unprefix(id)?;
    with_host(host, || {
        let (kind, value) = split_id(&id)?;
        if kind == "avd" {
            return Ok(("android".into(), serial_for_avd(value)?));
        }
        Ok((kind.to_string(), value.to_string()))
    })
}

fn device_point_size(id: &str) -> Result<(u32, u32), String> {
    let (kind, value) = device_kind(id)?;
    if kind == "ios" {
        return Ok((390, 844));
    }
    let text = adb(&[&value, "shell", "wm", "size"])?;
    parse_wm_size(&text).ok_or_else(|| "device.unknown".into())
}

fn parse_wm_size(text: &str) -> Option<(u32, u32)> {
    text.lines().rev().find_map(|line| {
        let size = line.split_whitespace().last()?;
        let (width, height) = size.split_once('x')?;
        Some((width.parse().ok()?, height.parse().ok()?))
    })
}

fn element_report(id: &str, image_w: u32, image_h: u32) -> Result<(Vec<String>, String), String> {
    let (kind, value) = device_kind(id)?;
    if kind == "ios" {
        let (lines, points) = ios_elements(&value)?;
        let note = match points {
            Some((w, h)) if w > 0 && image_w > w => format!(
                "image {image_w}x{image_h} px, tap space {w}x{h} points; divide a position read on the image by {}",
                image_w / w
            ),
            Some((w, h)) => format!("image {image_w}x{image_h}; tap coordinates are points ({w}x{h})"),
            None => format!("image {image_w}x{image_h}; tap coordinates are the centres below"),
        };
        return Ok((lines, note));
    }
    let xml = adb(&[&value, "exec-out", "uiautomator", "dump", "/dev/tty"])
        .or_else(|_| adb(&[&value, "shell", "uiautomator", "dump", "/dev/tty"]))?;
    Ok((
        android_elements(&xml, image_w, image_h),
        format!("image {image_w}x{image_h}; tap coordinates match the image"),
    ))
}

fn android_elements(xml: &str, width: u32, height: u32) -> Vec<String> {
    let mut lines = Vec::new();
    for node in xml.split("<node ").skip(1) {
        if lines.len() >= 80 {
            break;
        }
        let Some(bounds) = xml_attr(node, "bounds") else { continue };
        let Some((x1, y1, x2, y2)) = parse_bounds(&bounds) else { continue };
        if x2 <= x1 || y2 <= y1 {
            continue;
        }
        let cx = x1.saturating_add(x2) / 2;
        let cy = y1.saturating_add(y2) / 2;
        if cx > width || cy > height {
            continue;
        }
        let text = xml_attr(node, "text").unwrap_or_default();
        let desc = xml_attr(node, "content-desc").unwrap_or_default();
        let class_name = xml_attr(node, "class").unwrap_or_default();
        let edit = class_name.ends_with("EditText");
        if text.is_empty() && desc.is_empty() && !edit {
            continue;
        }
        if x2.saturating_sub(x1) + 8 >= width && y2.saturating_sub(y1) + 8 >= height {
            continue;
        }
        let kind = if edit {
            "field"
        } else if xml_attr(node, "clickable").as_deref() == Some("true") {
            "button"
        } else {
            "text"
        };
        let label = if text.is_empty() { desc } else { text };
        let label: String = label.chars().take(70).collect();
        lines.push(format!("- {kind} \"{label}\" centre=({cx},{cy})"));
    }
    lines
}

fn xml_attr(node: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let rest = node.split_once(&key)?.1;
    Some(rest.split('"').next()?.to_string())
}

fn parse_bounds(bounds: &str) -> Option<(u32, u32, u32, u32)> {
    let numbers: Vec<u32> = bounds
        .split(|ch: char| !ch.is_ascii_digit())
        .filter(|item| !item.is_empty())
        .filter_map(|item| item.parse().ok())
        .collect();
    if numbers.len() != 4 {
        return None;
    }
    Some((numbers[0], numbers[1], numbers[2], numbers[3]))
}

fn ios_elements(udid: &str) -> Result<(Vec<String>, Option<(u32, u32)>), String> {
    let raw = ios_tree(udid)?;
    let value: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    let mut lines = Vec::new();
    let mut points = None;
    walk_ios_tree(&value, &mut lines, &mut points);
    Ok((lines, points))
}

fn ios_tree(udid: &str) -> Result<String, String> {
    if let Some(idb) = resolve_idb() {
        if let Ok(text) = command_stdout(&idb, &["ui", "describe-all", "--udid", udid]) {
            if text.trim_start().starts_with('{') || text.trim_start().starts_with('[') {
                return Ok(text);
            }
        }
    }
    if let Some(axe) = which("axe") {
        return command_stdout(&axe, &["describe-ui", "--udid", udid]);
    }
    Err("device.iosTouch".into())
}

fn walk_ios_tree(node: &Value, lines: &mut Vec<String>, points: &mut Option<(u32, u32)>) {
    if lines.len() >= 80 {
        return;
    }
    if let Some(list) = node.as_array() {
        for child in list {
            walk_ios_tree(child, lines, points);
        }
        return;
    }
    let Some(object) = node.as_object() else { return };
    let frame = object.get("frame").and_then(Value::as_object);
    if points.is_none() {
        if let Some(frame) = frame {
            let width = json_u32(frame.get("width"));
            let height = json_u32(frame.get("height"));
            if width >= 300 {
                *points = Some((width, height));
            }
        }
    }
    let label = json_text(object.get("AXLabel"))
        .or_else(|| json_text(object.get("title")))
        .unwrap_or_default();
    let value = json_text(object.get("AXValue")).unwrap_or_default();
    let kind = json_text(object.get("type"))
        .or_else(|| json_text(object.get("role_description")))
        .unwrap_or_default();
    if let Some(frame) = frame {
        let x = json_u32(frame.get("x"));
        let y = json_u32(frame.get("y"));
        let width = json_u32(frame.get("width"));
        let height = json_u32(frame.get("height"));
        let field = kind.contains("Field") || kind.contains("TextArea");
        if width > 0 && height > 0 && (!label.is_empty() || !value.is_empty() || field || kind == "Button") {
            let shown = if label.is_empty() { value } else { label };
            let shown: String = shown.chars().take(70).collect();
            let name = if field { "field" } else if kind == "Button" { "button" } else { "text" };
            lines.push(format!(
                "- {name} \"{shown}\" centre=({},{})",
                x + width / 2,
                y + height / 2
            ));
        }
    }
    if let Some(children) = object.get("children") {
        walk_ios_tree(children, lines, points);
    }
}

fn json_text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty()).map(str::to_string)
}

fn json_u32(value: Option<&Value>) -> u32 {
    value.and_then(Value::as_f64).map(|number| number.max(0.0) as u32).unwrap_or(0)
}

#[tauri::command]
pub fn list_device_hosts() -> Vec<SshHost> {
    load_hosts()
}

#[tauri::command]
pub fn add_device_host(target: String, label: Option<String>) -> Result<SshHost, String> {
    add_host(&target, label.as_deref().unwrap_or(""))
}

#[tauri::command]
pub fn remove_device_host(alias: String) -> Result<(), String> {
    remove_host(&alias)
}

async fn off_main<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn list_host_devices() -> DeviceList {
    off_main(list_devices)
        .await
        .unwrap_or_else(|note| DeviceList {
            devices: Vec::new(),
            notes: vec![note],
        })
}

#[tauri::command]
pub async fn device_power(id: String, on: bool) -> Result<(), String> {
    off_main(move || set_power(&id, on)).await?
}

#[tauri::command]
pub async fn device_screenshot(id: String) -> Result<DeviceShot, String> {
    off_main(move || screenshot(&id)).await?
}

#[tauri::command]
pub async fn write_user_file(path: String, bytes_base64: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || write_user_file_blocking(&path, &bytes_base64))
        .await
        .map_err(|error| error.to_string())?
}

fn write_user_file_blocking(path: &str, bytes_base64: &str) -> Result<(), String> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("device.screenshotFailed".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(bytes_base64.trim())
        .map_err(|_| "device.screenshotFailed".to_string())?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err("device.screenshotFailed".into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(path, bytes).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn device_input(
    id: String,
    action: String,
    x: Option<u32>,
    y: Option<u32>,
    x2: Option<u32>,
    y2: Option<u32>,
    text: Option<String>,
) -> Result<(), String> {
    input(&id, &action, x, y, x2, y2, text.as_deref())
}

fn set_ui(id: &str, action: &str, value: &str) -> Result<(), String> {
    let (host, id) = unprefix(id)?;
    with_host(host, || set_ui_here(&id, action, value))
}

fn set_ui_here(id: &str, action: &str, value: &str) -> Result<(), String> {
    let (kind, token) = split_id(id)?;
    match kind {
        "ios" => match action {
            "appearance" if value == "light" || value == "dark" => {
                simctl(&["ui", token, "appearance", value]).map(|_| ())
            }
            "text" => simctl(&["ui", token, "content_size", ios_text_size(value)?]).map(|_| ()),
            _ => Err("device.unknown".into()),
        },
        "avd" | "android" => {
            let serial = if kind == "avd" {
                serial_for_avd(token)?
            } else {
                token.to_string()
            };
            match action {
                "appearance" => adb(&[
                    &serial,
                    "shell",
                    "cmd",
                    "uimode",
                    "night",
                    if value == "dark" { "yes" } else { "no" },
                ])
                .map(|_| ()),
                "text" => adb(&[
                    &serial,
                    "shell",
                    "settings",
                    "put",
                    "system",
                    "font_scale",
                    android_text_scale(value)?,
                ])
                .map(|_| ()),
                _ => Err("device.unknown".into()),
            }
        }
        _ => Err("device.unknown".into()),
    }
}

fn ios_text_size(value: &str) -> Result<&str, String> {
    match value {
        "small" => Ok("small"),
        "default" => Ok("large"),
        "large" => Ok("extra-extra-large"),
        "extra-large" => Ok("accessibility-large"),
        _ => Err("device.unknown".into()),
    }
}

fn android_text_scale(value: &str) -> Result<&str, String> {
    match value {
        "small" => Ok("0.85"),
        "default" => Ok("1.0"),
        "large" => Ok("1.15"),
        "extra-large" => Ok("1.3"),
        _ => Err("device.unknown".into()),
    }
}

fn ax_set(udid: &str, key: &str, value: &str) -> Result<(), String> {
    let bin = crate::device_hub::ax_settings_bin().ok_or_else(|| "device.noAxSettings".to_string())?;
    let path = bin.to_string_lossy().to_string();
    simctl(&["spawn", udid, &path, "set", key, value]).map(|_| ())
}

fn ios_service(permission: &str) -> Result<&str, String> {
    match permission {
        "camera" => Ok("camera"),
        "microphone" => Ok("microphone"),
        "photos" => Ok("photos"),
        "contacts" => Ok("contacts"),
        "calendar" => Ok("calendar"),
        "reminders" => Ok("reminders"),
        "location" => Ok("location"),
        "motion" => Ok("motion"),
        "media-library" => Ok("media-library"),
        "faceid" => Ok("faceid"),
        _ => Err("device.unknown".into()),
    }
}

fn apply_action(
    id: &str,
    action: &str,
    value: Option<&str>,
    app_id: Option<&str>,
    permission: Option<&str>,
    decision: Option<&str>,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Result<(), String> {
    let (host, id) = unprefix(id)?;
    with_host(host, || apply_action_here(&id, action, value, app_id, permission, decision, latitude, longitude))
}

fn apply_action_here(
    id: &str,
    action: &str,
    value: Option<&str>,
    app_id: Option<&str>,
    permission: Option<&str>,
    decision: Option<&str>,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Result<(), String> {
    let (kind, token) = split_id(id)?;
    if kind == "ios" {
        return apply_ios(token, action, value, app_id, permission, decision, latitude, longitude);
    }
    let serial = if kind == "avd" { serial_for_avd(token)? } else if kind == "android" { token.to_string() } else {
        return Err("device.unknown".into());
    };
    apply_android(&serial, action, value, app_id, permission, decision, latitude, longitude)
}

fn apply_ios(
    udid: &str,
    action: &str,
    value: Option<&str>,
    app_id: Option<&str>,
    permission: Option<&str>,
    decision: Option<&str>,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Result<(), String> {
    match action {
        "setLiquidGlass" => ax_set(udid, "liquid-glass", value.unwrap_or("clear")),
        "setColorFilter" => ax_set(udid, "color-filter", value.unwrap_or("none")),
        "setToggle" => {
            let on = decision == Some("on");
            if value == Some("increaseContrast") {
                return simctl(&["ui", udid, "increase_contrast", if on { "enabled" } else { "disabled" }]).map(|_| ());
            }
            let key = match value {
                Some("reduceMotion") => "reduce-motion",
                Some("reduceTransparency") => "reduce-transparency",
                Some("showBorders") => "show-borders",
                Some("voiceOver") => "voiceover",
                _ => return Err("device.unknown".into()),
            };
            ax_set(udid, key, if on { "on" } else { "off" })
        }
        "setLocation" => {
            let point = format!("{},{}", latitude.unwrap_or(0.0), longitude.unwrap_or(0.0));
            simctl(&["location", udid, "set", &point]).map(|_| ())
        }
        "clearLocation" => simctl(&["location", udid, "clear"]).map(|_| ()),
        "setPermission" => {
            let app = app_id.ok_or_else(|| "device.unknown".to_string())?;
            let decision = decision.unwrap_or("grant");
            if permission == Some("notifications") {
                return Err("device.noAxSettings".into());
            }
            let service = ios_service(permission.unwrap_or(""))?;
            simctl(&["privacy", udid, decision, service, app]).map(|_| ())
        }
        "openUrl" => simctl(&["openurl", udid, value.unwrap_or("")]).map(|_| ()),
        "launchApp" => simctl(&["launch", udid, app_id.or(value).unwrap_or("")]).map(|_| ()),
        "terminateApp" => simctl(&["terminate", udid, app_id.or(value).unwrap_or("")]).map(|_| ()),
        "sendPush" => {
            let app = app_id.ok_or_else(|| "device.unknown".to_string())?;
            let alert = serde_json::json!({ "aps": { "alert": value.unwrap_or("") } });
            let path = std::env::temp_dir().join(format!("multara-push-{udid}.json"));
            std::fs::write(&path, alert.to_string()).map_err(|error| error.to_string())?;
            let path_text = path.to_string_lossy().to_string();
            let result = simctl(&["push", udid, app, &path_text]).map(|_| ());
            let _ = std::fs::remove_file(&path);
            result
        }
        _ => Err("device.unknown".into()),
    }
}

fn apply_android(
    serial: &str,
    action: &str,
    value: Option<&str>,
    app_id: Option<&str>,
    permission: Option<&str>,
    decision: Option<&str>,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Result<(), String> {
    match action {
        "setToggle" if value == Some("networkEnabled") => {
            let state = if decision == Some("on") { "enable" } else { "disable" };
            adb(&[serial, "shell", "svc", "wifi", state])?;
            adb(&[serial, "shell", "svc", "data", state]).map(|_| ())
        }
        "setToggle" if value == Some("reduceMotion") => {
            let scale = if decision == Some("on") { "0" } else { "1" };
            for key in ["animator_duration_scale", "transition_animation_scale", "window_animation_scale"] {
                adb(&[serial, "shell", "settings", "put", "global", key, scale])?;
            }
            Ok(())
        }
        "setLocation" => adb(&[
            serial,
            "emu",
            "geo",
            "fix",
            &longitude.unwrap_or(0.0).to_string(),
            &latitude.unwrap_or(0.0).to_string(),
        ]).map(|_| ()),
        "setPermission" => {
            let app = app_id.ok_or_else(|| "device.unknown".to_string())?;
            let names: &[&str] = match permission {
                Some("camera") => &["android.permission.CAMERA"],
                Some("microphone") => &["android.permission.RECORD_AUDIO"],
                Some("photos") => &["android.permission.READ_MEDIA_IMAGES", "android.permission.READ_EXTERNAL_STORAGE"],
                Some("contacts") => &["android.permission.READ_CONTACTS", "android.permission.WRITE_CONTACTS"],
                Some("calendar") => &["android.permission.READ_CALENDAR", "android.permission.WRITE_CALENDAR"],
                Some("location") => &["android.permission.ACCESS_FINE_LOCATION", "android.permission.ACCESS_COARSE_LOCATION"],
                Some("notifications") => &["android.permission.POST_NOTIFICATIONS"],
                Some("motion") => &["android.permission.ACTIVITY_RECOGNITION"],
                _ => return Err("device.unknown".into()),
            };
            let verb = if decision == Some("revoke") { "revoke" } else { "grant" };
            let mut applied = false;
            for name in names {
                if adb(&[serial, "shell", "pm", verb, app, name]).is_ok() {
                    applied = true;
                }
            }
            if applied { Ok(()) } else { Err("device.unknown".into()) }
        }
        "openUrl" => adb(&[serial, "shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", value.unwrap_or("")]).map(|_| ()),
        "launchApp" => adb(&[serial, "shell", "monkey", "-p", app_id.or(value).unwrap_or(""), "-c", "android.intent.category.LAUNCHER", "1"]).map(|_| ()),
        "terminateApp" => adb(&[serial, "shell", "am", "force-stop", app_id.or(value).unwrap_or("")]).map(|_| ()),
        _ => Err("device.unknown".into()),
    }
}

#[tauri::command]
pub async fn device_action(
    id: String,
    action: String,
    value: Option<String>,
    app_id: Option<String>,
    permission: Option<String>,
    decision: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Result<(), String> {
    off_main(move || {
        apply_action(
            &id,
            &action,
            value.as_deref(),
            app_id.as_deref(),
            permission.as_deref(),
            decision.as_deref(),
            latitude,
            longitude,
        )
    })
    .await?
}

#[tauri::command]
pub async fn device_ui(id: String, action: String, value: String) -> Result<(), String> {
    off_main(move || set_ui(&id, &action, &value)).await?
}

#[cfg(test)]
mod tests {
    use super::{
        android_elements, avdmanager_failure_note, emulator_failure, encode_adb_text, parse_adb,
        parse_avds, parse_simctl, png_size, simulator_plist_used, tool_note,
    };

    #[test]
    fn simctl_lists_available_devices_once() {
        let raw = r#"{
          "devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-18-2": [
              {"udid":"AAAA-BBBB","name":"iPhone 16","state":"Booted","isAvailable":true},
              {"udid":"CCCC-DDDD","name":"iPad","state":"Shutdown","isAvailable":false}
            ],
            "com.apple.CoreSimulator.SimRuntime.iOS-17-5": [
              {"udid":"AAAA-BBBB","name":"iPhone 16","state":"Booted","isAvailable":true}
            ]
          }
        }"#;
        let devices = parse_simctl(raw).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "ios:AAAA-BBBB");
        assert_eq!(devices[0].state, "booted");
        assert_eq!(devices[0].detail, "iOS 18.2");
    }

    #[test]
    fn simctl_skips_watchos() {
        let raw = r#"{
          "devices": {
            "com.apple.CoreSimulator.SimRuntime.watchOS-11-2": [
              {"udid":"WATCH-1","name":"Apple Watch","state":"Shutdown","isAvailable":true}
            ],
            "com.apple.CoreSimulator.SimRuntime.iOS-26-3": [
              {"udid":"PHONE-1","name":"iPhone 17","state":"Shutdown","isAvailable":true}
            ]
          }
        }"#;
        let devices = parse_simctl(raw).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "iPhone 17");
    }

    #[test]
    fn simulator_plist_counts_only_dated_use() {
        let unused = r#"<plist><key>lastBootedAt</key><null/><key>lastUsedAt</key><null/></plist>"#;
        assert!(!simulator_plist_used(unused));
        let used = "<plist><key>lastBootedAt</key>\n<date>2026-01-01T00:00:00Z</date></plist>";
        assert!(simulator_plist_used(used));
    }

    #[test]
    fn avdmanager_failure_matches_hub_detail() {
        assert_eq!(
            avdmanager_failure_note(
                "/Users/tomiaa/Library/Android/sdk/cmdline-tools/latest/bin/avdmanager"
            ),
            "[android-utils] Failed to run `avdmanager list avd`: Error: Command failed: /Users/tomiaa/Library/Android/sdk/cmdline-tools/latest/bin/avdmanager list avd"
        );
    }

    #[test]
    fn adb_splits_emulator_and_phone() {
        let raw = "\
List of devices attached\n\
emulator-5554 device product:sdk model:Pixel_8 device:emu\n\
R5CT123 device usb:1 model:SM_S9180\n\
unauthorized-1 unauthorized\n";
        let devices = parse_adb(raw);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].kind, "emulator");
        assert_eq!(devices[0].state, "booted");
        assert_eq!(devices[0].name, "Pixel 8");
        assert_eq!(devices[1].kind, "phone");
        assert_eq!(devices[2].state, "off");
    }

    #[test]
    fn avd_names_skip_noise() {
        assert_eq!(
            parse_avds("Pixel_8\nINFO    | waiting\n\nPixel_7\n"),
            vec!["Pixel_8", "Pixel_7"]
        );
    }

    #[test]
    fn adb_text_escapes_spaces() {
        assert_eq!(encode_adb_text("hi there"), "hi%sthere");
    }

    #[test]
    fn missing_simctl_becomes_a_stable_note() {
        let note = tool_note(
            "xcrun: error: unable to find utility \"simctl\", not a developer tool or in PATH",
        );
        assert_eq!(note, "device.noXcode");
    }

    #[test]
    fn emulator_failure_uses_the_fatal_line() {
        let log = "\
INFO         | Checking system compatibility:\n\
INFO         |      Error: Your device does not have enough disk space to run avd: `Pixel_9a`\n\
FATAL        | Your device does not have enough disk space to run avd: `Pixel_9a`.\n";
        assert_eq!(
            emulator_failure(log),
            "Your device does not have enough disk space to run avd: `Pixel_9a`."
        );
    }

    #[test]
    fn screen_elements_use_real_pixel_centres() {
        let xml = r#"<hierarchy><node text="" content-desc="" class="android.widget.FrameLayout" bounds="[0,0][100,200]" clickable="false"><node text="Save" content-desc="" class="android.widget.Button" clickable="true" bounds="[10,20][90,60]" /></node></hierarchy>"#;
        let lines = android_elements(xml, 100, 200);
        assert_eq!(lines, vec!["- button \"Save\" centre=(50,40)".to_string()]);
    }

    #[test]
    fn png_header_size() {
        let mut bytes = vec![0u8; 24];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes[16..20].copy_from_slice(&1170u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&2532u32.to_be_bytes());
        assert_eq!(png_size(&bytes), Some((1170, 2532)));
    }
}

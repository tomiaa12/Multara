use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

static OWNERS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
static JOBS: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = LazyLock::new(Default::default);
#[tauri::command]
pub fn test_busy(id: String) -> bool {
    OWNERS.lock().map(|m| m.contains_key(&id)).unwrap_or(true)
}

pub(super) fn check_owner(id: &str, owner: &str) -> Result<(), String> {
    if OWNERS.lock().map_err(err)?.get(id).map(String::as_str) != Some(owner) {
        return Err("设备未由当前任务占用".into());
    }
    Ok(())
}
#[tauri::command]
pub fn test_lease(id: String, owner: String, acquire: bool) -> Result<bool, String> {
    uuid::Uuid::parse_str(&owner).map_err(err)?;
    let mut map = OWNERS.lock().map_err(err)?;
    if acquire {
        if let Some(current) = map.get(&id) {
            return Ok(current == &owner);
        }
        map.insert(id, owner);
    } else if map.get(&id) == Some(&owner) {
        map.remove(&id);
    } else {
        return Err("设备占用者不匹配".into());
    }
    Ok(true)
}

pub(crate) struct Manual(String, String);
impl Drop for Manual {
    fn drop(&mut self) {
        let _ = test_lease(self.0.clone(), self.1.clone(), false);
    }
}
pub(crate) fn manual(id: &str) -> Result<Manual, String> {
    let owner = uuid::Uuid::new_v4().to_string();
    if !test_lease(id.into(), owner.clone(), true)? {
        return Err("设备正由测试中心使用".into());
    }
    Ok(Manual(id.into(), owner))
}

pub(super) fn output_dir(app: &tauri::AppHandle, owner: &str) -> Result<PathBuf, String> {
    let id = uuid::Uuid::parse_str(owner).map_err(err)?;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(err)?
        .join("testing")
        .join(id.to_string());
    fs::create_dir_all(&dir).map_err(err)?;
    Ok(dir)
}

#[tauri::command]
pub fn test_detect(root: String, platform: String) -> Result<Value, String> {
    let path = Path::new(&root);
    if !path.is_absolute() || !path.is_dir() {
        return Err("请选择本机源码目录".into());
    }
    let has = |s: &str| path.join(s).exists();
    let pkg = fs::read_to_string(path.join("package.json")).unwrap_or_default();
    let ios = platform == "ios";
    let has_ext = |ext: &str| {
        fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .any(|x| x.path().extension().is_some_and(|e| e == ext))
    };
    let (framework, cmd, artifact) = if has("pubspec.yaml") {
        if ios {
            (
                "Flutter",
                "flutter build ios --simulator",
                "build/ios/iphonesimulator/Runner.app",
            )
        } else {
            (
                "Flutter",
                "flutter build apk --debug",
                "build/app/outputs/flutter-apk/app-debug.apk",
            )
        }
    } else if has_ext("csproj") {
        (
            "MAUI",
            if ios {
                "dotnet build -f net9.0-ios -r iossimulator-arm64"
            } else {
                "dotnet build -f net9.0-android"
            },
            "",
        )
    } else if pkg.contains("@nativescript/core") {
        (
            "NativeScript",
            if ios {
                "ns build ios --emulator"
            } else {
                "ns build android"
            },
            "",
        )
    } else {
        let name = if pkg.contains("@capacitor/core") {
            "Capacitor"
        } else if pkg.contains("\"expo\"") {
            "Expo"
        } else if pkg.contains("react-native") {
            "React Native"
        } else if has("shared") {
            "KMP"
        } else {
            "Native"
        };
        if ios {
            (
                name,
                "xcodebuild -sdk iphonesimulator -configuration Debug build",
                "",
            )
        } else if has("android/gradlew") {
            (
                name,
                if cfg!(windows) {
                    "android\\gradlew.bat -p android assembleDebug"
                } else {
                    "./android/gradlew -p android assembleDebug"
                },
                "android/app/build/outputs/apk/debug/app-debug.apk",
            )
        } else {
            (
                name,
                if cfg!(windows) {
                    ".\\gradlew.bat assembleDebug"
                } else {
                    "./gradlew assembleDebug"
                },
                "app/build/outputs/apk/debug/app-debug.apk",
            )
        }
    };
    Ok(
        json!({"framework":framework,"command":cmd,"package":if artifact.is_empty(){String::new()}else{path.join(artifact).display().to_string()}}),
    )
}

#[tauri::command]
pub fn test_stop(owner: String) {
    if let Ok(jobs) = JOBS.lock() {
        if let Some(flag) = jobs.get(&owner) {
            flag.store(true, Ordering::Release)
        }
    }
}

pub(super) fn begin_drive(owner: &str) -> Result<Arc<AtomicBool>, String> {
    let flag = Arc::new(AtomicBool::new(false));
    let mut jobs = JOBS.lock().map_err(err)?;
    if jobs.contains_key(owner) {
        return Err("已有运行进程".into());
    }
    jobs.insert(owner.to_string(), flag.clone());
    Ok(flag)
}

pub(super) fn end_drive(owner: &str) {
    if let Ok(mut jobs) = JOBS.lock() {
        jobs.remove(owner);
    }
}

#[tauri::command]
pub fn test_drive_busy(owner: String) -> bool {
    JOBS.lock()
        .map(|jobs| jobs.contains_key(&owner))
        .unwrap_or(true)
}

fn execute(
    mut command: Command,
    root: &Path,
    dir: &Path,
    until: Instant,
    flag: &AtomicBool,
) -> Result<String, String> {
    let log = dir.join("process.log");
    let file = fs::File::create(&log).map_err(err)?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(err)?)
        .stderr(file)
        .spawn()
        .map_err(err)?;
    loop {
        if let Some(status) = child.try_wait().map_err(err)? {
            let bytes = fs::read(log).map_err(err)?;
            let tail =
                String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(32000)..]).to_string();
            return if status.success() {
                Ok(tail)
            } else {
                Err(format!("{status}\n{tail}"))
            };
        }
        if flag.load(Ordering::Acquire) || Instant::now() > until {
            crate::git::kill_process_tree(child.id());
            let _ = child.kill();
            child.wait().map_err(err)?;
            return Err("任务超时或已取消".into());
        }
        std::thread::sleep(Duration::from_millis(150))
    }
}

#[tauri::command]
pub async fn test_process(
    app: tauri::AppHandle,
    owner: String,
    id: String,
    root: String,
    command: String,
    timeout: u64,
    trace: Option<Value>,
) -> Result<String, String> {
    let dir = output_dir(&app, &owner)?;
    check_owner(&id, &owner)?;
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = JOBS.lock().map_err(err)?;
        if jobs.contains_key(&owner) {
            return Err("已有运行进程".into());
        }
        jobs.insert(owner.clone(), flag.clone());
    }
    let job_key = owner.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let root = Path::new(&root);
        if !root.is_absolute() || !root.is_dir() {
            return Err("工作目录无效".into());
        }
        let until = Instant::now() + Duration::from_secs(timeout.clamp(1, 7200));
        let run = |cmd| execute(cmd, root, &dir, until, &flag);
        if let Some(trace) = trace {
            check_owner(&id, &owner)?;
            if id.starts_with("ssh:") || device::device_kind(&id)?.0 != "android" {
                return Err("需要本机 Android 设备".into());
            }
            let serial = device::device_kind(&id)?.1;
            let path = dir.join("trace.json");
            fs::write(&path, trace.to_string()).map_err(err)?;
            let mut logs = String::new();
            for op in ["validate", "compile"] {
                let mut cmd = crate::process::command(
                    crate::device_hub::find_node().ok_or("Node.js unavailable")?,
                );
                cmd.args(["packages/cli/src/main.ts", op])
                    .arg(&path)
                    .args(["--adapter", "packages/adapter-maestro/src/index.ts"]);
                if op == "compile" {
                    cmd.arg("--out").arg(&dir);
                }
                logs.push_str(&run(cmd)?);
            }
            let flow = dir.join(format!("{owner}.flow.yaml"));
            if !flow.is_file() {
                return Err("未找到编译后的 Maestro 文件".into());
            }
            let mut cmd = crate::process::command("maestro");
            cmd.args(["--device", &serial, "test"]).arg(flow);
            logs.push_str(&run(cmd)?);
            return Ok(logs);
        }
        #[cfg(windows)]
        let mut cmd = crate::process::command("cmd.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.args(["/D", "/S", "/C"])
                .raw_arg(format!("\"{command}\""));
        }
        #[cfg(not(windows))]
        let mut cmd = crate::process::command("sh");
        #[cfg(not(windows))]
        cmd.args(["-c", &command]);
        run(cmd)
    })
    .await;
    JOBS.lock().map_err(err)?.remove(&job_key);
    result.map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lock_guards_manual_and_foreign_release() {
        let id = "avd:fixture".to_string();
        let owner = uuid::Uuid::new_v4().to_string();
        assert!(test_lease(id.clone(), owner.clone(), true).unwrap());
        assert!(manual(&id).is_err());
        assert!(test_lease(id.clone(), uuid::Uuid::new_v4().to_string(), false).is_err());
        assert!(test_lease(id.clone(), owner, false).unwrap());
        assert!(manual(&id).is_ok());
    }
}

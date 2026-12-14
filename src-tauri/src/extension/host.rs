//! 扩展子进程：不继承父进程环境，工作目录固定在扩展目录，按进程组回收。
//! 不做系统沙箱。确认卡负责告诉用户「会以你的身份运行程序」。

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::Value;

const BASE_KEYS: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "TEMP",
    "TMP",
    "SYSTEMROOT",
    "WINDIR",
    "PATHEXT",
    "COMSPEC",
];

/// 清单里写了也不能传下去的变量。Multara 自己的 token、密码、代理都不进扩展进程。
pub fn forbidden_env(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    upper.starts_with("MULTARA_")
        || upper.ends_with("_TOKEN")
        || upper.ends_with("_PASSWORD")
        || upper.ends_with("_SECRET")
        || upper.contains("PROXY")
}

pub fn scrubbed_env(extra: &[(String, String)]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for key in BASE_KEYS {
        if let Ok(value) = std::env::var(key) {
            if !forbidden_env(key) {
                out.push(((*key).to_string(), value));
            }
        }
    }
    for (key, value) in extra {
        if key.is_empty() || forbidden_env(key) {
            continue;
        }
        out.retain(|(existing, _)| existing != key);
        out.push((key.clone(), value.clone()));
    }
    out
}

pub fn command(program: &str, args: &[String], dir: &Path, extra: &[(String, String)]) -> Command {
    let mut cmd = crate::process::command(program);
    cmd.env_clear();
    for (key, value) in scrubbed_env(extra) {
        cmd.env(key, value);
    }
    cmd.current_dir(dir);
    cmd.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd
}

fn procs_dir(ext_id: &str) -> Option<PathBuf> {
    super::data_dir(ext_id).map(|dir| dir.join("procs"))
}

pub fn track(ext_id: &str, pid: u32) {
    let Some(dir) = procs_dir(ext_id) else {
        return;
    };
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join(pid.to_string()), "");
}

pub fn untrack(ext_id: &str, pid: u32) {
    if let Some(dir) = procs_dir(ext_id) {
        let _ = fs::remove_file(dir.join(pid.to_string()));
    }
}

fn kill_pid(pid: u32) {
    #[cfg(unix)]
    {
        let _ = crate::process::command("kill")
            .args(["-TERM", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(unix))]
    {
        let _ = crate::process::command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// 停用、卸载或退出时关掉这个扩展拉起的全部进程。
pub fn stop_extension(ext_id: &str) {
    let Some(dir) = procs_dir(ext_id) else {
        return;
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        if let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() {
            kill_pid(pid);
        }
        let _ = fs::remove_file(entry.path());
    }
}

/// 常驻进程（MCP、运行时）：继承当前 stdio，直到对方退出。
pub fn run_inherit(
    ext_id: &str,
    program: &str,
    args: &[String],
    dir: &Path,
    extra: &[(String, String)],
) -> Result<i32, String> {
    let mut child = command(program, args, dir, extra)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| {
            tr!(
                "启动 {program} 失败：{error}",
                program = program,
                error = error
            )
        })?;
    let pid = child.id();
    track(ext_id, pid);
    let status = child.wait().map_err(|error| error.to_string());
    untrack(ext_id, pid);
    Ok(status?.code().unwrap_or(1))
}

/// 一次性 handler。超时后按进程组结束。默认 30 秒，上限 5 分钟。
pub fn run_handler(
    ext_id: &str,
    program: &str,
    args: &[String],
    dir: &Path,
    extra: &[(String, String)],
    stdin_text: &str,
    timeout: Duration,
) -> Result<String, String> {
    let timeout = timeout.clamp(Duration::from_secs(1), Duration::from_secs(300));
    let mut child = command(program, args, dir, extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            tr!(
                "启动 {program} 失败：{error}",
                program = program,
                error = error
            )
        })?;
    let pid = child.id();
    track(ext_id, pid);
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_text.as_bytes());
    }
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() > timeout {
            kill_pid(pid);
            let _ = child.wait();
            untrack(ext_id, pid);
            return Err(tr!("扩展程序超过 {secs} 秒", secs = timeout.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    untrack(ext_id, pid);
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    if !status.success() {
        let mut err = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let _ = stderr.read_to_string(&mut err);
        }
        return Err(if err.trim().is_empty() {
            tr!("扩展程序退出码 {code}", code = status.code().unwrap_or(1))
        } else {
            err.trim().to_string()
        });
    }
    Ok(out)
}

fn secrets_dir(ext_id: &str) -> Result<PathBuf, String> {
    let dir = super::data_dir(ext_id)
        .ok_or_else(|| tr!("找不到扩展数据目录"))?
        .join("secrets");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

fn valid_secret_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        && !name.starts_with('.')
}

pub fn secret_set(ext_id: &str, name: &str, value: &str) -> Result<(), String> {
    if !valid_secret_name(name) {
        return Err(tr!("凭据名称不合法"));
    }
    let path = secrets_dir(ext_id)?.join(name);
    fs::write(&path, value).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn secret_get(ext_id: &str, name: &str) -> Result<String, String> {
    if !valid_secret_name(name) {
        return Err(tr!("凭据名称不合法"));
    }
    let path = secrets_dir(ext_id)?.join(name);
    fs::read_to_string(&path).map_err(|_| tr!("没有凭据 {name}", name = name))
}

/// 把清单里的 `${setting:key}` 换成当前值。`${secret:}` 不放进环境变量。
pub fn resolve_env_value(
    db: &rusqlite::Connection,
    loaded: &super::Loaded,
    raw: &str,
) -> Result<String, String> {
    if let Some(key) = raw
        .strip_prefix("${setting:")
        .and_then(|rest| rest.strip_suffix('}'))
    {
        return Ok(match super::setting_value(db, loaded, key) {
            Value::String(text) => text,
            Value::Null => String::new(),
            other => other.to_string(),
        });
    }
    if raw.starts_with("${secret:") {
        return Err(tr!("凭据不能放进环境变量，请在程序里用 secrets.get"));
    }
    Ok(raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_multara_and_proxy_env() {
        let extra = vec![
            ("PATH".into(), "/bin".into()),
            ("MULTARA_CLI".into(), "/secret".into()),
            ("GITHUB_TOKEN".into(), "t".into()),
            ("HTTP_PROXY".into(), "http://127.0.0.1:1".into()),
            ("CMDB_ENV".into(), "sit".into()),
        ];
        let env = scrubbed_env(&extra);
        let keys = env.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>();
        assert!(keys.contains(&"CMDB_ENV"));
        assert!(!keys.contains(&"MULTARA_CLI"));
        assert!(!keys.contains(&"GITHUB_TOKEN"));
        assert!(!keys.contains(&"HTTP_PROXY"));
    }
}

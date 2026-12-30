//! 智能体进程在独立进程组里，应用退出时不会跟着结束。
//! 这里记下本进程拉起的进程组，退出时同步杀掉；下次启动再清掉上次没来得及杀掉的残留。

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{LazyLock, Mutex, OnceLock},
};

const REGISTRY_FILE: &str = "runtime-pids";

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static LIVE: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn prepare(data_dir: &Path) {
    let _ = DATA_DIR.set(data_dir.to_path_buf());
    reap_leftovers(data_dir);
}

pub fn remember(pid: u32) {
    if pid == 0 {
        return;
    }
    if let Ok(mut live) = LIVE.lock() {
        live.insert(pid);
        persist(&live);
    }
}

pub fn forget(pid: u32) {
    if let Ok(mut live) = LIVE.lock() {
        if live.remove(&pid) {
            persist(&live);
        }
    }
}

/// 退出时不能等监督线程自己收尾：进程先结束的话，独立进程组会留下来。
pub fn kill_live() {
    let pids: Vec<u32> = LIVE
        .lock()
        .map(|live| live.iter().copied().collect())
        .unwrap_or_default();
    for pid in pids {
        kill_group(pid);
    }
    if let Ok(mut live) = LIVE.lock() {
        live.clear();
        persist(&live);
    }
}

fn persist(live: &HashSet<u32>) {
    let Some(dir) = DATA_DIR.get() else {
        return;
    };
    let mut lines: Vec<String> = live.iter().map(|pid| pid.to_string()).collect();
    lines.sort();
    let _ = fs::write(dir.join(REGISTRY_FILE), lines.join("\n"));
}

fn reap_leftovers(data_dir: &Path) {
    let recorded = read_registry(&data_dir.join(REGISTRY_FILE));
    let mut killed = HashSet::new();
    for pid in recorded {
        if pid == std::process::id() {
            continue;
        }
        if orphaned(pid) && launched_by_multara(pid) {
            kill_group(pid);
            killed.insert(pid);
        }
    }
    for pid in orphan_runtime_pids() {
        if killed.contains(&pid) || pid == std::process::id() {
            continue;
        }
        if launched_by_multara(pid) {
            kill_group(pid);
            killed.insert(pid);
        }
    }
    if !killed.is_empty() {
        crate::diag::write(&format!("REAP leftover runtime groups {}", killed.len()));
    }
    let _ = fs::write(data_dir.join(REGISTRY_FILE), "");
}

fn read_registry(path: &Path) -> Vec<u32> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

fn orphan_runtime_pids() -> Vec<u32> {
    let Ok(output) = Command::new("ps")
        .args(["-axww", "-o", "pid=,ppid=,command="])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(parse_ps_line)
        .filter(|(_, ppid, command)| *ppid == 1 && is_runtime_command(command))
        .map(|(pid, _, _)| pid)
        .collect()
}

fn parse_ps_line(line: &str) -> Option<(u32, u32, &str)> {
    let line = line.trim();
    let mut parts = line.split_whitespace();
    let pid = parts.next()?.parse().ok()?;
    let ppid = parts.next()?.parse().ok()?;
    let command = line
        .find(parts.next()?)
        .map(|index| &line[index..])
        .unwrap_or("");
    Some((pid, ppid, command))
}

/// Cursor 编辑器常驻的 worker，用编辑器自己给的凭据和数据目录。
pub(crate) fn is_cursor_editor_worker(command: &str) -> bool {
    command.contains("anysphere.cursor-agent-worker")
}

fn is_runtime_command(command: &str) -> bool {
    if is_cursor_editor_worker(command) {
        return false;
    }
    command.contains("/.local/bin/cursor-agent")
        || command.contains("/cursor-agent ")
        || command.ends_with("/cursor-agent")
        || command.ends_with("cursor-agent")
}

fn launched_by_multara(pid: u32) -> bool {
    let Ok(output) = Command::new("ps")
        .args(["eww", "-p", &pid.to_string(), "-o", "command="])
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.contains("MULTARA_SESSION_ID=") || text.contains("MULTARA_RUN_ID=")
}

fn orphaned(pid: u32) -> bool {
    let Ok(output) = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "ppid="])
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .is_ok_and(|ppid| ppid == 1)
}

fn kill_group(pid: u32) {
    #[cfg(unix)]
    {
        let group = format!("-{pid}");
        let killed = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !killed {
            let _ = Command::new("kill")
                .args(["-KILL", &group])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::{is_runtime_command, parse_ps_line};

    #[test]
    fn cursor_worker_is_not_treated_as_a_multara_runtime() {
        assert!(is_runtime_command(
            "/Users/tomiaa/.local/bin/cursor-agent acp"
        ));
        assert!(!is_runtime_command(
            "/Users/tomiaa/Library/Application Support/Cursor/User/globalStorage/anysphere.cursor-agent-worker/agent-cli/.local/bin/cursor-agent"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn kill_group_stops_a_detached_child_and_its_grandchild() {
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 30 & wait"])
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(100));
        super::kill_group(pid);
        let status = child.wait().unwrap();
        assert!(!status.success());
        let still = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&still.stdout).trim().is_empty());
    }

    #[test]
    fn ps_line_keeps_command_paths_with_spaces() {
        let (pid, ppid, command) = parse_ps_line(
            " 45182     1 /Users/tomiaa/Library/Application Support/Cursor/cursor-agent",
        )
        .unwrap();
        assert_eq!(pid, 45182);
        assert_eq!(ppid, 1);
        assert!(command.contains("Application Support"));
    }
}

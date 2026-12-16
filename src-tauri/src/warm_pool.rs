//! 会话级热进程：同一聊天的 Claude / CodeBuddy 跑完一轮不退出，下一条消息直接写 stdin。
//! 对齐 multica 的 warm session pool：指纹不变就复用，变了或出错、停止、空闲超时就关掉。
//! 每轮会变的运行 id / 控制通道不进进程环境，写在覆盖文件里，CLI 每次启动时读。

use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const TASK_ENV_FILE: &str = "MULTARA_TASK_ENV_FILE";
pub const PREV_BASH_ENV: &str = "MULTARA_WARM_PREV_BASH_ENV";

pub const VOLATILE_KEYS: &[&str] = &[
    "MULTARA_RUN_ID",
    "MULTARA_TASK_ID",
    "MULTARA_NODE_RUN_ID",
    "MULTARA_CTL",
];

const DEFAULT_IDLE_SECS: u64 = 15 * 60;
const DEFAULT_MAX_IDLE: usize = 8;

pub fn enabled() -> bool {
    match std::env::var("MULTARA_WARM_POOL") {
        Ok(value) => {
            let value = value.trim().to_ascii_lowercase();
            !matches!(value.as_str(), "0" | "false" | "off" | "no")
        }
        Err(_) => true,
    }
}

pub fn idle_ttl() -> std::time::Duration {
    std::env::var("MULTARA_WARM_POOL_IDLE_TTL")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map(std::time::Duration::from_secs)
        .unwrap_or_else(|| std::time::Duration::from_secs(DEFAULT_IDLE_SECS))
}

pub fn max_idle() -> usize {
    std::env::var("MULTARA_WARM_POOL_MAX_IDLE")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|count| *count > 0)
        .unwrap_or(DEFAULT_MAX_IDLE)
}

/// Claude / CodeBuddy 留着 stream-json 的 stdin。Codex 留着 app-server。
/// 这两类跟着 `MULTARA_WARM_POOL` 开关走。
/// Cursor 的 `acp` 不看这个开关：关掉池也继续留着进程，不退回 `-p`。
/// 自定义命令的启动参数不稳定，不进池。
pub fn eligible(provider: &str, builtin_launch: bool) -> bool {
    builtin_launch
        && (provider == "cursor"
            || (enabled() && matches!(provider, "claude" | "codebuddy" | "codex")))
}

pub fn session_key(provider: &str, session_id: &str, agent_id: &str) -> String {
    format!("{provider}\u{1f}{session_id}\u{1f}{agent_id}")
}

pub struct FingerprintInput<'a> {
    pub provider: &'a str,
    pub program: &'a str,
    pub args: &'a [String],
    pub cwd: &'a str,
    pub model: &'a str,
    pub mode: &'a str,
    pub mcp_path: Option<&'a str>,
}

/// `--resume` 只在冷启动时出现，同一条会话后面几轮不该因为它换进程。
fn hash_field(hasher: &mut Sha256, tag: &str, value: &str) {
    hasher.update(tag.as_bytes());
    hasher.update([0]);
    hasher.update(value.as_bytes());
    hasher.update([0]);
}

pub fn fingerprint(input: &FingerprintInput<'_>) -> String {
    let mut hasher = Sha256::new();
    hash_field(&mut hasher, "provider", input.provider);
    hash_field(&mut hasher, "program", input.program);
    hash_field(&mut hasher, "cwd", input.cwd);
    hash_field(&mut hasher, "model", input.model);
    hash_field(&mut hasher, "mode", input.mode);
    hasher.update(b"args\0");
    for arg in args_without_resume(input.args) {
        hasher.update(arg.as_bytes());
        hasher.update([0]);
    }
    hasher.update([1]);
    let mcp = input
        .mcp_path
        .and_then(|path| fs::read(path).ok())
        .map(|bytes| {
            let digest = Sha256::digest(&bytes);
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        })
        .unwrap_or_default();
    hash_field(&mut hasher, "mcp", &mcp);
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn args_without_resume(args: &[String]) -> Vec<&String> {
    let mut out = Vec::with_capacity(args.len());
    let mut skip = false;
    for arg in args {
        if skip {
            skip = false;
            continue;
        }
        if arg == "--resume" || arg == "--session" {
            skip = true;
            continue;
        }
        out.push(arg);
    }
    out
}

pub struct TaskOverlay {
    dir: PathBuf,
    json_path: PathBuf,
    shell_path: PathBuf,
}

impl TaskOverlay {
    pub fn create() -> io::Result<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("multara-warm-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let overlay = Self {
            json_path: dir.join("task-env.json"),
            shell_path: dir.join("task-env.sh"),
            dir,
        };
        overlay.clear()?;
        Ok(overlay)
    }

    pub fn json_path(&self) -> &Path {
        &self.json_path
    }

    pub fn shell_path(&self) -> &Path {
        &self.shell_path
    }

    pub fn write(&self, env: &[(String, String)]) -> io::Result<()> {
        let mut filtered = HashMap::new();
        for (key, value) in env {
            if VOLATILE_KEYS.contains(&key.as_str()) && !value.is_empty() {
                filtered.insert(key.clone(), value.clone());
            }
        }
        self.store(&TaskEnvFile {
            active: true,
            env: filtered,
        })
    }

    pub fn clear(&self) -> io::Result<()> {
        self.store(&TaskEnvFile {
            active: false,
            env: HashMap::new(),
        })
    }

    pub fn remove(self) {
        let _ = self.clear();
        let _ = fs::remove_dir_all(&self.dir);
    }

    fn store(&self, file: &TaskEnvFile) -> io::Result<()> {
        let json = serde_json::to_vec(file)
            .map_err(|error| io::Error::new(io::ErrorKind::Other, error))?;
        write_private(&self.json_path, &json)?;
        write_private(self.shell_path.as_path(), shell_script(file).as_bytes())
    }
}

fn shell_script(file: &TaskEnvFile) -> String {
    let mut script =
        String::from("unset MULTARA_RUN_ID MULTARA_TASK_ID MULTARA_NODE_RUN_ID MULTARA_CTL\n");
    if file.active {
        let mut keys: Vec<_> = file.env.keys().collect();
        keys.sort();
        for key in keys {
            if !VOLATILE_KEYS.contains(&key.as_str()) {
                continue;
            }
            let value = shell_single_quote(file.env.get(key).map(String::as_str).unwrap_or(""));
            script.push_str(&format!("export {key}={value}\n"));
        }
    }
    script.push_str(
        "if [ -n \"$MULTARA_WARM_PREV_BASH_ENV\" ] && [ -f \"$MULTARA_WARM_PREV_BASH_ENV\" ]; then\n  . \"$MULTARA_WARM_PREV_BASH_ENV\"\nfi\n",
    );
    script
}

fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut options = fs::OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
    }
    fs::rename(&tmp, path)
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct TaskEnvFile {
    active: bool,
    #[serde(default)]
    env: HashMap<String, String>,
}

/// CLI 进程进来时读覆盖文件。文件没有、或已经清空时，把会变的那几项清掉。
pub fn apply_task_env_overlay() {
    let Ok(path) = std::env::var(TASK_ENV_FILE) else {
        return;
    };
    if path.trim().is_empty() {
        return;
    }
    for key in VOLATILE_KEYS {
        std::env::remove_var(key);
    }
    let Ok(bytes) = fs::read(path.trim()) else {
        return;
    };
    let Ok(file) = serde_json::from_slice::<TaskEnvFile>(&bytes) else {
        return;
    };
    if !file.active {
        return;
    }
    for (key, value) in file.env {
        if VOLATILE_KEYS.contains(&key.as_str()) {
            std::env::set_var(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_flag_does_not_change_fingerprint() {
        let base = vec!["-p".into(), "--output-format".into(), "stream-json".into()];
        let mut resumed = base.clone();
        resumed.push("--resume".into());
        resumed.push("chat-1".into());
        let left = fingerprint(&FingerprintInput {
            provider: "claude",
            program: "/usr/local/bin/claude",
            args: &base,
            cwd: "/work",
            model: "opus",
            mode: "auto",
            mcp_path: None,
        });
        let right = fingerprint(&FingerprintInput {
            provider: "claude",
            program: "/usr/local/bin/claude",
            args: &resumed,
            cwd: "/work",
            model: "opus",
            mode: "auto",
            mcp_path: None,
        });
        assert_eq!(left, right);
    }

    #[test]
    fn model_or_cwd_change_breaks_fingerprint() {
        let args = vec!["-p".into()];
        let left = fingerprint(&FingerprintInput {
            provider: "claude",
            program: "claude",
            args: &args,
            cwd: "/a",
            model: "opus",
            mode: "auto",
            mcp_path: None,
        });
        let other_model = fingerprint(&FingerprintInput {
            provider: "claude",
            program: "claude",
            args: &args,
            cwd: "/a",
            model: "sonnet",
            mode: "auto",
            mcp_path: None,
        });
        let other_cwd = fingerprint(&FingerprintInput {
            provider: "claude",
            program: "claude",
            args: &args,
            cwd: "/b",
            model: "opus",
            mode: "auto",
            mcp_path: None,
        });
        assert_ne!(left, other_model);
        assert_ne!(left, other_cwd);
    }

    #[test]
    fn overlay_roundtrip_and_clear() {
        let overlay = TaskOverlay::create().unwrap();
        overlay
            .write(&[
                ("MULTARA_RUN_ID".into(), "run-1".into()),
                ("MULTARA_CTL".into(), "http://127.0.0.1:9/token".into()),
                ("PATH".into(), "/should-not-stick".into()),
            ])
            .unwrap();
        let file: TaskEnvFile =
            serde_json::from_slice(&fs::read(overlay.json_path()).unwrap()).unwrap();
        assert!(file.active);
        assert_eq!(
            file.env.get("MULTARA_RUN_ID").map(String::as_str),
            Some("run-1")
        );
        assert!(!file.env.contains_key("PATH"));
        let shell = fs::read_to_string(overlay.shell_path()).unwrap();
        assert!(shell.contains("export MULTARA_RUN_ID='run-1'"));
        assert!(!shell.contains("/should-not-stick"));
        overlay.clear().unwrap();
        let cleared: TaskEnvFile =
            serde_json::from_slice(&fs::read(overlay.json_path()).unwrap()).unwrap();
        assert!(!cleared.active);
        assert!(cleared.env.is_empty());
        overlay.remove();
    }

    #[test]
    fn quoting_keeps_single_quotes_inside_shell_exports() {
        let overlay = TaskOverlay::create().unwrap();
        overlay
            .write(&[("MULTARA_CTL".into(), "it's".into())])
            .unwrap();
        let shell = fs::read_to_string(overlay.shell_path()).unwrap();
        assert!(shell.contains("export MULTARA_CTL='it'\\''s'"));
        overlay.remove();
    }
}

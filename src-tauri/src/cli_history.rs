//! Keep native CLI histories out of Multara and vice versa. Never redirect HOME:
//! shells, git, SDKs and credential helpers must keep their normal environment.
use std::{
    collections::HashSet,
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::{AppHandle, Manager};

pub fn ephemeral(provider: &str) -> bool {
    matches!(provider, "codex" | "claude" | "pi" | "omp")
}

pub fn storage_key(runtime: &str) -> String {
    if profile(runtime).is_some() || runtime == "opencode" || runtime.starts_with("custom:") {
        format!("private-v1:{runtime}")
    } else {
        runtime.into()
    }
}

pub fn root(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|path| path.join("cli-history"))
        .map_err(|e| e.to_string())
}

fn native_cursor_cli_config() -> Option<PathBuf> {
    env_path("CURSOR_CONFIG_DIR")
        .or_else(|| env_path("XDG_CONFIG_HOME").map(|base| base.join("cursor")))
        .or_else(|| {
            env_path("HOME")
                .or_else(|| env_path("USERPROFILE"))
                .map(|home| home.join(".cursor"))
        })
        .map(|dir| dir.join("cli-config.json"))
}

fn cursor_cli_config_paths(app: &AppHandle) -> Result<Vec<PathBuf>, String> {
    let mut paths = vec![root(app)?.join(".cursor").join("cli-config.json")];
    if let Some(native) = native_cursor_cli_config() {
        paths.push(native);
    }
    Ok(paths)
}

fn resolved_config_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn read_http1_flag(path: &Path) -> Result<Option<bool>, String> {
    if !path.try_exists().map_err(|error| error.to_string())? {
        return Ok(None);
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Some(
        value
            .get("network")
            .and_then(|network| network.get("useHttp1ForAgent"))
            .and_then(|flag| flag.as_bool())
            .unwrap_or(false),
    ))
}

fn write_http1_flag(path: &Path, enabled: bool) -> Result<(), String> {
    let dest = resolved_config_path(path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut value = if dest.try_exists().map_err(|error| error.to_string())? {
        let text = fs::read_to_string(&dest).map_err(|error| error.to_string())?;
        serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({ "version": 1 }))
    } else {
        serde_json::json!({ "version": 1 })
    };
    if !value.is_object() {
        value = serde_json::json!({ "version": 1 });
    }
    let object = value.as_object_mut().expect("object");
    let network = object
        .entry("network")
        .or_insert_with(|| serde_json::json!({}));
    if !network.is_object() {
        *network = serde_json::json!({});
    }
    network
        .as_object_mut()
        .expect("network object")
        .insert("useHttp1ForAgent".into(), serde_json::Value::Bool(enabled));
    let body = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    fs::write(&dest, format!("{body}\n")).map_err(|error| error.to_string())
}

pub fn read_cursor_http1_for_agent(app: &AppHandle) -> Result<bool, String> {
    // 下次启动会把私有副本重新链接回原生配置，所以原生配置优先。
    for path in cursor_cli_config_paths(app)?.iter().rev() {
        if let Some(enabled) = read_http1_flag(path)? {
            return Ok(enabled);
        }
    }
    Ok(false)
}

pub fn write_cursor_http1_for_agent(app: &AppHandle, enabled: bool) -> Result<bool, String> {
    let paths = cursor_cli_config_paths(app)?;
    let mut written = HashSet::new();
    for (index, path) in paths.iter().enumerate() {
        let exists = path.try_exists().map_err(|error| error.to_string())?;
        if index > 0 && !exists {
            continue;
        }
        let dest = resolved_config_path(path);
        if !written.insert(dest) {
            continue;
        }
        write_http1_flag(path, enabled)?;
    }
    Ok(enabled)
}

// Only link known login/settings files. Never import projects, databases, logs
// or chats, and never recursively copy a user's configuration directory.
fn profile(provider: &str) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    Some(match provider {
        "cursor" => (
            "CURSOR_CONFIG_DIR",
            ".cursor",
            &["cli-config.json", "mcp.json", "rules"],
        ),
        "qwen" => (
            "QWEN_HOME",
            ".qwen",
            &["settings.json", "oauth_creds.json", ".env", "QWEN.md"],
        ),
        "copilot" => (
            "COPILOT_HOME",
            ".copilot",
            &["config.json", "mcp-config.json"],
        ),
        "gemini" => (
            "GEMINI_CLI_HOME",
            ".gemini",
            &[
                "settings.json",
                "oauth_creds.json",
                "google_accounts.json",
                ".env",
                "GEMINI.md",
            ],
        ),
        _ => return None,
    })
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn configure(app: &AppHandle, provider: &str, cmd: &mut Command) -> Result<(), String> {
    if profile(provider).is_none() && provider != "opencode" {
        return Ok(());
    }
    let home = env_path("HOME")
        .or_else(|| env_path("USERPROFILE"))
        .ok_or_else(|| tr!("找不到用户主目录"))?;
    setup(&root(app)?, &home, provider, cmd, env_path).map_err(|e| format!("{provider}: {e}"))
}

fn setup(
    root: &Path,
    home: &Path,
    provider: &str,
    cmd: &mut Command,
    lookup: impl Fn(&str) -> Option<PathBuf>,
) -> io::Result<()> {
    if provider == "opencode" {
        fs::create_dir_all(root)?;
        cmd.env("OPENCODE_DB", root.join("opencode.db"));
        return Ok(());
    }
    let Some((key, folder, files)) = profile(provider) else {
        return Ok(());
    };
    let mut source = lookup(key)
        .or_else(|| {
            if provider == "cursor" {
                lookup("XDG_CONFIG_HOME").map(|base| base.join("cursor"))
            } else {
                None
            }
        })
        .unwrap_or_else(|| home.join(folder));
    if provider == "gemini" {
        source = lookup(key).unwrap_or_else(|| home.to_owned()).join(folder);
    }
    let target = root.join(folder);
    fs::create_dir_all(&target)?;
    if source.canonicalize().ok().as_ref() == Some(&target.canonicalize()?) {
        return Err(io::Error::other(
            "CLI history directory overlaps the native profile",
        ));
    }
    for file in files {
        let from = source.join(file);
        let to = target.join(file);
        let marker = target.join(format!(".multara-linked-{file}"));
        if !from.try_exists()? {
            // Windows hard links can survive a logout that unlinks the original.
            if marker.try_exists()? {
                if let Err(error) = fs::remove_file(&to) {
                    if error.kind() != io::ErrorKind::NotFound {
                        return Err(error);
                    }
                }
            }
            continue;
        }
        if !from.is_file() {
            continue;
        }
        if fs::read_link(&to).ok().as_deref() == Some(from.as_path()) {
            continue;
        }
        let stage = tempfile::tempdir_in(&target)?;
        let link = stage.path().join(file);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&from, &link)?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&from, &link)
            .or_else(|_| fs::hard_link(&from, &link))?;
        fs::write(marker, b"")?;
        fs::rename(link, to)?;
    }
    cmd.env(key, if provider == "gemini" { root } else { &target });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_profiles_only_share_selected_files() {
        for name in ["cursor", "qwen", "gemini", "copilot"] {
            let temp = tempfile::tempdir().unwrap();
            let home = temp.path();
            let root = home.join("private");
            let (key, folder, files) = profile(name).unwrap();
            let source = home.join(folder);
            fs::create_dir_all(source.join("chats")).unwrap();
            fs::write(source.join(files[0]), "settings").unwrap();
            fs::write(source.join("chats/native"), "old").unwrap();
            let mut cmd = Command::new("unused");
            for _ in 0..2 {
                setup(&root, home, name, &mut cmd, |_| None).unwrap();
            }
            assert!(cmd.get_envs().any(|(k, v)| k == key && v.is_some()));
            assert_eq!(
                fs::read_to_string(root.join(folder).join(files[0])).unwrap(),
                "settings"
            );
            assert!(!root.join(folder).join("chats").exists());
            fs::remove_file(source.join(files[0])).unwrap();
            setup(&root, home, name, &mut cmd, |_| None).unwrap();
            assert!(!root.join(folder).join(files[0]).exists());
            assert_ne!(storage_key(name), name);
        }
    }

    #[test]
    fn cursor_http1_flag_round_trips_without_dropping_other_fields() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cli-config.json");
        fs::write(
            &path,
            "{\n  \"version\": 1,\n  \"network\": { \"useHttp1ForAgent\": false },\n  \"approvalMode\": \"allowlist\"\n}\n",
        )
        .unwrap();
        write_http1_flag(&path, true).unwrap();
        assert_eq!(read_http1_flag(&path).unwrap(), Some(true));
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["approvalMode"], "allowlist");
        write_http1_flag(&path, false).unwrap();
        assert_eq!(read_http1_flag(&path).unwrap(), Some(false));
    }
}

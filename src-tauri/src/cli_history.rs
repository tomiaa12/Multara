//! Keep native CLI histories out of Multara and vice versa. Never redirect HOME:
//! shells, git, SDKs and credential helpers must keep their normal environment.
use std::{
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
}

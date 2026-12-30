//! 「在终端登录」用的命令行；以及检测外部是否还开着这个 CLI。

/// 外部（终端、IDE）是否还有这个 CLI 的进程。已打开的会话不会换号，还可能把原账号写回去。
pub fn process_running(command: &str) -> bool {
    if command.is_empty() || command.contains(['/', '\\']) {
        return false;
    }
    #[cfg(unix)]
    {
        let Ok(found) = std::process::Command::new("pgrep")
            .args(["-x", command])
            .output()
        else {
            return false;
        };
        if !found.status.success() {
            return false;
        }
        let pids = String::from_utf8_lossy(&found.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(",");
        match std::process::Command::new("ps")
            .args(["-ww", "-o", "command=", "-p", &pids])
            .output()
        {
            Ok(listed) => any_shared_login(&String::from_utf8_lossy(&listed.stdout)),
            Err(_) => true,
        }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[cfg(any(unix, test))]
fn any_shared_login(commands: &str) -> bool {
    commands
        .lines()
        .any(|line| !line.trim().is_empty() && !crate::runtime_procs::is_cursor_editor_worker(line))
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// 内嵌终端里输入的一行登录命令。Unix 是 POSIX shell，Windows 默认是 PowerShell（要 `&` 调用带引号的路径）。
pub fn command_line(program: &str, args: &[&str]) -> String {
    let parts = std::iter::once(program)
        .chain(args.iter().copied())
        .map(shell_quote)
        .collect::<Vec<_>>()
        .join(" ");
    if cfg!(windows) {
        format!("& {parts}")
    } else {
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_single_quotes() {
        assert_eq!(shell_quote("a'b"), r"'a'\''b'");
    }

    #[test]
    fn command_line_quotes_path_and_args() {
        let line = command_line("/Applications/My Tools/codex", &["login"]);
        assert!(line.ends_with("'/Applications/My Tools/codex' 'login'"));
    }

    #[test]
    fn cursor_editor_workers_are_not_running_elsewhere() {
        let worker = "/Users/me/Library/Application Support/Cursor/User/globalStorage/anysphere.cursor-agent-worker/agent-cli/.local/bin/cursor-agent worker start";
        assert!(!any_shared_login(&format!("{worker}\n{worker}\n")));
        assert!(any_shared_login(&format!(
            "{worker}\n/Users/me/.local/bin/cursor-agent\n"
        )));
        assert!(!any_shared_login(""));
    }

    #[test]
    fn paths_are_not_process_names() {
        assert!(!process_running("/usr/bin/codex"));
        assert!(!process_running(""));
    }
}

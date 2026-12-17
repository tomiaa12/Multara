//! 系统选择器：一次多选文件或文件夹（macOS 原生支持混选；其他平台退化为多选文件）。
//!
//! 面板从调用方给的工作区打开，没有工作区时从用户主目录打开，避免沿用上一次
//! 停在桌面、下载或照片图库的位置，一打开就再要一遍那些权限。

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedPath {
    pub path: String,
    pub is_directory: bool,
}

fn classify(path: PathBuf) -> Option<PickedPath> {
    let meta = std::fs::metadata(&path).ok()?;
    Some(PickedPath {
        path: path.to_string_lossy().into_owned(),
        is_directory: meta.is_dir(),
    })
}

fn classify_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PickedPath> {
    paths.into_iter().filter_map(classify).collect()
}

/// 调用方给了目录就用它；给的是文件则用其父目录。空字符串和无效路径都跳过。
fn existing_directory(raw: Option<&str>) -> Option<PathBuf> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if path.is_dir() {
        return Some(path);
    }
    path.parent()
        .filter(|parent| parent.is_dir())
        .map(Path::to_path_buf)
}

#[cfg(target_os = "macos")]
fn pick_start(requested: Option<&str>) -> (Option<PathBuf>, bool) {
    if let Some(path) = existing_directory(requested) {
        return (Some(path), true);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    (home.filter(|path| path.is_dir()), false)
}

#[cfg(target_os = "macos")]
fn pick_macos(requested: Option<&str>) -> Result<Vec<PickedPath>, String> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::{NSString, NSURL};

    let mtm = MainThreadMarker::new().ok_or_else(|| tr!("文件选择器必须在主线程运行"))?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(true);
    panel.setCanCreateDirectories(false);
    panel.setResolvesAliases(true);
    let (start, from_workspace) = pick_start(requested);
    let start_url = start.as_ref().map(|path| {
        let text = path.to_string_lossy();
        NSURL::fileURLWithPath(&NSString::from_str(&text))
    });
    if let Some(url) = start_url.as_ref() {
        panel.setDirectoryURL(Some(url));
    }
    let message = from_workspace.then(|| {
        NSString::from_str(&tr!(
            "从当前工作区开始。点侧栏里的桌面、下载或照片时，系统会再询问一次权限。"
        ))
    });
    if let Some(message) = message.as_ref() {
        panel.setMessage(Some(message));
    }
    let response = panel.runModal();
    if response != NSModalResponseOK {
        return Ok(Vec::new());
    }
    let urls = panel.URLs();
    let mut paths = Vec::new();
    for url in urls {
        let Some(ns_path) = url.path() else {
            continue;
        };
        paths.push(PathBuf::from(ns_path.to_string()));
    }
    Ok(classify_paths(paths))
}

#[cfg(not(target_os = "macos"))]
fn pick_other(app: &AppHandle, requested: Option<&str>) -> Result<Vec<PickedPath>, String> {
    use tauri_plugin_dialog::DialogExt;
    // Windows / Linux 系统对话框无法在同一窗口混选文件与文件夹，退化为多选文件。
    let mut picker = app.dialog().file();
    if let Some(path) = existing_directory(requested) {
        picker = picker.set_directory(path);
    }
    let selected = picker.blocking_pick_files().unwrap_or_default();
    Ok(classify_paths(
        selected
            .into_iter()
            .filter_map(|path| path.into_path().ok()),
    ))
}

fn pick_blocking(app: AppHandle, directory: Option<String>) -> Result<Vec<PickedPath>, String> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = std::sync::mpsc::sync_channel(0);
        app.run_on_main_thread(move || {
            let _ = tx.send(pick_macos(directory.as_deref()));
        })
        .map_err(|error| error.to_string())?;
        rx.recv().map_err(|error| error.to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        pick_other(&app, directory.as_deref())
    }
}

#[tauri::command]
pub async fn select_files_or_folders(
    app: AppHandle,
    directory: Option<String>,
) -> Result<Vec<PickedPath>, String> {
    tauri::async_runtime::spawn_blocking(move || pick_blocking(app, directory))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::existing_directory;

    #[test]
    fn blank_directory_is_skipped() {
        assert!(existing_directory(None).is_none());
        assert!(existing_directory(Some("  ")).is_none());
        assert!(existing_directory(Some("/no/such/multara-pick-dir")).is_none());
    }

    #[test]
    fn file_path_uses_its_parent() {
        let file = std::env::temp_dir().join(format!("multara-pick-{}", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let found = existing_directory(file.to_str()).unwrap();
        assert_eq!(found, file.parent().unwrap());
        let _ = std::fs::remove_file(file);
    }
}

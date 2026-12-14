//! 开发目录一变就让贡献快照失效。已安装目录不监听。

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

static WATCHERS: Mutex<Vec<(PathBuf, RecommendedWatcher)>> = Mutex::new(Vec::new());

pub fn watch(dir: &Path) {
    let Ok(dir) = dir.canonicalize() else {
        return;
    };
    let Ok(mut guard) = WATCHERS.lock() else {
        return;
    };
    if guard.iter().any(|(existing, _)| existing == &dir) {
        return;
    }
    let mut last = Instant::now() - Duration::from_secs(2);
    let Ok(mut watcher) =
        notify::recommended_watcher(move |result: Result<notify::Event, notify::Error>| {
            let Ok(event) = result else {
                return;
            };
            if !matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
            ) {
                return;
            }
            if last.elapsed() < Duration::from_millis(200) {
                return;
            }
            last = Instant::now();
            super::invalidate();
        })
    else {
        return;
    };
    if watcher.watch(&dir, RecursiveMode::Recursive).is_err() {
        return;
    }
    guard.push((dir, watcher));
}

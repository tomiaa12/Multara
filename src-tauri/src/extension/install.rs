//! 从 GitHub、URL、zip 或本地目录安装。先放进暂存目录，确认后再切到只读安装目录。

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    process::Stdio,
};

use rusqlite::Connection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::store::State;
use super::{manifest, store, Loaded};

const MAX_ARCHIVE_BYTES: u64 = 80 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_FILES: usize = 4_000;

#[derive(Clone, Debug)]
pub(crate) enum Source {
    Github {
        owner: String,
        repo: String,
        git_ref: Option<String>,
    },
    Url(String),
    Local(PathBuf),
}

pub(crate) fn parse_source(input: &str) -> Result<Source, String> {
    let input = input.trim();
    if let Some(rest) = input.strip_prefix("github:") {
        let (spec, git_ref) = rest
            .rsplit_once('@')
            .map(|(spec, git_ref)| (spec, Some(git_ref.to_string())))
            .unwrap_or((rest, None));
        let (owner, repo) = spec
            .split_once('/')
            .filter(|(owner, repo)| !owner.is_empty() && !repo.is_empty() && !repo.contains('/'))
            .ok_or_else(|| tr!("GitHub 地址应为 github:owner/repo 或 github:owner/repo@tag"))?;
        return Ok(Source::Github {
            owner: owner.to_string(),
            repo: repo.to_string(),
            git_ref,
        });
    }
    if let Ok(url) = url::Url::parse(input) {
        if matches!(url.scheme(), "http" | "https") {
            if let Some(source) = github_web(&url) {
                return Ok(source);
            }
            return Ok(Source::Url(input.to_string()));
        }
    }
    let path = PathBuf::from(input);
    if path.exists() {
        return Ok(Source::Local(path));
    }
    Err(tr!("无法识别的安装来源：{input}", input = input))
}

fn github_web(url: &url::Url) -> Option<Source> {
    if url.domain() != Some("github.com") {
        return None;
    }
    let mut parts = url.path().trim_matches('/').split('/');
    let owner = parts.next()?.to_string();
    let repo = parts.next()?.trim_end_matches(".git").to_string();
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    let kind = parts.next();
    let git_ref = match kind {
        Some("tree" | "releases" | "archive") => parts.next().map(str::to_string),
        _ => None,
    };
    Some(Source::Github {
        owner,
        repo,
        git_ref,
    })
}

fn staging_root() -> Result<PathBuf, String> {
    let root = super::root().ok_or_else(|| tr!("找不到用户目录"))?;
    let dir = root.join("extension-staging");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

/// 下载并校验，返回确认卡需要的摘要。还没有写入已安装目录。
pub fn preview(input: &str) -> Result<Value, String> {
    let source = parse_source(input)?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = staging_root()?.join(&id);
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let meta = match materialize(&source, &dir) {
        Ok(meta) => meta,
        Err(error) => {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
    };
    let root = hoist(&dir);
    let manifest = match manifest::read(&root) {
        Ok(manifest) => manifest,
        Err(error) => {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
    };
    let problems = manifest::validate(&manifest, &root);
    let sha = hash_tree(&root).unwrap_or_default();
    let _ = fs::write(
        dir.join(".meta.json"),
        json!({
            "root": root,
            "sourceUrl": meta.source_url,
            "ref": meta.git_ref,
            "resolvedCommit": meta.commit,
            "pinned": meta.pinned,
            "sha256": sha,
        })
        .to_string(),
    );
    Ok(json!({
        "stagingId": id,
        "id": manifest.id,
        "version": manifest.version,
        "name": if manifest.name.is_empty() { manifest.id.clone() } else { manifest.name.clone() },
        "summary": manifest.summary(),
        "permissions": manifest.permissions,
        "problems": problems,
        "runsProcesses": manifest.runs_processes(),
        "pinned": meta.pinned,
        "sha256": sha,
        "sourceUrl": meta.source_url,
        "ref": meta.git_ref,
    }))
}

struct Fetched {
    source_url: Option<String>,
    git_ref: Option<String>,
    commit: Option<String>,
    pinned: bool,
}

fn materialize(source: &Source, dest: &Path) -> Result<Fetched, String> {
    match source {
        Source::Local(path) if path.is_dir() => {
            copy_tree(path, &dest.join("pkg"))?;
            Ok(Fetched {
                source_url: None,
                git_ref: None,
                commit: None,
                pinned: true,
            })
        }
        Source::Local(path) => {
            unpack(path, &dest.join("pkg"))?;
            Ok(Fetched {
                source_url: None,
                git_ref: None,
                commit: None,
                pinned: true,
            })
        }
        Source::Url(url) => {
            let file = dest.join("download");
            download(url, &file, None)?;
            unpack(&file, &dest.join("pkg"))?;
            Ok(Fetched {
                source_url: Some(url.clone()),
                git_ref: None,
                commit: None,
                pinned: true,
            })
        }
        Source::Github {
            owner,
            repo,
            git_ref,
        } => fetch_github(owner, repo, git_ref.as_deref(), dest),
    }
}

fn fetch_github(
    owner: &str,
    repo: &str,
    git_ref: Option<&str>,
    dest: &Path,
) -> Result<Fetched, String> {
    let token = github_token();
    if let Some(git_ref) = git_ref {
        if let Some(asset) = release_asset(owner, repo, git_ref, token.as_deref()) {
            let file = dest.join("download");
            download(&asset, &file, token.as_deref())?;
            unpack(&file, &dest.join("pkg"))?;
            return Ok(Fetched {
                source_url: Some(format!("https://github.com/{owner}/{repo}")),
                git_ref: Some(git_ref.to_string()),
                commit: github_commit(owner, repo, git_ref, token.as_deref()),
                pinned: true,
            });
        }
        let archive =
            format!("https://github.com/{owner}/{repo}/archive/refs/tags/{git_ref}.tar.gz");
        let file = dest.join("download.tgz");
        if download(&archive, &file, token.as_deref()).is_ok() {
            unpack(&file, &dest.join("pkg"))?;
            return Ok(Fetched {
                source_url: Some(format!("https://github.com/{owner}/{repo}")),
                git_ref: Some(git_ref.to_string()),
                commit: github_commit(owner, repo, git_ref, token.as_deref()),
                pinned: true,
            });
        }
    }
    let branch = git_ref
        .map(str::to_string)
        .or_else(|| default_branch(owner, repo, token.as_deref()))
        .unwrap_or_else(|| "main".into());
    let archive = format!("https://github.com/{owner}/{repo}/archive/refs/heads/{branch}.tar.gz");
    let file = dest.join("download.tgz");
    download(&archive, &file, token.as_deref())?;
    unpack(&file, &dest.join("pkg"))?;
    Ok(Fetched {
        source_url: Some(format!("https://github.com/{owner}/{repo}")),
        git_ref: Some(branch),
        commit: github_commit(owner, repo, git_ref.unwrap_or("HEAD"), token.as_deref()),
        pinned: git_ref.is_some(),
    })
}

fn github_token() -> Option<String> {
    for key in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn github_headers(token: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![("Accept".into(), "application/vnd.github+json".into())];
    if let Some(token) = token {
        headers.push(("Authorization".into(), format!("Bearer {token}")));
    }
    headers
}

fn github_json(url: &str, token: Option<&str>) -> Option<Value> {
    let response =
        crate::http_client::request("GET", url, &github_headers(token), None, 30).ok()?;
    if response.status >= 400 {
        return None;
    }
    serde_json::from_str(&response.body).ok()
}

fn default_branch(owner: &str, repo: &str, token: Option<&str>) -> Option<String> {
    github_json(
        &format!("https://api.github.com/repos/{owner}/{repo}"),
        token,
    )?
    .get("default_branch")?
    .as_str()
    .map(str::to_string)
}

fn github_commit(owner: &str, repo: &str, git_ref: &str, token: Option<&str>) -> Option<String> {
    github_json(
        &format!("https://api.github.com/repos/{owner}/{repo}/commits/{git_ref}"),
        token,
    )?
    .get("sha")?
    .as_str()
    .map(str::to_string)
}

fn release_asset(owner: &str, repo: &str, git_ref: &str, token: Option<&str>) -> Option<String> {
    let value = github_json(
        &format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{git_ref}"),
        token,
    )?;
    let assets = value.get("assets")?.as_array()?;
    assets.iter().find_map(|asset| {
        let name = asset.get("name")?.as_str()?;
        if name.ends_with(".multara-ext.zip") || name.ends_with(".zip") || name.ends_with(".tgz") {
            asset
                .get("browser_download_url")?
                .as_str()
                .map(str::to_string)
        } else {
            None
        }
    })
}

fn download(url: &str, dest: &Path, token: Option<&str>) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|_| tr!("地址无效"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(tr!("只支持 http 和 https 地址"));
    }
    let headers = github_headers(token);
    let header_file = crate::http_client::curl_header_file(&headers)?;
    let mut command = crate::process::command("curl");
    command.args([
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--proto",
        "=http,https",
        "--max-time",
        "120",
        "--max-filesize",
        &MAX_ARCHIVE_BYTES.to_string(),
        "--output",
    ]);
    command.arg(dest);
    command
        .arg("-H")
        .arg(format!("@{}", header_file.path().display()));
    command.arg(url);
    command.stdout(Stdio::null());
    let status = command
        .status()
        .map_err(|error| tr!("下载失败：{error}", error = error))?;
    if !status.success() {
        return Err(tr!("下载失败：{url}", url = url));
    }
    let len = fs::metadata(dest).map(|meta| meta.len()).unwrap_or(0);
    if len == 0 || len > MAX_ARCHIVE_BYTES {
        return Err(tr!("安装包大小不合法"));
    }
    Ok(())
}

fn hoist(staging: &Path) -> PathBuf {
    let pkg = staging.join("pkg");
    if pkg.join(manifest::MANIFEST_FILE).is_file() {
        return pkg;
    }
    let Ok(entries) = fs::read_dir(&pkg) else {
        return pkg;
    };
    let dirs = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect::<Vec<_>>();
    if dirs.len() == 1 && dirs[0].join(manifest::MANIFEST_FILE).is_file() {
        return dirs[0].clone();
    }
    pkg
}

fn unpack(archive: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|error| error.to_string())?;
    let name = archive
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") || is_gzip(archive) {
        return unpack_tar(archive, dest);
    }
    unpack_zip(archive, dest)
}

fn is_gzip(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    io::Read::read_exact(&mut file, &mut magic).is_ok() && magic == [0x1f, 0x8b]
}

fn safe_relative(value: &Path) -> Result<PathBuf, String> {
    if value.as_os_str().is_empty() {
        return Err(tr!("压缩包里有空路径"));
    }
    let mut out = PathBuf::new();
    for component in value.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return Err(tr!("压缩包路径越界：{path}", path = value.display())),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(tr!("压缩包路径越界：{path}", path = value.display()));
    }
    Ok(out)
}

fn unpack_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(archive).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|error| tr!("不是合法的 zip：{error}", error = error))?;
    if zip.len() > MAX_FILES {
        return Err(tr!("文件数量超过上限"));
    }
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
        if entry.size() > MAX_FILE_BYTES {
            return Err(tr!("单个文件超过上限"));
        }
        let name = entry.name().replace('\\', "/");
        let relative = safe_relative(Path::new(&name))?;
        let target = dest.join(&relative);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|error| error.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut out = fs::File::create(&target).map_err(|error| error.to_string())?;
        io::copy(&mut entry, &mut out).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn unpack_tar(archive: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(archive).map_err(|error| error.to_string())?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let mut count = 0usize;
    for entry in tar.entries().map_err(|error| error.to_string())? {
        count += 1;
        if count > MAX_FILES {
            return Err(tr!("文件数量超过上限"));
        }
        let mut entry = entry.map_err(|error| error.to_string())?;
        if entry.size() > MAX_FILE_BYTES {
            return Err(tr!("单个文件超过上限"));
        }
        let path = entry.path().map_err(|error| error.to_string())?;
        let relative = safe_relative(&path)?;
        let target = dest.join(&relative);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&target).map_err(|error| error.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        entry.unpack(&target).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|error| error.to_string())?;
    let mut count = 0usize;
    copy_tree_inner(from, to, &mut count)
}

fn copy_tree_inner(from: &Path, to: &Path, count: &mut usize) -> Result<(), String> {
    for entry in fs::read_dir(from).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        *count += 1;
        if *count > MAX_FILES {
            return Err(tr!("文件数量超过上限"));
        }
        let target = to.join(entry.file_name());
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_symlink() {
            return Err(tr!("扩展里不能包含符号链接"));
        }
        if file_type.is_dir() {
            fs::create_dir_all(&target).map_err(|error| error.to_string())?;
            copy_tree_inner(&entry.path(), &target, count)?;
        } else {
            let len = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            if len > MAX_FILE_BYTES {
                return Err(tr!("单个文件超过上限"));
            }
            fs::copy(entry.path(), &target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn hash_tree(root: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for (relative, path) in files {
        hasher.update(relative.as_bytes());
        hasher.update(fs::read(&path).map_err(|error| error.to_string())?);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((relative, path));
        }
    }
    Ok(())
}

fn staged_meta(staging_id: &str) -> Result<(PathBuf, Value), String> {
    let dir = staging_root()?.join(staging_id);
    let text = fs::read_to_string(dir.join(".meta.json"))
        .map_err(|_| tr!("安装暂存已失效，请重新选择来源"))?;
    let meta: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let root = meta
        .get("root")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| tr!("安装暂存已失效，请重新选择来源"))?;
    Ok((root, meta))
}

/// 用户确认后落盘。权限按清单授予。有校验问题时拒绝。
pub fn commit(db: &Connection, staging_id: &str) -> Result<Loaded, String> {
    let (root, meta) = staged_meta(staging_id)?;
    let manifest = manifest::read(&root)?;
    let problems = manifest::validate(&manifest, &root);
    if !problems.is_empty() {
        return Err(problems
            .into_iter()
            .map(|problem| format!("{}: {}", problem.path, problem.message))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let installed = super::installed_root().ok_or_else(|| tr!("找不到用户目录"))?;
    fs::create_dir_all(&installed).map_err(|error| error.to_string())?;
    let final_dir = installed.join(format!("{}@{}", manifest.id, manifest.version));
    if final_dir.exists() {
        let backup = installed.join(format!(
            ".old-{}-{}",
            manifest.id,
            uuid::Uuid::new_v4().simple()
        ));
        fs::rename(&final_dir, &backup).map_err(|error| error.to_string())?;
    }
    copy_tree(&root, &final_dir)?;
    let previous = store::get(db, &manifest.id)?.filter(|row| row.state == State::Installed);
    let mut row = previous.clone().unwrap_or_else(|| {
        store::new_row(
            &manifest.id,
            &manifest.version,
            State::Installed,
            &final_dir.to_string_lossy(),
        )
    });
    if let Some(previous) = &previous {
        if previous.dir != final_dir.to_string_lossy() {
            row.previous_dir = Some(previous.dir.clone());
            row.previous_version = Some(previous.version.clone());
        }
    }
    row.version = manifest.version.clone();
    row.state = State::Installed;
    row.dir = final_dir.to_string_lossy().to_string();
    row.source_url = meta
        .get("sourceUrl")
        .and_then(Value::as_str)
        .map(str::to_string);
    row.r#ref = meta.get("ref").and_then(Value::as_str).map(str::to_string);
    row.resolved_commit = meta
        .get("resolvedCommit")
        .and_then(Value::as_str)
        .map(str::to_string);
    row.sha256 = meta
        .get("sha256")
        .and_then(Value::as_str)
        .map(str::to_string);
    row.pinned = meta.get("pinned").and_then(Value::as_bool).unwrap_or(true);
    row.granted_permissions = manifest.permissions.clone();
    row.enabled = true;
    store::upsert(db, &row)?;
    let _ = fs::remove_dir_all(staging_root()?.join(staging_id));
    super::after_change(db);
    super::find(db, &manifest.id)
}

pub fn uninstall(db: &Connection, id: &str) -> Result<(), String> {
    let Some(row) = store::get(db, id)? else {
        return Err(tr!("扩展 {id} 不存在", id = id));
    };
    super::host::stop_extension(id);
    super::site::stop(id);
    if row.state == State::Installed {
        let _ = fs::remove_dir_all(&row.dir);
    }
    store::delete(db, id)?;
    super::after_change(db);
    Ok(())
}

pub fn rollback(db: &Connection, id: &str) -> Result<Loaded, String> {
    let Some(row) = store::get(db, id)? else {
        return Err(tr!("扩展 {id} 不存在", id = id));
    };
    let Some(previous) = row.previous_dir.clone() else {
        return Err(tr!("没有可回滚的上一版"));
    };
    if !Path::new(&previous).join(manifest::MANIFEST_FILE).is_file() {
        return Err(tr!("上一版目录已经不在了"));
    }
    let mut next = row;
    next.dir = previous;
    next.version = next.previous_version.clone().unwrap_or(next.version);
    next.previous_dir = None;
    next.previous_version = None;
    store::upsert(db, &next)?;
    super::after_change(db);
    super::find(db, id)
}

/// 已安装扩展复制到开发目录，之后不再跟随上游。同一 id 只保留这一份。
pub fn fork(db: &Connection, id: &str) -> Result<Loaded, String> {
    let loaded = super::find(db, id)?;
    if loaded.row.state != State::Installed {
        return Err(tr!("只有已安装的扩展需要复制"));
    }
    let dev = super::dev_root().ok_or_else(|| tr!("找不到用户目录"))?;
    let dest = dev.join(id);
    if dest.exists() {
        return Err(tr!("开发目录里已经有 {id}", id = id));
    }
    copy_tree(&loaded.dir(), &dest)?;
    if !dest.join(".git").exists() {
        let _ = crate::process::command("git")
            .args(["init"])
            .current_dir(&dest)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let mut row = loaded.row.clone();
    row.state = State::Forked;
    row.dir = dest.to_string_lossy().to_string();
    row.source_url = None;
    store::upsert(db, &row)?;
    super::after_change(db);
    super::watch::watch(&dest);
    super::find(db, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parses_github_and_local() {
        let github = parse_source("github:acme/widgets@v1").unwrap();
        match github {
            Source::Github {
                owner,
                repo,
                git_ref,
            } => {
                assert_eq!(owner, "acme");
                assert_eq!(repo, "widgets");
                assert_eq!(git_ref.as_deref(), Some("v1"));
            }
            _ => panic!("github"),
        }
        let url = parse_source("https://github.com/acme/widgets/tree/sit").unwrap();
        match url {
            Source::Github { git_ref, .. } => assert_eq!(git_ref.as_deref(), Some("sit")),
            _ => panic!("url"),
        }
    }

    #[test]
    fn zip_rejects_parent_segments() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("bad.zip");
        let file = fs::File::create(&archive).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("../x.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        let dest = tmp.path().join("out");
        assert!(unpack_zip(&archive, &dest).is_err());
    }

    #[test]
    fn local_dir_commits_read_only_install() {
        let _guard = super::super::test_support::ENV_LOCK.lock().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("MULTARA_EXTENSIONS_ROOT", tmp.path());
        let src = tmp.path().join("src");
        fs::create_dir_all(src.join("skills/demo")).unwrap();
        fs::write(src.join("skills/demo/SKILL.md"), "# demo\n").unwrap();
        fs::write(
            src.join("multara-extension.json"),
            r#"{"id":"me.demo","version":"0.1.0","contributes":{"skills":["skills/demo"]}}"#,
        )
        .unwrap();
        let preview = preview(src.to_str().unwrap()).unwrap();
        assert_eq!(preview["problems"].as_array().unwrap().len(), 0);
        let db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        let loaded = commit(&db, preview["stagingId"].as_str().unwrap()).unwrap();
        assert_eq!(loaded.row.state, State::Installed);
        assert!(super::super::assert_writable(Path::new(&loaded.row.dir)).is_err());
        std::env::remove_var("MULTARA_EXTENSIONS_ROOT");
    }
}

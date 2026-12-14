//! 导出单个扩展 zip，或导出一份「来源 + 覆盖层」清单。凭据字段换成空字符串。

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use rusqlite::Connection;
use serde_json::{json, Value};

use super::store::State;

fn sensitive(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["token", "password", "secret", "apikey", "api_key"]
        .iter()
        .any(|part| key.contains(part))
}

fn strip_secrets(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, value) in map {
                if sensitive(key) {
                    out.insert(key.clone(), Value::String(String::new()));
                } else {
                    out.insert(key.clone(), strip_secrets(value));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(strip_secrets).collect()),
        other => other.clone(),
    }
}

pub fn export_zip(
    db: &Connection,
    id: &str,
    dest: &Path,
    with_overrides: bool,
) -> Result<PathBuf, String> {
    let loaded = super::find(db, id)?;
    if dest.exists() {
        return Err(tr!("目标已存在：{path}", path = dest.display()));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let file = fs::File::create(dest).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    write_tree(&mut zip, &loaded.dir(), &loaded.dir(), options)?;
    if with_overrides {
        let overrides = super::overrides::list(db, id)?
            .into_iter()
            .map(|item| {
                json!({
                    "kind": item.item_kind,
                    "id": item.item_id,
                    "patch": strip_secrets(&item.patch),
                })
            })
            .collect::<Vec<_>>();
        zip.start_file("overrides.json", options)
            .map_err(|error| error.to_string())?;
        io::Write::write_all(
            &mut zip,
            serde_json::to_string_pretty(&overrides)
                .unwrap_or_default()
                .as_bytes(),
        )
        .map_err(|error| error.to_string())?;
    }
    zip.finish().map_err(|error| error.to_string())?;
    Ok(dest.to_path_buf())
}

fn write_tree(
    zip: &mut zip::ZipWriter<fs::File>,
    root: &Path,
    dir: &Path,
    options: zip::write::SimpleFileOptions,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            write_tree(zip, root, &path, options)?;
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if relative == "overrides.json" {
            continue;
        }
        zip.start_file(&relative, options)
            .map_err(|error| error.to_string())?;
        let bytes = fs::read(&path).map_err(|error| error.to_string())?;
        io::Write::write_all(zip, &bytes).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// 清单：已安装的记来源，开发中的没有来源就旁边放一个 zip。
pub fn export_bundle(db: &Connection, dest_dir: &Path) -> Result<Value, String> {
    fs::create_dir_all(dest_dir).map_err(|error| error.to_string())?;
    let mut items = Vec::new();
    for loaded in super::load_all(db) {
        let overrides = super::overrides::list(db, &loaded.row.id)?
            .into_iter()
            .map(|item| {
                json!({
                    "kind": item.item_kind,
                    "id": item.item_id,
                    "patch": strip_secrets(&item.patch),
                })
            })
            .collect::<Vec<_>>();
        if loaded.row.state == State::Installed {
            if loaded.row.source_url.is_none() {
                let name = format!("{}-{}.multara-ext.zip", loaded.row.id, loaded.row.version);
                export_zip(db, &loaded.row.id, &dest_dir.join(&name), true)?;
                items.push(json!({
                    "id": loaded.row.id,
                    "archive": name,
                    "overrides": overrides,
                }));
            } else {
                items.push(json!({
                    "id": loaded.row.id,
                    "sourceUrl": loaded.row.source_url,
                    "ref": loaded.row.r#ref,
                    "overrides": overrides,
                }));
            }
        } else {
            let name = format!("{}-{}.multara-ext.zip", loaded.row.id, loaded.row.version);
            export_zip(db, &loaded.row.id, &dest_dir.join(&name), false)?;
            items.push(json!({
                "id": loaded.row.id,
                "archive": name,
                "state": loaded.row.state.as_str(),
            }));
        }
    }
    let bundle = json!({ "version": 1, "extensions": items });
    fs::write(
        dest_dir.join("multara-extensions.json"),
        serde_json::to_string_pretty(&bundle).unwrap_or_default(),
    )
    .map_err(|error| error.to_string())?;
    Ok(bundle)
}

pub fn import_bundle(db: &Connection, manifest_path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(manifest_path).map_err(|error| error.to_string())?;
    let bundle: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let dir = manifest_path.parent().unwrap_or(Path::new("."));
    let mut done = Vec::new();
    let mut failed = Vec::new();
    for item in bundle
        .get("extensions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let source = item
            .get("sourceUrl")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                item.get("archive")
                    .and_then(Value::as_str)
                    .map(|name| dir.join(name).to_string_lossy().to_string())
            });
        let Some(source) = source else {
            failed.push(json!({ "id": id, "error": "没有来源" }));
            continue;
        };
        let staged = match super::install::preview(&source) {
            Ok(staged) => staged,
            Err(error) => {
                failed.push(json!({ "id": id, "error": error }));
                continue;
            }
        };
        if staged["problems"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            failed.push(json!({ "id": id, "error": staged["problems"] }));
            continue;
        }
        match super::install::commit(db, staged["stagingId"].as_str().unwrap_or("")) {
            Ok(_) => done.push(id.to_string()),
            Err(error) => failed.push(json!({ "id": id, "error": error })),
        }
    }
    Ok(json!({ "installed": done, "failed": failed }))
}

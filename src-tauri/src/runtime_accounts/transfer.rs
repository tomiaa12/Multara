//! 把已收录的账号导出成一份文件，在另一台电脑导入后，点「切换」即可登录。
//!
//! 文件里是登录凭据本身。应用自己的备份和同步仍然不带账号库，只有用户在账号管理里导出才会写出这份文件。

use std::{fs, io::ErrorKind, path::Path};

use serde::{Deserialize, Serialize};

use super::{
    identity::identify,
    item::{self, Ctx},
    registry,
    store::{self, Account, Store},
    unsupported, AccountStatus, LOCK,
};
use crate::runtime_accounts::{build_status, read_live, status, ACCOUNT_ID_CHARS};

pub const BUNDLE_KIND: &str = "multara.runtime-accounts";
const BUNDLE_VERSION: u32 = 1;
const BUNDLE_WARNING: &str =
    "This file contains login credentials. Anyone with the file can sign in as these accounts.";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountBundle {
    kind: String,
    version: u32,
    runtime_id: String,
    #[serde(default)]
    exported_at: i64,
    #[serde(default)]
    warning: String,
    accounts: Vec<Account>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub status: AccountStatus,
    pub added: u32,
    pub updated: u32,
}

enum Merge {
    Added,
    Updated,
    Unchanged,
}

/// 先把当前登录收进账号库，再把全部已收录账号写到 `path`。
pub fn export_to(
    ctx: &Ctx,
    dir: &Path,
    runtime: &str,
    path: &Path,
) -> Result<AccountStatus, String> {
    let spec = registry::spec(runtime).ok_or_else(|| tr!("这个 CLI 暂不支持账号切换"))?;
    if let Some(reason) = unsupported(ctx, spec) {
        return Err(reason);
    }
    if path.as_os_str().is_empty() {
        return Err(tr!("请选择导出位置"));
    }
    let current = status(ctx, dir, runtime)?;
    if current.accounts.is_empty() {
        return Err(tr!("还没有可导出的账号，请先登录"));
    }
    let saved = store::load(&store::path(dir, runtime))?;
    let bundle = AccountBundle {
        kind: BUNDLE_KIND.to_string(),
        version: BUNDLE_VERSION,
        runtime_id: runtime.to_string(),
        exported_at: chrono::Utc::now().timestamp_millis(),
        warning: BUNDLE_WARNING.to_string(),
        accounts: saved.accounts,
    };
    let bytes = serde_json::to_vec_pretty(&bundle).map_err(|error| error.to_string())?;
    item::write_private(path, &bytes)?;
    Ok(current)
}

/// 合并进这台电脑的账号库，不改当前 CLI 登录。相同身份更新凭据，本地改过的名字保留。
pub fn import_from(
    ctx: &Ctx,
    dir: &Path,
    runtime: &str,
    path: &Path,
) -> Result<ImportOutcome, String> {
    let spec = registry::spec(runtime).ok_or_else(|| tr!("这个 CLI 暂不支持账号切换"))?;
    if let Some(reason) = unsupported(ctx, spec) {
        return Err(reason);
    }
    let bundle = read_bundle(path)?;
    if bundle.kind != BUNDLE_KIND {
        return Err(tr!("这不是 Multara 的账号导出文件"));
    }
    if bundle.version != BUNDLE_VERSION {
        return Err(tr!("这份导出文件的版本不受支持，请升级 Multara 后再导入"));
    }
    if bundle.runtime_id != runtime {
        return Err(tr!(
            "这份文件是 {runtime} 的账号，请到那个运行时的账号管理里导入",
            runtime = bundle.runtime_id
        ));
    }
    if bundle.accounts.is_empty() {
        return Err(tr!("导出文件里没有账号"));
    }
    for account in &bundle.accounts {
        validate(account)?;
    }

    let _guard = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let store_path = store::path(dir, runtime);
    let mut saved = store::load(&store_path)?;
    let mut added = 0u32;
    let mut updated = 0u32;
    for incoming in bundle.accounts {
        match merge(&mut saved, incoming) {
            Merge::Added => added += 1,
            Merge::Updated => updated += 1,
            Merge::Unchanged => {}
        }
    }
    if added > 0 || updated > 0 {
        store::save(&store_path, &mut saved)?;
    }
    let live = identify(&read_live(ctx, spec, true)?);
    Ok(ImportOutcome {
        status: build_status(ctx, spec, &saved, live.as_ref()),
        added,
        updated,
    })
}

fn read_bundle(path: &Path) -> Result<AccountBundle, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Err(tr!("找不到导出文件")),
        Err(error) => return Err(error.to_string()),
    };
    serde_json::from_slice(&bytes).map_err(|_| tr!("这不是 Multara 的账号导出文件"))
}

fn validate(account: &Account) -> Result<(), String> {
    if account.identity_key.trim().is_empty()
        || account.items.is_empty()
        || account.items.iter().any(|item| item.tag.trim().is_empty())
        || account.items.iter().all(|item| item.value.is_none())
    {
        return Err(tr!("导出文件里的账号不完整，无法导入"));
    }
    Ok(())
}

fn merge(store: &mut Store, incoming: Account) -> Merge {
    if let Some(existing) = store
        .accounts
        .iter_mut()
        .find(|account| account.identity_key == incoming.identity_key)
    {
        let same_items = existing.items == incoming.items;
        let same_label = existing.label == incoming.label;
        if same_items && same_label {
            if existing.name.is_none() && incoming.name.is_some() {
                existing.name = incoming.name;
                return Merge::Updated;
            }
            return Merge::Unchanged;
        }
        existing.items = incoming.items;
        if incoming.label.is_some() {
            existing.label = incoming.label;
        }
        if existing.name.is_none() {
            existing.name = incoming.name;
        }
        existing.captured_at = incoming.captured_at;
        return Merge::Updated;
    }
    let mut account = incoming;
    if account.id.trim().is_empty() || store.accounts.iter().any(|item| item.id == account.id) {
        account.id = fresh_id(store);
    }
    store.accounts.push(account);
    Merge::Added
}

fn fresh_id(store: &Store) -> String {
    loop {
        let id: String = uuid::Uuid::new_v4()
            .simple()
            .to_string()
            .chars()
            .take(ACCOUNT_ID_CHARS)
            .collect();
        if store.accounts.iter().all(|account| account.id != id) {
            return id;
        }
    }
}

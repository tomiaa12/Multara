//! 用账号库里保存的登录查用量。不写回 CLI，也不切换当前账号。

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;

use crate::runtime_accounts::{
    registry::{Item, KeyAccount},
    store::Account,
};

use super::{creds, probes, ProbeError, RuntimeUsage};

pub fn probe_stored(runtime_id: &str, account: &Account) -> RuntimeUsage {
    let result = if !super::is_supported(runtime_id) {
        Err(ProbeError::Unsupported)
    } else {
        match runtime_id {
            "codex" => codex(account),
            "claude" => claude(account),
            "grok" => grok(account),
            "cursor" => cursor(account),
            "opencode" => opencode(account),
            "gemini" => gemini(account),
            "antigravity" => antigravity(account),
            _ => Err(ProbeError::Unsupported),
        }
    };
    let mut usage = match result {
        Err(ProbeError::NoCredentials) => super::unavailable(
            runtime_id,
            "noCredentials",
            Some(tr!("这个账号没有可用的登录凭据")),
        ),
        other => super::from_probe(runtime_id, other),
    };
    usage.account_id = Some(account.id.clone());
    usage
}

fn stored_bytes(account: &Account, tag: &str) -> Option<Vec<u8>> {
    account
        .items
        .iter()
        .find(|item| item.tag == tag)
        .and_then(|item| item.value.as_deref())
        .and_then(|value| STANDARD.decode(value).ok())
}

fn stored_json(account: &Account, tag: &str) -> Option<Value> {
    creds::parse_json_bytes(&stored_bytes(account, tag)?)
}

fn stored_text(account: &Account, tag: &str) -> Option<String> {
    let text = String::from_utf8(stored_bytes(account, tag)?).ok()?;
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn codex(account: &Account) -> Result<super::ProbeOk, ProbeError> {
    let auth = codex_auth_from_account(account).ok_or(ProbeError::NoCredentials)?;
    probes::codex_with(auth)
}

fn codex_auth_from_account(account: &Account) -> Option<creds::CodexAuth> {
    let root = stored_json(account, &Item::File("$CODEX/auth.json").tag())?;
    creds::codex_auth_value(&root)
}

fn claude(account: &Account) -> Result<super::ProbeOk, ProbeError> {
    let auth = claude_auth_from_account(account).ok_or(ProbeError::NoCredentials)?;
    probes::claude_with(auth)
}

fn claude_auth_from_account(account: &Account) -> Option<creds::ClaudeAuth> {
    let file_tag = Item::File("~/.claude/.credentials.json").tag();
    let key_tag = Item::Keychain {
        service: "Claude Code-credentials",
        account: KeyAccount::CurrentUser,
    }
    .tag();
    let email_tag = Item::JsonField {
        file: "~/.claude.json",
        pointer: "/oauthAccount",
    }
    .tag();
    let access_token = stored_json(account, &file_tag)
        .and_then(|value| creds::claude_access_token(&value))
        .or_else(|| {
            stored_json(account, &key_tag).and_then(|value| creds::claude_access_token(&value))
        })?;
    let email =
        stored_json(account, &email_tag).and_then(|value| creds::claude_email_value(&value));
    Some(creds::ClaudeAuth {
        access_token,
        email,
    })
}

fn grok(account: &Account) -> Result<super::ProbeOk, ProbeError> {
    let root = stored_json(account, &Item::File("~/.grok/auth.json").tag())
        .ok_or(ProbeError::NoCredentials)?;
    let auth = creds::grok_auth_value(&root).ok_or(ProbeError::NoCredentials)?;
    probes::grok_with(auth)
}

fn cursor(account: &Account) -> Result<super::ProbeOk, ProbeError> {
    let auth = cursor_auth_from_account(account).ok_or(ProbeError::NoCredentials)?;
    probes::cursor_with(auth)
}

fn cursor_auth_from_account(account: &Account) -> Option<creds::CursorAuth> {
    let token_tag = Item::Keychain {
        service: "cursor-access-token",
        account: KeyAccount::Fixed("cursor-user"),
    }
    .tag();
    let email_tag = Item::JsonField {
        file: "~/.cursor/cli-config.json",
        pointer: "/authInfo",
    }
    .tag();
    let token = stored_text(account, &token_tag)?;
    let email =
        stored_json(account, &email_tag).and_then(|value| creds::cursor_email_value(&value));
    Some(creds::CursorAuth { token, email })
}

fn opencode(account: &Account) -> Result<super::ProbeOk, ProbeError> {
    let root = stored_json(
        account,
        &Item::File("~/.local/share/opencode/auth.json").tag(),
    )
    .ok_or(ProbeError::NoCredentials)?;
    let key = creds::opencode_go_key_value(&root).ok_or(ProbeError::NoCredentials)?;
    probes::opencode_with(key)
}

fn gemini(account: &Account) -> Result<super::ProbeOk, ProbeError> {
    let root = stored_json(account, &Item::File("~/.gemini/oauth_creds.json").tag())
        .ok_or(ProbeError::NoCredentials)?;
    let email = stored_json(account, &Item::File("~/.gemini/google_accounts.json").tag())
        .and_then(|value| creds::gemini_email_value(&value));
    let auth =
        creds::google_oauth_from_value(&root, email, None).ok_or(ProbeError::NoCredentials)?;
    probes::gemini_with(auth)
}

fn antigravity(account: &Account) -> Result<super::ProbeOk, ProbeError> {
    let root = stored_json(
        account,
        &Item::Keychain {
            service: "gemini",
            account: KeyAccount::Fixed("antigravity"),
        }
        .tag(),
    )
    .ok_or(ProbeError::NoCredentials)?;
    let auth =
        creds::google_oauth_from_value(&root, None, None).ok_or(ProbeError::NoCredentials)?;
    probes::antigravity_with(auth)
}

#[cfg(test)]
fn account_with(id: &str, tags: &[String], values: &[Option<Vec<u8>>]) -> Account {
    Account {
        id: id.to_string(),
        identity_key: format!("id:{id}"),
        label: None,
        name: None,
        captured_at: 0,
        items: crate::runtime_accounts::store::encode(tags, values),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unsigned_jwt(payload: &Value) -> String {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let body = URL_SAFE_NO_PAD.encode(serde_json::to_vec(payload).unwrap());
        format!("e30.{body}.sig")
    }

    #[test]
    fn stored_codex_reads_auth_file_without_calling_the_api() {
        let payload = serde_json::json!({
            "email": "a@b.c",
            "https://api.openai.com/auth": {
                "chatgpt_account_id": "acc",
                "chatgpt_plan_type": "plus"
            }
        });
        let file = serde_json::json!({
            "tokens": {
                "access_token": "tok",
                "account_id": "acc",
                "id_token": unsigned_jwt(&payload)
            }
        });
        let tag = Item::File("$CODEX/auth.json").tag();
        let account = account_with(
            "codex1",
            &[tag],
            &[Some(serde_json::to_vec(&file).unwrap())],
        );
        let auth = codex_auth_from_account(&account).unwrap();
        assert_eq!(auth.access_token, "tok");
        assert_eq!(auth.account_id.as_deref(), Some("acc"));
        assert_eq!(auth.email.as_deref(), Some("a@b.c"));
        assert_eq!(auth.plan.as_deref(), Some("plus"));
    }

    #[test]
    fn stored_claude_prefers_credentials_file_and_keeps_email() {
        let file = serde_json::json!({"claudeAiOauth": {"accessToken": "file-token"}});
        let keychain = serde_json::json!({"claudeAiOauth": {"accessToken": "key-token"}});
        let email = serde_json::json!({"emailAddress": "a@b.c"});
        let tags = vec![
            Item::File("~/.claude/.credentials.json").tag(),
            Item::Keychain {
                service: "Claude Code-credentials",
                account: KeyAccount::CurrentUser,
            }
            .tag(),
            Item::JsonField {
                file: "~/.claude.json",
                pointer: "/oauthAccount",
            }
            .tag(),
        ];
        let values = vec![
            Some(serde_json::to_vec(&file).unwrap()),
            Some(serde_json::to_vec(&keychain).unwrap()),
            Some(serde_json::to_vec(&email).unwrap()),
        ];
        let account = account_with("claude1", &tags, &values);
        let auth = claude_auth_from_account(&account).unwrap();
        assert_eq!(auth.access_token, "file-token");
        assert_eq!(auth.email.as_deref(), Some("a@b.c"));
    }

    #[test]
    fn stored_cursor_uses_saved_access_token() {
        let tags = vec![
            Item::Keychain {
                service: "cursor-access-token",
                account: KeyAccount::Fixed("cursor-user"),
            }
            .tag(),
            Item::JsonField {
                file: "~/.cursor/cli-config.json",
                pointer: "/authInfo",
            }
            .tag(),
        ];
        let email = serde_json::json!({"email": "a@b.c"});
        let account = account_with(
            "cursor1",
            &tags,
            &[
                Some(b"cursor-token".to_vec()),
                Some(serde_json::to_vec(&email).unwrap()),
            ],
        );
        let auth = cursor_auth_from_account(&account).unwrap();
        assert_eq!(auth.token, "cursor-token");
        assert_eq!(auth.email.as_deref(), Some("a@b.c"));
    }

    #[test]
    fn stored_codex_without_credentials_does_not_call_the_api() {
        let account = account_with("codex-empty", &[], &[]);
        let usage = probe_stored("codex", &account);
        assert_eq!(usage.account_id.as_deref(), Some("codex-empty"));
        assert_eq!(
            usage.unavailable.as_ref().map(|item| item.reason.as_str()),
            Some("noCredentials")
        );
        assert!(usage.windows.is_empty());
    }

    #[test]
    fn unsupported_runtime_stays_unsupported() {
        let account = account_with("qwen1", &[], &[]);
        let usage = probe_stored("qwen", &account);
        assert!(!usage.supported);
        assert_eq!(
            usage.unavailable.as_ref().map(|item| item.reason.as_str()),
            Some("unsupported")
        );
    }

    #[test]
    fn go_keyring_google_token_unwraps_without_refresh() {
        let inner = serde_json::json!({
            "access_token": "ya29.test",
            "project_id": "proj"
        });
        let wrapped = format!(
            "go-keyring-base64:{}",
            STANDARD.encode(serde_json::to_vec(&inner).unwrap())
        );
        let value = creds::parse_json_bytes(wrapped.as_bytes()).unwrap();
        let oauth = creds::google_oauth_from_value(&value, None, None).unwrap();
        assert_eq!(oauth.access_token, "ya29.test");
        assert_eq!(oauth.project_id.as_deref(), Some("proj"));
    }
}

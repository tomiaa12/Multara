#![cfg_attr(debug_assertions, allow(dead_code))]
//! 静态资源：经 `AppHandle::asset_resolver()` 读取打包进二进制的前端。
//!
//! 正式包把前端嵌进二进制，由这里读出。开发时网页访问不走这里，改向本机 Vite（1420）取同一份页面。
//! release 下找不到的路径 Tauri 会回落 index.html，这里按 MIME 识别出来再决定 404 还是 SPA 回落。

use base64::{engine::general_purpose::STANDARD, Engine as _};
use sha2::{Digest, Sha256};

use super::{
    http::{Cache, Response, STATUS_NOT_FOUND, STATUS_OK},
    WebCtx,
};

const INDEX_PATH: &str = "/index.html";
const HASHED_ASSETS_PREFIX: &str = "/assets/";
const HTML_MIME: &str = "text/html";
const SCRIPT_OPEN: &str = "<script";
const SCRIPT_CLOSE: &str = "</script>";

/// URL 解码并拒绝 `..`、反斜杠、盘符、NUL；返回以 `/` 开头的规范路径。
pub fn normalize_path(raw: &str) -> Option<String> {
    let decoded = percent_decode(raw)?;
    let mut segments = Vec::new();
    for segment in decoded.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." || segment.contains(['\0', '\\', ':']) {
            return None;
        }
        segments.push(segment);
    }
    Some(format!("/{}", segments.join("/")))
}

pub(super) fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = value.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn cache_for(path: &str) -> Cache {
    if path == INDEX_PATH {
        Cache::NoStore
    } else if path.starts_with(HASHED_ASSETS_PREFIX) {
        Cache::Immutable
    } else {
        Cache::Revalidate
    }
}

/// 没有扩展名的未知路径按前端路由处理（hash 路由下基本只有 `/`）。
fn spa_fallback(path: &str) -> bool {
    !path.starts_with(HASHED_ASSETS_PREFIX)
        && !path.rsplit('/').next().unwrap_or_default().contains('.')
}

/// index.html 内联 `<script>` 的 CSP 哈希（开发态 Tauri 不提供 CSP 头时用）。
pub fn inline_script_hashes(html: &str) -> Vec<String> {
    let mut hashes = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find(SCRIPT_OPEN) {
        rest = &rest[start..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..tag_end];
        let body = &rest[tag_end + 1..];
        let Some(close) = body.find(SCRIPT_CLOSE) else {
            break;
        };
        let content = &body[..close];
        if !tag.contains(" src=") && !content.trim().is_empty() {
            hashes.push(format!(
                "'sha256-{}'",
                STANDARD.encode(Sha256::digest(content.as_bytes()))
            ));
        }
        rest = &body[close + SCRIPT_CLOSE.len()..];
    }
    hashes
}

/// 从 Tauri 为 index.html 生成的 CSP 里取 script-src 的哈希与 nonce（release 下内联脚本会被加 nonce）。
pub fn script_sources_from_csp(csp: &str) -> Vec<String> {
    csp.split(';')
        .filter_map(|directive| directive.trim().strip_prefix("script-src "))
        .flat_map(str::split_whitespace)
        .filter(|source| source.starts_with("'sha256-") || source.starts_with("'nonce-"))
        .map(str::to_string)
        .collect()
}

fn load(ctx: &WebCtx, path: &str) -> Option<tauri::Asset> {
    let asset = ctx.app.asset_resolver().get(path.to_string())?;
    let wants_html = path == INDEX_PATH || path.ends_with(".html");
    (wants_html || !asset.mime_type.starts_with(HTML_MIME)).then_some(asset)
}

fn index(ctx: &WebCtx) -> Response {
    let Some(asset) = load(ctx, INDEX_PATH) else {
        return Response::status(STATUS_NOT_FOUND);
    };
    let html = String::from_utf8_lossy(&asset.bytes);
    let mut script_sources = inline_script_hashes(&html);
    script_sources.extend(
        asset
            .csp_header
            .as_deref()
            .map(script_sources_from_csp)
            .unwrap_or_default(),
    );
    Response {
        content_type: Some(format!("{HTML_MIME}; charset=utf-8")),
        script_sources,
        cache: Cache::NoStore,
        body: asset.bytes,
        ..Response::status(STATUS_OK)
    }
}

pub fn serve(ctx: &WebCtx, raw_path: &str) -> Response {
    let Some(path) = normalize_path(raw_path) else {
        return Response::status(STATUS_NOT_FOUND);
    };
    if path == "/" || path == INDEX_PATH {
        return index(ctx);
    }
    match load(ctx, &path) {
        Some(asset) => Response {
            content_type: Some(asset.mime_type.clone()),
            cache: cache_for(&path),
            body: asset.bytes,
            ..Response::status(STATUS_OK)
        },
        None if spa_fallback(&path) => index(ctx),
        None => Response::status(STATUS_NOT_FOUND),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_blocks_traversal() {
        assert_eq!(normalize_path("/").as_deref(), Some("/"));
        assert_eq!(
            normalize_path("/assets//a.js").as_deref(),
            Some("/assets/a.js")
        );
        assert_eq!(normalize_path("/a%20b.js").as_deref(), Some("/a b.js"));
        assert!(normalize_path("/../secret").is_none());
        assert!(normalize_path("/%2e%2e/secret").is_none());
        assert!(normalize_path("/a%5c..%5cb").is_none());
        assert!(normalize_path("/C:/x").is_none());
        assert!(normalize_path("/x%00").is_none());
        assert!(normalize_path("/%zz").is_none());
    }

    #[test]
    fn caching_and_spa_rules() {
        assert_eq!(cache_for(INDEX_PATH), Cache::NoStore);
        assert_eq!(cache_for("/assets/index-abc123.js"), Cache::Immutable);
        assert_eq!(cache_for("/logo.svg"), Cache::Revalidate);
        assert!(spa_fallback("/projects"));
        assert!(!spa_fallback("/assets/missing"));
        assert!(!spa_fallback("/favicon.ico"));
    }

    #[test]
    fn collects_inline_script_hashes_and_tauri_nonces() {
        let html = "<script>a()</script><script type=\"module\" src=\"/assets/x.js\"></script><script>\n</script>";
        let hashes = inline_script_hashes(html);
        assert_eq!(hashes.len(), 1);
        let expected = format!("'sha256-{}'", STANDARD.encode(Sha256::digest(b"a()")));
        assert_eq!(hashes[0], expected);
        let csp =
            "default-src 'self'; script-src 'self' 'nonce-123' 'sha256-abc'; style-src 'self'";
        assert_eq!(
            script_sources_from_csp(csp),
            vec!["'nonce-123'".to_string(), "'sha256-abc'".to_string()]
        );
    }
}

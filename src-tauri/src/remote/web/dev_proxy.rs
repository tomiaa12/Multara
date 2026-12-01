//! 开发构建里，网页访问的页面和资源向本机 Vite 取，和桌面窗口的 1420 是同一份。
//! `/__multara/` 不在这里：配对、会话和 WebSocket 仍由网页访问处理，开发桥也不转到局域网。

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::Duration,
};

use super::{
    assets::{inline_script_hashes, percent_decode},
    http::{Response, STATUS_NOT_FOUND, STATUS_UNAVAILABLE},
};

const VITE_DEV_PORT: u16 = 1420;
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_ASSET_BYTES: usize = 32 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const WEB_CLIENT_SCRIPT: &str = "<script>window.__MULTARA_WEB_CLIENT__=true</script>";
const OFFLINE_MESSAGE: &str = "开发服务器 1420 没有在运行。请先启动桌面开发。";

struct Upstream {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

pub fn forward(target: &str) -> Response {
    forward_from(&format!("127.0.0.1:{VITE_DEV_PORT}"), target)
}

fn forward_from(addr: &str, target: &str) -> Response {
    if !accepted_target(target) {
        return Response::status(STATUS_NOT_FOUND);
    }
    let upstream = match fetch(addr, target) {
        Ok(upstream) => upstream,
        Err(error) => {
            crate::diag::write(&format!("web dev proxy {target} failed: {error}"));
            return Response {
                content_type: Some("text/plain; charset=utf-8".into()),
                body: OFFLINE_MESSAGE.as_bytes().to_vec(),
                ..Response::status(STATUS_UNAVAILABLE)
            };
        }
    };
    if !is_html(&upstream.content_type, target) {
        return Response {
            content_type: (!upstream.content_type.is_empty()).then_some(upstream.content_type),
            body: upstream.body,
            ..Response::status(upstream.status)
        };
    }
    let html = inject_web_client(&without_hmr_client(&String::from_utf8_lossy(
        &upstream.body,
    )));
    Response {
        content_type: Some("text/html; charset=utf-8".into()),
        body: html.as_bytes().to_vec(),
        script_sources: inline_script_hashes(&html),
        ..Response::status(upstream.status)
    }
}

fn accepted_target(target: &str) -> bool {
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    if !path.starts_with('/') || path.starts_with("//") || path.contains(['\\', '\0']) {
        return false;
    }
    let Some(decoded) = percent_decode(path) else {
        return false;
    };
    if decoded.split('/').any(|segment| segment == "..") {
        return false;
    }
    !(decoded.starts_with("/__") && !decoded.starts_with("/__vite_"))
}

fn is_html(content_type: &str, target: &str) -> bool {
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    content_type.to_ascii_lowercase().starts_with("text/html")
        || path == "/"
        || path.ends_with(".html")
}

/// 手机上的页面 origin 是网页访问端口，Vite 热更新会连错地址并盖住界面。桌面窗口仍直接开 1420。
fn without_hmr_client(html: &str) -> String {
    html.replace(
        "<script type=\"module\" src=\"/@vite/client\"></script>",
        "",
    )
    .replace("<script type='module' src='/@vite/client'></script>", "")
}

fn inject_web_client(html: &str) -> String {
    let Some(index) = html.to_ascii_lowercase().find("<head>") else {
        return format!("{WEB_CLIENT_SCRIPT}{html}");
    };
    let end = index + "<head>".len();
    let mut out = String::with_capacity(html.len() + WEB_CLIENT_SCRIPT.len());
    out.push_str(&html[..end]);
    out.push_str(WEB_CLIENT_SCRIPT);
    out.push_str(&html[end..]);
    out
}

fn fetch(addr: &str, target: &str) -> Result<Upstream, String> {
    let mut stream = TcpStream::connect(addr).map_err(|error| error.to_string())?;
    stream
        .set_read_timeout(Some(UPSTREAM_TIMEOUT))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(UPSTREAM_TIMEOUT))
        .map_err(|error| error.to_string())?;
    let request = format!(
        "GET {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nAccept: */*\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| error.to_string())?;
    read_upstream(stream)
}

fn read_upstream(stream: TcpStream) -> Result<Upstream, String> {
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|error| error.to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "bad status".to_string())?;
    let mut content_type = String::new();
    let mut length = None;
    let mut chunked = false;
    let mut header_bytes = status_line.len();
    loop {
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if line.is_empty() {
            return Err("upstream closed".into());
        }
        header_bytes += line.len();
        if header_bytes > MAX_HEADER_BYTES {
            return Err("upstream headers too large".into());
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        let Some((name, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-type") {
            content_type = value.to_string();
        } else if name.eq_ignore_ascii_case("content-length") {
            length = value.parse().ok();
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }
    let body = if chunked {
        read_chunks(&mut reader)?
    } else if let Some(length) = length {
        read_exact(&mut reader, length)?
    } else {
        let mut body = Vec::new();
        reader
            .take(MAX_ASSET_BYTES as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|error| error.to_string())?;
        if body.len() > MAX_ASSET_BYTES {
            return Err("asset too large".into());
        }
        body
    };
    Ok(Upstream {
        status,
        content_type,
        body,
    })
}

fn read_exact(reader: &mut impl BufRead, length: usize) -> Result<Vec<u8>, String> {
    if length > MAX_ASSET_BYTES {
        return Err("asset too large".into());
    }
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .map_err(|error| error.to_string())?;
    Ok(body)
}

fn read_chunks(reader: &mut impl BufRead) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        let size_text = line.trim_end_matches(['\r', '\n']);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16).map_err(|_| "bad chunk".to_string())?;
        if size == 0 {
            return Ok(body);
        }
        let next = body.len().saturating_add(size);
        if next > MAX_ASSET_BYTES {
            return Err("asset too large".into());
        }
        let start = body.len();
        body.resize(next, 0);
        reader
            .read_exact(&mut body[start..])
            .map_err(|error| error.to_string())?;
        let mut crlf = [0; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|error| error.to_string())?;
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    use super::*;

    #[test]
    fn rejects_internal_and_traversal_targets() {
        assert!(accepted_target("/"));
        assert!(accepted_target("/src/main.ts?t=1"));
        assert!(accepted_target("/@vite/client"));
        assert!(accepted_target("/__vite_ping"));
        assert!(!accepted_target("/__e2e/next"));
        assert!(!accepted_target("/__multara/invoke"));
        assert!(!accepted_target("/../secret"));
        assert!(!accepted_target("/%2e%2e/secret"));
        assert!(!accepted_target("//evil"));
    }

    #[test]
    fn proxies_html_and_marks_the_page_as_web_client() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let seen = Arc::new(Mutex::new(String::new()));
        let captured = Arc::clone(&seen);
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0; 512];
            let read = stream.read(&mut buf).unwrap_or(0);
            *captured.lock().unwrap() = String::from_utf8_lossy(&buf[..read]).into_owned();
            let body = b"<head><script type=\"module\" src=\"/@vite/client\"></script><script type=\"module\" src=\"/src/main.ts\"></script></head>";
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        let response = forward_from(&addr, "/src/../nope");
        assert_eq!(response.status, STATUS_NOT_FOUND);
        let response = forward_from(&addr, "/?t=1");
        server.join().unwrap();
        assert!(seen.lock().unwrap().starts_with("GET /?t=1 HTTP/1.1\r\n"));
        let html = String::from_utf8(response.body).unwrap();
        assert!(html.contains("window.__MULTARA_WEB_CLIENT__=true"));
        assert!(html.contains("/src/main.ts"));
        assert!(!html.contains("/@vite/client"));
        assert!(!response.script_sources.is_empty());
    }

    #[test]
    fn reports_when_the_dev_server_is_down() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        drop(listener);
        let response = forward_from(&addr, "/");
        assert_eq!(response.status, STATUS_UNAVAILABLE);
        assert!(String::from_utf8(response.body).unwrap().contains("1420"));
    }
}

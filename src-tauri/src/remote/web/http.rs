//! 网页访问用的最小 HTTP/1.1：请求行、头、`Content-Length` 请求体；不支持分块请求体。
//! 响应统一带安全头（CSP、禁止嵌入、nosniff、no-referrer）。

use std::{
    collections::HashMap,
    io::{BufRead, ErrorKind, Read, Write},
};

pub const MAX_HEAD_BYTES: usize = 16 * 1024;
/// 配对、退出的请求体都很小；文件上传走 WebSocket。
pub const MAX_BODY_BYTES: usize = 64 * 1024;
const HTTP_DEFAULT_PORT: u16 = 80;
const HTTPS_DEFAULT_PORT: u16 = 443;
const LOCAL_HOSTS: &[&str] = &["localhost", "127.0.0.1"];

pub const STATUS_OK: u16 = 200;
pub const STATUS_BAD_REQUEST: u16 = 400;
pub const STATUS_FORBIDDEN: u16 = 403;
pub const STATUS_NOT_FOUND: u16 = 404;
pub const STATUS_METHOD_NOT_ALLOWED: u16 = 405;
pub const STATUS_LENGTH_REQUIRED: u16 = 411;
pub const STATUS_PAYLOAD_TOO_LARGE: u16 = 413;
pub const STATUS_MISDIRECTED: u16 = 421;
pub const STATUS_TOO_MANY: u16 = 429;
pub const STATUS_HEADERS_TOO_LARGE: u16 = 431;
pub const STATUS_UNAVAILABLE: u16 = 503;

pub struct Request {
    pub method: String,
    /// 不含查询串，未解码。
    pub path: String,
    /// 路径加查询串，原样保留，开发时代理给 Vite。
    pub target: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    fn header_has_token(&self, name: &str, token: &str) -> bool {
        self.header(name).is_some_and(|value| {
            value
                .split(',')
                .any(|item| item.trim().eq_ignore_ascii_case(token))
        })
    }

    pub fn is_websocket_upgrade(&self) -> bool {
        self.header_has_token("connection", "upgrade")
            && self.header_has_token("upgrade", "websocket")
    }

    pub fn keep_alive(&self) -> bool {
        !self.header_has_token("connection", "close")
    }

    pub fn is_json(&self) -> bool {
        self.header("content-type")
            .is_some_and(|value| value.to_ascii_lowercase().starts_with("application/json"))
    }
}

fn read_line<R: BufRead>(reader: &mut R, budget: &mut usize) -> Result<String, u16> {
    let mut line = Vec::new();
    let limit = (*budget + 1) as u64;
    let read = reader
        .by_ref()
        .take(limit)
        .read_until(b'\n', &mut line)
        .map_err(|_| STATUS_BAD_REQUEST)?;
    if read > *budget {
        return Err(STATUS_HEADERS_TOO_LARGE);
    }
    *budget -= read;
    String::from_utf8(line)
        .map(|line| line.trim_end_matches(['\r', '\n']).to_string())
        .map_err(|_| STATUS_BAD_REQUEST)
}

/// 读一个请求。连接上没有新请求（对端关闭或保活超时）返回 `Ok(None)`；格式不对返回状态码。
pub fn read_request<R: BufRead>(reader: &mut R) -> Result<Option<Request>, u16> {
    match reader.fill_buf() {
        Ok([]) => return Ok(None),
        Ok(_) => {}
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
            return Ok(None)
        }
        Err(_) => return Ok(None),
    }
    let mut budget = MAX_HEAD_BYTES;
    let line = read_line(reader, &mut budget)?;
    let mut parts = line.split(' ');
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let target = parts.next().unwrap_or("");
    if method.is_empty() || !target.starts_with('/') {
        return Err(STATUS_BAD_REQUEST);
    }
    let path = target
        .split_once('?')
        .map_or(target, |(path, _)| path)
        .to_string();
    let target = target.to_string();
    let mut headers = HashMap::new();
    loop {
        let header = read_line(reader, &mut budget)?;
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    if headers.contains_key("transfer-encoding") {
        return Err(STATUS_LENGTH_REQUIRED);
    }
    let length = headers
        .get("content-length")
        .map(|value| value.parse::<usize>().map_err(|_| STATUS_BAD_REQUEST))
        .transpose()?
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return Err(STATUS_PAYLOAD_TOO_LARGE);
    }
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .map_err(|_| STATUS_BAD_REQUEST)?;
    Ok(Some(Request {
        method,
        path,
        target,
        headers,
        body,
    }))
}

pub fn scheme(https: bool) -> &'static str {
    if https {
        "https"
    } else {
        "http"
    }
}

/// 防 DNS 重绑定：Host 必须是本机已放行网段上的地址或本机环回，端口为网页端口。
pub fn host_allowed(host: &str, port: u16, https: bool, addresses: &[String]) -> bool {
    let default_port = if https {
        HTTPS_DEFAULT_PORT
    } else {
        HTTP_DEFAULT_PORT
    };
    let (name, host_port) = match host.rsplit_once(':') {
        Some((name, value)) => match value.parse::<u16>() {
            Ok(value) => (name, value),
            Err(_) => return false,
        },
        None => (host, default_port),
    };
    let name = name.to_ascii_lowercase();
    host_port == port
        && (LOCAL_HOSTS.contains(&name.as_str())
            || addresses.iter().any(|address| address == &name))
}

/// 防跨站：Origin 必须等于本站来源。
pub fn origin_allowed(origin: Option<&str>, host: &str, https: bool) -> bool {
    origin.is_some_and(|origin| origin.eq_ignore_ascii_case(&format!("{}://{host}", scheme(https))))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cache {
    NoStore,
    /// 文件名带内容哈希，可永久缓存。
    Immutable,
    Revalidate,
}

impl Cache {
    fn header(self) -> &'static str {
        match self {
            Cache::NoStore => "no-store",
            Cache::Immutable => "public, max-age=31536000, immutable",
            Cache::Revalidate => "no-cache",
        }
    }
}

pub struct Response {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
    pub cache: Cache,
    pub cookies: Vec<String>,
    /// index.html 内联脚本的哈希 / nonce，拼进 CSP 的 script-src。
    pub script_sources: Vec<String>,
}

impl Response {
    pub fn status(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            body: Vec::new(),
            cache: Cache::NoStore,
            cookies: Vec::new(),
            script_sources: Vec::new(),
        }
    }

    pub fn json(status: u16, value: serde_json::Value) -> Self {
        Self {
            content_type: Some("application/json; charset=utf-8".into()),
            body: value.to_string().into_bytes(),
            ..Self::status(status)
        }
    }

    pub fn with_cookie(mut self, cookie: String) -> Self {
        self.cookies.push(cookie);
        self
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        STATUS_OK => "OK",
        STATUS_BAD_REQUEST => "Bad Request",
        STATUS_FORBIDDEN => "Forbidden",
        STATUS_NOT_FOUND => "Not Found",
        STATUS_METHOD_NOT_ALLOWED => "Method Not Allowed",
        STATUS_LENGTH_REQUIRED => "Length Required",
        STATUS_PAYLOAD_TOO_LARGE => "Payload Too Large",
        STATUS_MISDIRECTED => "Misdirected Request",
        STATUS_TOO_MANY => "Too Many Requests",
        STATUS_HEADERS_TOO_LARGE => "Request Header Fields Too Large",
        STATUS_UNAVAILABLE => "Service Unavailable",
        _ => "Error",
    }
}

/// 以 tauri.conf.json 的 CSP 为基准：去掉 Tauri 专用来源（ipc:、asset:、本机 iframe），
/// 补本 Host 的 ws:/wss:，禁止被嵌入。
pub fn content_security_policy(host: &str, script_sources: &[String]) -> String {
    let scripts = std::iter::once("'self'")
        .chain(script_sources.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "default-src 'self'; script-src {scripts}; worker-src 'self' blob:; \
         connect-src 'self' ws://{host} wss://{host}; img-src 'self' https: data: blob:; \
         media-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; \
         form-action 'none'; base-uri 'self'; object-src 'none'; \
         frame-ancestors 'none'"
    )
}

pub fn write_response<W: Write>(
    writer: &mut W,
    response: &Response,
    host: &str,
    keep_alive: bool,
    head_only: bool,
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        reason(response.status)
    );
    let csp = content_security_policy(host, &response.script_sources);
    for (name, value) in [
        ("Content-Security-Policy", csp.as_str()),
        ("X-Frame-Options", "DENY"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
        ("Cache-Control", response.cache.header()),
        (
            "Connection",
            if keep_alive { "keep-alive" } else { "close" },
        ),
    ] {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(kind) = &response.content_type {
        head.push_str(&format!("Content-Type: {kind}\r\n"));
    }
    for cookie in &response.cookies {
        head.push_str(&format!("Set-Cookie: {cookie}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\n\r\n", response.body.len()));
    writer.write_all(head.as_bytes())?;
    if !head_only {
        writer.write_all(&response.body)?;
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const PORT: u16 = 43131;

    fn addresses() -> Vec<String> {
        vec!["192.168.1.20".into()]
    }

    #[test]
    fn host_must_be_an_allowed_address_on_the_web_port() {
        assert!(host_allowed(
            "192.168.1.20:43131",
            PORT,
            false,
            &addresses()
        ));
        assert!(host_allowed("localhost:43131", PORT, false, &addresses()));
        assert!(host_allowed("127.0.0.1:43131", PORT, true, &addresses()));
        assert!(!host_allowed(
            "192.168.1.20:43130",
            PORT,
            false,
            &addresses()
        ));
        assert!(!host_allowed(
            "192.168.1.21:43131",
            PORT,
            false,
            &addresses()
        ));
        assert!(!host_allowed(
            "evil.example:43131",
            PORT,
            false,
            &addresses()
        ));
        assert!(!host_allowed("192.168.1.20", PORT, false, &addresses()));
        assert!(!host_allowed("192.168.1.20:x", PORT, false, &addresses()));
        assert!(host_allowed(
            "192.168.1.20",
            HTTP_DEFAULT_PORT,
            false,
            &addresses()
        ));
        assert!(host_allowed(
            "192.168.1.20",
            HTTPS_DEFAULT_PORT,
            true,
            &addresses()
        ));
        assert!(!host_allowed(
            "192.168.1.20",
            HTTPS_DEFAULT_PORT,
            false,
            &addresses()
        ));
    }

    #[test]
    fn origin_must_match_scheme_and_host() {
        let host = "192.168.1.20:43131";
        assert!(origin_allowed(
            Some("http://192.168.1.20:43131"),
            host,
            false
        ));
        assert!(!origin_allowed(
            Some("https://192.168.1.20:43131"),
            host,
            false
        ));
        assert!(origin_allowed(
            Some("https://192.168.1.20:43131"),
            host,
            true
        ));
        assert!(!origin_allowed(Some("http://evil.example"), host, false));
        assert!(!origin_allowed(Some("null"), host, false));
        assert!(!origin_allowed(None, host, false));
    }

    #[test]
    fn reads_requests_and_rejects_oversized_heads() {
        let raw = "POST /__multara/pair?x=1 HTTP/1.1\r\nHost: a:1\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: Upgrade, keep-alive\r\nUpgrade: WebSocket\r\n\r\n{}GET / HTTP/1.1\r\n\r\n";
        let mut reader = Cursor::new(raw.as_bytes().to_vec());
        let first = read_request(&mut reader).unwrap().unwrap();
        assert_eq!(first.method, "POST");
        assert_eq!(first.path, "/__multara/pair");
        assert_eq!(first.target, "/__multara/pair?x=1");
        assert_eq!(first.body, b"{}");
        assert!(first.is_json());
        assert!(first.is_websocket_upgrade());
        assert!(first.keep_alive());
        let second = read_request(&mut reader).unwrap().unwrap();
        assert_eq!(second.path, "/");
        assert!(read_request(&mut reader).unwrap().is_none());

        let huge = format!(
            "GET / HTTP/1.1\r\nX: {}\r\n\r\n",
            "a".repeat(MAX_HEAD_BYTES)
        );
        assert_eq!(
            read_request(&mut Cursor::new(huge.into_bytes())).err(),
            Some(STATUS_HEADERS_TOO_LARGE)
        );
        let chunked = "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert_eq!(
            read_request(&mut Cursor::new(chunked.as_bytes().to_vec())).err(),
            Some(STATUS_LENGTH_REQUIRED)
        );
        let big_body = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY_BYTES + 1
        );
        assert_eq!(
            read_request(&mut Cursor::new(big_body.into_bytes())).err(),
            Some(STATUS_PAYLOAD_TOO_LARGE)
        );
    }

    #[test]
    fn responses_carry_security_headers() {
        let mut out = Vec::new();
        let response =
            Response::json(STATUS_OK, serde_json::json!({ "ok": true })).with_cookie("a=b".into());
        write_response(&mut out, &response, "192.168.1.20:43131", false, false).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(
            text.contains("connect-src 'self' ws://192.168.1.20:43131 wss://192.168.1.20:43131;")
        );
        assert!(text.contains("frame-ancestors 'none'"));
        assert!(text.contains("X-Frame-Options: DENY\r\n"));
        assert!(text.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(text.contains("Referrer-Policy: no-referrer\r\n"));
        assert!(text.contains("Cache-Control: no-store\r\n"));
        assert!(text.contains("Set-Cookie: a=b\r\n"));
        assert!(text.ends_with("{\"ok\":true}"));
    }
}

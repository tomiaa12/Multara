//! 通过系统 curl 发 HTTP 请求，供 MCP 探测和资源商店使用。允许 http（本机 MCP 常见）和 https。
//!
//! Windows / macOS 上若已开「系统代理」且进程环境没有 `HTTP(S)_PROXY`，会把代理传给 curl 子进程，
//! 否则 curl 不读系统代理设置，Clash 等场景会连不上外网。

#[cfg(windows)]
use std::sync::OnceLock;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

const MAX_BODY_BYTES: usize = 8_000_000;
const MAX_BODY_BYTES_ARG: &str = "8000000";
const MAX_REDIRECTS: usize = 3;
const MAX_HEADER_LINE_BYTES: u64 = 16 * 1024;
/// 跨域重定向时只保留这些不含凭据的请求头（curl 自己只会剥离 `Authorization`，不管 `x-api-key` 之类）。
const CROSS_ORIGIN_SAFE_HEADERS: &[&str] = &[
    "accept",
    "user-agent",
    "content-type",
    "mcp-protocol-version",
];

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

pub struct StreamResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    reader: BufReader<ChildStdout>,
    child: Child,
    _payload: Option<tempfile::NamedTempFile>,
    _headers: tempfile::NamedTempFile,
}

impl Read for StreamResponse {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.reader.read(buffer)
    }
}

impl Drop for StreamResponse {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .rev()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub fn get(url: &str, accept: &str) -> Result<Response, String> {
    request("GET", url, &[("Accept".into(), accept.into())], None, 30)
}

fn parse_http_url(url: &str) -> Result<url::Url, String> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| tr!("地址无效：{url}", url = url))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(tr!("只支持 http 和 https 地址"));
    }
    Ok(parsed)
}

/// 请求头写进临时文件（Unix 上创建即 0600）用 `-H @file` 传给 curl，密钥不出现在 `ps` 可见的命令行里。
/// 调用方要让返回的文件活到 curl 读完为止。
pub(crate) fn curl_header_file(
    headers: &[(String, String)],
) -> Result<tempfile::NamedTempFile, String> {
    let mut file = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
    let mut text = String::new();
    if !headers
        .iter()
        .any(|(key, _)| key.eq_ignore_ascii_case("user-agent"))
    {
        text.push_str("User-Agent: Multara\n");
    }
    for (key, value) in headers {
        text.push_str(&format!(
            "{}: {}\n",
            key.trim(),
            value.replace(['\r', '\n'], " ")
        ));
    }
    file.write_all(text.as_bytes())
        .map_err(|error| error.to_string())?;
    file.flush().map_err(|error| error.to_string())?;
    Ok(file)
}

/// 手动跟随重定向：跨域时去掉可能带凭据的自定义头，301/302 的 POST 和 303 按 curl 的习惯改成 GET。
pub fn request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_secs: u32,
) -> Result<Response, String> {
    let mut current = parse_http_url(url)?;
    let mut method = method.to_string();
    let mut headers = headers.to_vec();
    let mut body = body;
    for _ in 0..=MAX_REDIRECTS {
        let response = request_once(&method, &current, &headers, body, timeout_secs)?;
        let Some(next) = redirect_target(&response, &current) else {
            return Ok(response);
        };
        if next.origin() != current.origin() {
            headers.retain(|(key, _)| {
                CROSS_ORIGIN_SAFE_HEADERS
                    .iter()
                    .any(|safe| key.eq_ignore_ascii_case(safe))
            });
        }
        if response.status == 303 || (matches!(response.status, 301 | 302) && method == "POST") {
            method = "GET".to_string();
            body = None;
        }
        current = next;
    }
    Err(tr!("重定向次数过多：{url}", url = url))
}

fn redirect_target(response: &Response, current: &url::Url) -> Option<url::Url> {
    if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    current
        .join(response.header("location")?)
        .ok()
        .filter(|next| matches!(next.scheme(), "http" | "https"))
}

fn request_once(
    method: &str,
    parsed: &url::Url,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_secs: u32,
) -> Result<Response, String> {
    let url = parsed.as_str();
    let header_file = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
    let body_file = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
    let request_headers = curl_header_file(headers)?;
    let mut command = crate::process::command("curl");
    apply_system_proxy_env(&mut command, parsed);
    command.args([
        "--silent",
        "--show-error",
        "--max-filesize",
        MAX_BODY_BYTES_ARG,
    ]);
    command.args([
        "--proto",
        "=http,https",
        "--max-time",
        &timeout_secs.to_string(),
    ]);
    command.arg("--dump-header").arg(header_file.path());
    command.arg("--output").arg(body_file.path());
    command.args(["-X", method]);
    command
        .arg("-H")
        .arg(format!("@{}", request_headers.path().display()));
    let payload = body
        .map(|_| tempfile::NamedTempFile::new())
        .transpose()
        .map_err(|error| error.to_string())?;
    if let (Some(text), Some(file)) = (body, payload.as_ref()) {
        fs::write(file.path(), text).map_err(|error| error.to_string())?;
        command
            .arg("--data-binary")
            .arg(format!("@{}", file.path().display()));
    }
    command.arg(parsed.as_str());
    let output = command
        .output()
        .map_err(|error| tr!("无法调用 curl：{error}", error = error))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            tr!("请求失败：{url}", url = url)
        } else {
            detail
        });
    }
    let raw_headers = fs::read(header_file.path()).map_err(|error| error.to_string())?;
    let raw_body = fs::read(body_file.path()).map_err(|error| error.to_string())?;
    if raw_body.len() > MAX_BODY_BYTES {
        return Err(tr!("响应过大"));
    }
    let header_text = String::from_utf8_lossy(&raw_headers).to_string();
    // 跟随重定向时会有多段响应头，只取最后一段。
    let last = header_text
        .split("\r\n\r\n")
        .filter(|block| block.trim_start().starts_with("HTTP/"))
        .last()
        .unwrap_or("");
    let status = last
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let headers = last
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            Some((key.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    Ok(Response {
        status,
        headers,
        body: String::from_utf8_lossy(&raw_body).to_string(),
    })
}

pub fn request_stream(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_secs: u32,
) -> Result<StreamResponse, String> {
    let parsed = parse_http_url(url)?;
    let payload = body
        .map(|_| tempfile::NamedTempFile::new())
        .transpose()
        .map_err(|error| error.to_string())?;
    if let (Some(text), Some(file)) = (body, payload.as_ref()) {
        fs::write(file.path(), text).map_err(|error| error.to_string())?;
    }
    let request_headers = curl_header_file(headers)?;
    let mut command = crate::process::command("curl");
    apply_system_proxy_env(&mut command, &parsed);
    command.args([
        "--silent",
        "--show-error",
        "--no-buffer",
        "--include",
        // 走 HTTP 代理时，CONNECT 的 200 响应头会被误当成上游响应头
        "--suppress-connect-headers",
        "--max-time",
        &timeout_secs.to_string(),
        "--proto",
        "=http,https",
        "-X",
        method,
    ]);
    command
        .arg("-H")
        .arg(format!("@{}", request_headers.path().display()));
    if let Some(file) = payload.as_ref() {
        command
            .arg("--data-binary")
            .arg(format!("@{}", file.path().display()));
    }
    command.arg(parsed.as_str());
    // stderr 没人读，接管道会在 curl 写满 64KB 后把它卡住
    command.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| tr!("无法调用 curl：{error}", error = error))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(tr!("无法读取上游响应"));
    };
    let mut reader = BufReader::new(stdout);
    match read_stream_head(&mut reader) {
        Ok((status, response_headers)) => Ok(StreamResponse {
            status,
            headers: response_headers,
            reader,
            child,
            _payload: payload,
            _headers: request_headers,
        }),
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(error)
        }
    }
}

fn read_stream_head(
    reader: &mut BufReader<ChildStdout>,
) -> Result<(u16, Vec<(String, String)>), String> {
    let mut status_line = String::new();
    reader
        .by_ref()
        .take(MAX_HEADER_LINE_BYTES)
        .read_line(&mut status_line)
        .map_err(|error| error.to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| tr!("上游响应头无效：{status}", status = status_line.trim()))?;
    let mut response_headers = Vec::new();
    loop {
        let mut line = String::new();
        reader
            .by_ref()
            .take(MAX_HEADER_LINE_BYTES)
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            response_headers.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    Ok((status, response_headers))
}

fn env_has_proxy() -> bool {
    [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ]
    .iter()
    .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// 进程没设代理环境变量时，把系统代理传给 curl 子进程。
fn apply_system_proxy_env(command: &mut Command, url: &url::Url) {
    if env_has_proxy() {
        return;
    }
    #[cfg(target_os = "macos")]
    if let Some(proxy) = macos_system_proxy().and_then(|settings| settings.proxy_for(url)) {
        command.args(["--proxy", &proxy]);
        return;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = url;
    let Some(proxy) = windows_system_proxy() else {
        return;
    };
    command.env("HTTP_PROXY", &proxy);
    command.env("HTTPS_PROXY", &proxy);
    command.env("ALL_PROXY", &proxy);
}

fn windows_system_proxy() -> Option<String> {
    #[cfg(windows)]
    {
        static PROXY: OnceLock<Option<String>> = OnceLock::new();
        PROXY.get_or_init(read_windows_internet_proxy).clone()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn read_windows_internet_proxy() -> Option<String> {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let enabled = reg_query_value(KEY, "ProxyEnable")?;
    if !enabled.contains("0x1") && enabled.trim() != "1" {
        return None;
    }
    let server = reg_query_value(KEY, "ProxyServer")?;
    normalize_proxy_server(&server)
}

#[cfg(windows)]
fn reg_query_value(key: &str, name: &str) -> Option<String> {
    let output = crate::process::command("reg")
        .args(["query", key, "/v", name])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    // REG_SZ / REG_DWORD 行形如：`    ProxyServer    REG_SZ    127.0.0.1:7890`
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            let key = parts.next()?;
            if !key.eq_ignore_ascii_case(name) {
                return None;
            }
            let _kind = parts.next()?;
            let value = parts.collect::<Vec<_>>().join(" ");
            (!value.is_empty()).then_some(value)
        })
}

#[cfg(any(windows, test))]
fn normalize_proxy_server(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    // `host:port` 或 `http=host:port;https=host:port`
    let candidate = raw
        .split(';')
        .find_map(|part| {
            let part = part.trim();
            part.strip_prefix("https=")
                .or_else(|| part.strip_prefix("http="))
                .or_else(|| (!part.contains('=')).then_some(part))
        })?
        .trim();
    if candidate.is_empty() {
        return None;
    }
    if candidate.contains("://") {
        Some(candidate.to_string())
    } else {
        Some(format!("http://{candidate}"))
    }
}

#[cfg(target_os = "macos")]
fn macos_system_proxy() -> Option<MacosProxy> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    // 用户可能在应用运行中开关代理，缓存只保留几秒
    const TTL: Duration = Duration::from_secs(5);
    static CACHE: Mutex<Option<(Instant, Option<MacosProxy>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((read_at, proxy)) = cache.as_ref() {
        if read_at.elapsed() < TTL {
            return proxy.clone();
        }
    }
    let proxy = crate::process::command("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| MacosProxy::parse(&String::from_utf8_lossy(&output.stdout)));
    *cache = Some((Instant::now(), proxy.clone()));
    proxy
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug)]
struct MacosProxy {
    http: Option<String>,
    https: Option<String>,
    exceptions: Vec<String>,
    exclude_simple_hostnames: bool,
}

#[cfg(any(target_os = "macos", test))]
impl MacosProxy {
    /// 解析 `scutil --proxy` 的输出，只取顶层字典。
    fn parse(text: &str) -> Option<Self> {
        let mut values = std::collections::HashMap::new();
        let mut exceptions = Vec::new();
        let mut depth = 0usize;
        let mut in_exceptions = false;
        for line in text.lines().map(str::trim) {
            if line == "}" {
                depth = depth.saturating_sub(1);
                if depth == 1 {
                    in_exceptions = false;
                }
                continue;
            }
            let entry = line.split_once(" : ");
            if line.ends_with('{') {
                in_exceptions = depth == 1 && entry.is_some_and(|(key, _)| key == "ExceptionsList");
                depth += 1;
                continue;
            }
            let Some((key, value)) = entry else {
                continue;
            };
            let value = value.trim();
            if depth == 1 {
                values.insert(key, value);
            } else if depth == 2 && in_exceptions && !value.is_empty() {
                exceptions.push(value.to_ascii_lowercase());
            }
        }
        let enabled = |key: &str| values.get(key) == Some(&"1");
        let endpoint = |kind: &str, scheme: &str| -> Option<String> {
            if !enabled(&format!("{kind}Enable")) {
                return None;
            }
            let host = values.get(format!("{kind}Proxy").as_str())?.trim();
            let port: u16 = values.get(format!("{kind}Port").as_str())?.parse().ok()?;
            if host.is_empty() || port == 0 {
                return None;
            }
            if host.contains(':') && !host.starts_with('[') {
                Some(format!("{scheme}://[{host}]:{port}"))
            } else {
                Some(format!("{scheme}://{host}:{port}"))
            }
        };
        let socks = endpoint("SOCKS", "socks5h");
        let http = endpoint("HTTP", "http").or_else(|| socks.clone());
        let https = endpoint("HTTPS", "http").or(socks);
        if http.is_none() && https.is_none() {
            return None;
        }
        Some(Self {
            http,
            https,
            exceptions,
            exclude_simple_hostnames: enabled("ExcludeSimpleHostnames"),
        })
    }

    fn proxy_for(&self, url: &url::Url) -> Option<String> {
        use std::net::IpAddr;
        let host = url.host()?;
        let ip = match host {
            url::Host::Ipv4(ip) => Some(IpAddr::V4(ip)),
            url::Host::Ipv6(ip) => Some(IpAddr::V6(ip)),
            url::Host::Domain(_) => None,
        };
        let name = url
            .host_str()?
            .trim_matches(['[', ']'])
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let simple = ip.is_none() && !name.contains('.');
        if ip.is_some_and(|ip| ip.is_loopback() || ip.is_unspecified())
            || name == "localhost"
            || name.ends_with(".localhost")
            || (self.exclude_simple_hostnames && simple)
        {
            return None;
        }
        let excluded = self.exceptions.iter().any(|rule| {
            if rule == "<local>" {
                simple
            } else if let Some(suffix) = rule.strip_prefix('*') {
                name.ends_with(suffix)
            } else if let Some((network, prefix)) = rule.split_once('/') {
                ip.is_some_and(|ip| in_cidr(ip, network, prefix))
            } else {
                name == *rule
            }
        });
        if excluded {
            return None;
        }
        if url.scheme() == "https" {
            self.https.clone()
        } else {
            self.http.clone()
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn in_cidr(ip: std::net::IpAddr, network: &str, prefix: &str) -> bool {
    use std::net::{IpAddr, Ipv4Addr};
    let Ok(prefix) = prefix.parse::<u32>() else {
        return false;
    };
    // macOS 允许 `169.254/16` 这种省略写法
    let network = network.parse::<IpAddr>().ok().or_else(|| {
        let mut octets = [0u8; 4];
        for (index, part) in network.split('.').enumerate() {
            *octets.get_mut(index)? = part.parse().ok()?;
        }
        Some(IpAddr::V4(Ipv4Addr::from(octets)))
    });
    match (ip, network) {
        (IpAddr::V4(ip), Some(IpAddr::V4(network))) if prefix <= 32 => {
            let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
            u32::from(ip) & mask == u32::from(network) & mask
        }
        (IpAddr::V6(ip), Some(IpAddr::V6(network))) if prefix <= 128 => {
            let mask = u128::MAX.checked_shl(128 - prefix).unwrap_or(0);
            u128::from(ip) & mask == u128::from(network) & mask
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_proxy_server, MacosProxy};

    const SCUTIL: &str = "<dictionary> {
  ExceptionsList : <array> {
    0 : 127.0.0.1
    1 : 192.168.0.0/16
    2 : 169.254/16
    3 : *.local
    4 : <local>
  }
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7891
  HTTPSProxy : 127.0.0.1
  __SCOPED__ : <dictionary> {
    en0 : <dictionary> {
      HTTPSPort : 1
    }
  }
}";

    #[test]
    fn macos_proxy_follows_scheme_and_exceptions() {
        let proxy = MacosProxy::parse(SCUTIL).unwrap();
        let pick = |url: &str| proxy.proxy_for(&url::Url::parse(url).unwrap());
        assert_eq!(
            pick("https://chatgpt.com/backend-api/wham/usage").as_deref(),
            Some("http://127.0.0.1:7891")
        );
        assert_eq!(
            pick("http://example.com").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        for local in [
            "http://127.0.0.1:3000",
            "http://localhost:3000",
            "http://[::1]:3000",
            "http://192.168.1.2",
            "http://169.254.1.1",
            "http://nas.local",
            "http://intranet",
        ] {
            assert_eq!(pick(local), None, "{local}");
        }
    }

    #[test]
    fn macos_proxy_falls_back_to_socks_or_none() {
        let socks =
            "<dictionary> {\n  SOCKSEnable : 1\n  SOCKSPort : 1080\n  SOCKSProxy : 127.0.0.1\n}";
        let url = url::Url::parse("https://example.com").unwrap();
        assert_eq!(
            MacosProxy::parse(socks).unwrap().proxy_for(&url).as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );
        assert!(MacosProxy::parse("<dictionary> {\n  HTTPEnable : 0\n}").is_none());
    }

    #[test]
    fn normalizes_simple_and_per_scheme_proxy() {
        assert_eq!(
            normalize_proxy_server("127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            normalize_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            normalize_proxy_server("http://127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
    }
}

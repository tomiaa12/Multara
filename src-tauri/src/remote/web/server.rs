//! 网页访问监听：accept → 网段校验 → （可选 TLS）→ HTTP 保活循环 → 按路径分发；
//! `/__multara/ws` 升级后交给 `socket`。

use std::{
    io::{BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

use rustls::{ServerConfig, ServerConnection, StreamOwned};
use tauri::{Emitter, Manager};

#[cfg(not(debug_assertions))]
use super::assets;
use super::{
    http::{
        self, Request, Response, STATUS_FORBIDDEN, STATUS_METHOD_NOT_ALLOWED, STATUS_MISDIRECTED,
        STATUS_NOT_FOUND, STATUS_UNAVAILABLE,
    },
    pair, session, socket, WebCtx,
};
use crate::database::AppState;
use crate::remote::{frame, network};

const ACCEPT_POLL: Duration = Duration::from_millis(200);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const KEEP_ALIVE_IDLE: Duration = Duration::from_secs(10);
/// 同时处理的 TCP 连接上限（含 WebSocket 与配对长轮询），防止被刷满线程。
const MAX_CONNECTIONS: usize = 128;
const MAX_REQUESTS_PER_CONNECTION: usize = 200;
const API_PREFIX: &str = "/__multara/";
const SESSION_PATH: &str = "/__multara/session";
const PAIR_PATH: &str = "/__multara/pair";
const LOGOUT_PATH: &str = "/__multara/logout";
const WS_PATH: &str = "/__multara/ws";

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

struct ActiveGuard;

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

pub enum WebStream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl WebStream {
    fn tcp(&self) -> &TcpStream {
        match self {
            WebStream::Plain(stream) => stream,
            WebStream::Tls(stream) => &stream.sock,
        }
    }

    fn close(&mut self) {
        if let WebStream::Tls(stream) = self {
            stream.conn.send_close_notify();
            let _ = stream.conn.complete_io(&mut stream.sock);
        }
        let _ = self.tcp().shutdown(Shutdown::Both);
    }
}

impl Read for WebStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            WebStream::Plain(stream) => stream.read(buf),
            WebStream::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for WebStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            WebStream::Plain(stream) => stream.write(buf),
            WebStream::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            WebStream::Plain(stream) => stream.flush(),
            WebStream::Tls(stream) => stream.flush(),
        }
    }
}

pub fn accept_loop(ctx: Arc<WebCtx>, socket: TcpListener, tls: Option<Arc<ServerConfig>>) {
    while !ctx.stop.load(Ordering::SeqCst) {
        match socket.accept() {
            Ok((stream, peer)) => {
                let (allowed, cidr) = ctx
                    .app
                    .state::<AppState>()
                    .lock_db()
                    .map(|db| network::check(&db, peer.ip()))
                    .unwrap_or((false, None));
                if !allowed {
                    drop(stream);
                    network::record(peer.ip(), cidr, false, None);
                    let _ = ctx.app.emit(network::CONNECTIONS_CHANGED_EVENT, ());
                    continue;
                }
                if ACTIVE.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    ACTIVE.fetch_sub(1, Ordering::SeqCst);
                    drop(stream);
                    continue;
                }
                let guard = ActiveGuard;
                let ctx = Arc::clone(&ctx);
                let tls = tls.clone();
                let _ = thread::Builder::new()
                    .name("multara-web-conn".into())
                    .spawn(move || {
                        let _guard = guard;
                        if let Err(error) = handle_connection(&ctx, stream, peer, tls) {
                            crate::diag::write(&format!("web connection {peer} ended: {error}"));
                        }
                    });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL)
            }
            Err(error) => {
                crate::diag::write(&format!("web accept failed: {error}"));
                thread::sleep(ACCEPT_POLL);
            }
        }
    }
}

fn open_stream(mut tcp: TcpStream, tls: Option<Arc<ServerConfig>>) -> Result<WebStream, String> {
    tcp.set_nonblocking(false)
        .map_err(|error| error.to_string())?;
    tcp.set_nodelay(true).ok();
    tcp.set_read_timeout(Some(HANDSHAKE_TIMEOUT))
        .map_err(|error| error.to_string())?;
    tcp.set_write_timeout(Some(frame::WRITE_TIMEOUT))
        .map_err(|error| error.to_string())?;
    let Some(config) = tls else {
        return Ok(WebStream::Plain(tcp));
    };
    let mut connection = ServerConnection::new(config).map_err(|error| error.to_string())?;
    while connection.is_handshaking() {
        connection
            .complete_io(&mut tcp)
            .map_err(|error| error.to_string())?;
    }
    Ok(WebStream::Tls(Box::new(StreamOwned::new(connection, tcp))))
}

fn handle_connection(
    ctx: &WebCtx,
    tcp: TcpStream,
    peer: SocketAddr,
    tls: Option<Arc<ServerConfig>>,
) -> Result<(), String> {
    let mut reader = BufReader::new(open_stream(tcp, tls)?);
    for served in 0..MAX_REQUESTS_PER_CONNECTION {
        if served > 0 {
            let _ = reader
                .get_ref()
                .tcp()
                .set_read_timeout(Some(KEEP_ALIVE_IDLE));
        }
        let request = match http::read_request(&mut reader) {
            Ok(Some(request)) => request,
            Ok(None) => break,
            Err(code) => {
                let _ = http::write_response(
                    reader.get_mut(),
                    &Response::status(code),
                    "",
                    false,
                    false,
                );
                break;
            }
        };
        let host = request.header("host").unwrap_or_default().to_string();
        if ctx.stop.load(Ordering::SeqCst) {
            let _ = http::write_response(
                reader.get_mut(),
                &Response::status(STATUS_UNAVAILABLE),
                &host,
                false,
                false,
            );
            break;
        }
        if !http::host_allowed(&host, ctx.port, ctx.https, &ctx.allowed_addresses()) {
            let _ = http::write_response(
                reader.get_mut(),
                &Response::status(STATUS_MISDIRECTED),
                &host,
                false,
                false,
            );
            break;
        }
        if request.path == "/__multara/device-hub"
            || request.path.starts_with("/__multara/device-hub/")
        {
            let local = peer.ip().is_loopback();
            let paired = session::current(ctx, &request)
                .ok()
                .is_some_and(|current| matches!(current, session::Session::Paired(_)));
            if !local && !paired {
                let _ = http::write_response(
                    reader.get_mut(),
                    &Response::status(STATUS_FORBIDDEN),
                    &host,
                    false,
                    false,
                );
                break;
            }
            let path = request
                .target
                .strip_prefix("/__multara/device-hub")
                .filter(|path| !path.is_empty())
                .unwrap_or("/");
            let _ = reader.get_ref().tcp().set_read_timeout(None);
            let _ = reader.get_ref().tcp().set_write_timeout(None);
            let mut stream = reader.into_inner();
            let _ = crate::device_hub::write_proxy(
                &mut stream,
                &request.method,
                path,
                request.header("content-type"),
                &request.body,
            );
            stream.close();
            return Ok(());
        }
        if request.path == WS_PATH && request.method == "GET" {
            if !http::origin_allowed(request.header("origin"), &host, ctx.https) {
                let _ = http::write_response(
                    reader.get_mut(),
                    &Response::status(STATUS_FORBIDDEN),
                    &host,
                    false,
                    false,
                );
                break;
            }
            let _ = reader
                .get_ref()
                .tcp()
                .set_read_timeout(Some(frame::READ_POLL));
            let leftover = reader.buffer().to_vec();
            if let Err((response, mut stream)) =
                socket::serve(ctx, &request, reader.into_inner(), leftover, peer)
            {
                let _ = http::write_response(&mut stream, &response, &host, false, false);
                stream.close();
            }
            return Ok(());
        }
        let keep_alive = request.keep_alive() && served + 1 < MAX_REQUESTS_PER_CONNECTION;
        let response = route(ctx, &request, &host, peer);
        http::write_response(
            reader.get_mut(),
            &response,
            &host,
            keep_alive,
            request.method == "HEAD",
        )
        .map_err(|error| error.to_string())?;
        if !keep_alive {
            break;
        }
    }
    reader.into_inner().close();
    Ok(())
}

fn route(ctx: &WebCtx, request: &Request, host: &str, peer: SocketAddr) -> Response {
    let is_read = matches!(request.method.as_str(), "GET" | "HEAD");
    let path = request.path.as_str();
    match path {
        SESSION_PATH if is_read => session::handle(ctx, request),
        PAIR_PATH | LOGOUT_PATH if request.method == "POST" => {
            if !http::origin_allowed(request.header("origin"), host, ctx.https)
                || !request.is_json()
            {
                return Response::status(STATUS_FORBIDDEN);
            }
            if path == PAIR_PATH {
                pair::handle(ctx, request, peer)
            } else {
                session::logout(ctx, request)
            }
        }
        _ if path.starts_with("/ext/") => {
            match crate::extension::site::proxy(&request.method, path, &request.body) {
                Some((status, content_type, body)) => Response {
                    content_type: Some(content_type),
                    body,
                    ..Response::status(status)
                },
                None => Response::status(STATUS_NOT_FOUND),
            }
        }
        _ if path.starts_with(API_PREFIX) => Response::status(STATUS_NOT_FOUND),
        _ if is_read => frontend(ctx, request),
        _ => Response::status(STATUS_METHOD_NOT_ALLOWED),
    }
}

#[cfg(debug_assertions)]
fn frontend(_ctx: &WebCtx, request: &Request) -> Response {
    super::dev_proxy::forward(&request.target)
}

#[cfg(not(debug_assertions))]
fn frontend(ctx: &WebCtx, request: &Request) -> Response {
    assets::serve(ctx, &request.path)
}

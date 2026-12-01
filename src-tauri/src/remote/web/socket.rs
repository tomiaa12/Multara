//! `GET /__multara/ws`：Cookie 鉴权后构造 `Conn` 登记进 `server::CONNS`，
//! 文本消息即 `Frame` 的 JSON，与 Multara 控制端协议一致。每连接一个读线程 + 一个写线程。

use std::{
    io::{ErrorKind, Read, Write},
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc, Mutex, PoisonError,
    },
    thread,
    time::Instant,
};

use tauri::{Emitter, Manager};

use super::{
    http::{Request, Response, STATUS_BAD_REQUEST},
    session::{self, Session},
    WebCtx,
};
use crate::database::AppState;
use crate::net::ws::{self as proto, FrameError};
use crate::remote::{
    frame::{self, Frame, LoopEnd},
    network, server,
};

pub const CLOSE_GOING_AWAY: u16 = 1001;
pub const CLOSE_PROTOCOL_ERROR: u16 = 1002;
pub const CLOSE_TOO_BIG: u16 = 1009;
pub const CLOSE_UNPAIRED: u16 = 4401;
pub const CLOSE_REVOKED: u16 = 4403;
pub const CLOSE_RATE_LIMITED: u16 = 4429;
/// 同一设备同时打开的网页连接上限（多个标签页）；超过的新连接以 4429 关闭。
const MAX_SOCKETS_PER_DEVICE: usize = 4;
const READ_CHUNK: usize = 64 * 1024;

type Shared<S> = Arc<Mutex<S>>;

fn lock<S>(stream: &Shared<S>) -> std::sync::MutexGuard<'_, S> {
    stream.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write_ws<S: Write>(stream: &Shared<S>, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut guard = lock(stream);
    guard.write_all(&proto::encode_frame(opcode, payload, false))?;
    guard.flush()
}

fn write_frame<S: Write>(stream: &Shared<S>, frame: &Frame) -> std::io::Result<()> {
    let text = serde_json::to_vec(frame).map_err(std::io::Error::other)?;
    write_ws(stream, proto::OP_TEXT, &text)
}

pub fn close<S: Write>(stream: &Shared<S>, code: u16, reason: &str) {
    let _ = write_ws(stream, proto::OP_CLOSE, &proto::close_payload(code, reason));
}

/// 读写循环。`stop_reason` 返回 Some 时发关闭帧结束；浏览器应用层心跳 `{"t":"ping"}` 回 `pong`，
/// `IDLE_TIMEOUT` 内没有任何消息即断开。调用前底层流须已设置 `frame::READ_POLL` 读超时。
pub fn pump<S: Read + Write + Send + 'static>(
    stream: S,
    leftover: Vec<u8>,
    outbound: Receiver<Frame>,
    stop_reason: impl Fn() -> Option<(u16, &'static str)>,
    mut on_frame: impl FnMut(Frame) -> Option<Frame>,
) -> LoopEnd {
    let stream: Shared<S> = Arc::new(Mutex::new(stream));
    let finished = Arc::new(AtomicBool::new(false));
    let write_failed = Arc::new(AtomicBool::new(false));
    let writer = {
        let stream = Arc::clone(&stream);
        let finished = Arc::clone(&finished);
        let write_failed = Arc::clone(&write_failed);
        thread::Builder::new()
            .name("multara-web-ws-write".into())
            .spawn(move || loop {
                match outbound.recv_timeout(frame::READ_POLL) {
                    Ok(frame) => {
                        if write_frame(&stream, &frame).is_err() {
                            write_failed.store(true, Ordering::SeqCst);
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) if !finished.load(Ordering::SeqCst) => {}
                    Err(_) => break,
                }
            })
    };
    let Ok(writer) = writer else {
        return LoopEnd::Error("spawn writer failed".into());
    };
    let mut buffer = leftover;
    let mut chunk = vec![0u8; READ_CHUNK];
    let mut last_received = Instant::now();
    let end = loop {
        if let Some((code, reason)) = stop_reason() {
            close(&stream, code, reason);
            break LoopEnd::Stopped;
        }
        if write_failed.load(Ordering::SeqCst) {
            break LoopEnd::Error("write failed".into());
        }
        match proto::take_client_frame(&mut buffer, frame::MAX_FRAME_BYTES) {
            Ok(Some(message)) => {
                last_received = Instant::now();
                match message.opcode {
                    proto::OP_TEXT => match serde_json::from_slice::<Frame>(&message.payload) {
                        Ok(Frame::Ping) => {
                            if let Err(error) = write_frame(&stream, &Frame::Pong) {
                                break LoopEnd::Error(error.to_string());
                            }
                        }
                        Ok(Frame::Pong) => {}
                        Ok(request) => {
                            if let Some(reply) = on_frame(request) {
                                if let Err(error) = write_frame(&stream, &reply) {
                                    break LoopEnd::Error(error.to_string());
                                }
                            }
                        }
                        Err(_) => {
                            close(&stream, CLOSE_PROTOCOL_ERROR, "bad frame");
                            break LoopEnd::Error("bad frame".into());
                        }
                    },
                    proto::OP_CLOSE => {
                        let code = message
                            .payload
                            .get(..2)
                            .map_or(proto::CLOSE_NORMAL, |bytes| {
                                u16::from_be_bytes([bytes[0], bytes[1]])
                            });
                        close(&stream, code, "");
                        break LoopEnd::Closed;
                    }
                    proto::OP_PING => {
                        if let Err(error) = write_ws(&stream, proto::OP_PONG, &message.payload) {
                            break LoopEnd::Error(error.to_string());
                        }
                    }
                    _ => {}
                }
                continue;
            }
            Ok(None) => {}
            Err(error) => {
                let code = if error == FrameError::TooLarge {
                    CLOSE_TOO_BIG
                } else {
                    CLOSE_PROTOCOL_ERROR
                };
                close(&stream, code, "");
                break LoopEnd::Error(format!("{error:?}"));
            }
        }
        let read = lock(&stream).read(&mut chunk);
        match read {
            Ok(0) => break LoopEnd::Closed,
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(error) => break LoopEnd::Error(error.to_string()),
        }
        if last_received.elapsed() >= frame::IDLE_TIMEOUT {
            break LoopEnd::Timeout;
        }
    };
    finished.store(true, Ordering::SeqCst);
    let _ = writer.join();
    end
}

fn reject<S: Read + Write>(mut stream: S, client_key: &str, code: u16, reason: &str) {
    if stream
        .write_all(proto::upgrade_response(client_key).as_bytes())
        .is_err()
    {
        return;
    }
    let _ = stream.write_all(&proto::encode_frame(
        proto::OP_CLOSE,
        &proto::close_payload(code, reason),
        false,
    ));
    let _ = stream.flush();
}

fn sockets_of(device_id: &str) -> usize {
    server::conns()
        .values()
        .filter(|conn| conn.is_web() && conn.device_id().as_deref() == Some(device_id))
        .count()
}

/// 升级并运行连接；调用方已校验 Host / Origin。请求本身不合法时返回 HTTP 错误响应。
pub fn serve<S: Read + Write + Send + 'static>(
    ctx: &WebCtx,
    request: &Request,
    mut stream: S,
    leftover: Vec<u8>,
    peer: SocketAddr,
) -> Result<(), (Response, S)> {
    let key = request.header("sec-websocket-key").map(str::to_string);
    let version_ok = request.header("sec-websocket-version") == Some("13");
    let Some(key) = key.filter(|_| request.is_websocket_upgrade() && version_ok) else {
        return Err((Response::status(STATUS_BAD_REQUEST), stream));
    };
    let device = match session::current(ctx, request) {
        Ok(Session::Paired(device)) => device,
        Ok(Session::Expired(_)) => {
            reject(stream, &key, CLOSE_UNPAIRED, "expired");
            return Ok(());
        }
        _ => {
            reject(stream, &key, CLOSE_UNPAIRED, "unpaired");
            return Ok(());
        }
    };
    if sockets_of(&device.id) >= MAX_SOCKETS_PER_DEVICE {
        reject(stream, &key, CLOSE_RATE_LIMITED, "too many connections");
        return Ok(());
    }
    if stream
        .write_all(proto::upgrade_response(&key).as_bytes())
        .and_then(|()| stream.flush())
        .is_err()
    {
        return Ok(());
    }
    let address = format!("{}:{}", peer.ip().to_canonical(), peer.port());
    let cidr = ctx
        .app
        .state::<AppState>()
        .lock_db()
        .ok()
        .and_then(|db| network::check(&db, peer.ip()).1);
    network::record(peer.ip(), cidr, true, Some(device.name.clone()));
    let _ = ctx.app.emit(network::CONNECTIONS_CHANGED_EVENT, ());
    let (sender, outbound) = mpsc::channel();
    let conn = Arc::new(server::Conn::new(
        address.clone(),
        device.fingerprint.clone(),
        Some(device.id.clone()),
        sender,
        ctx.transport(),
    ));
    server::conns().insert(conn.id, Arc::clone(&conn));
    server::on_device_online(&ctx.app, &device.id, &address);
    let end = pump(
        stream,
        leftover,
        outbound,
        || {
            if ctx.stop.load(Ordering::SeqCst) {
                Some((CLOSE_GOING_AWAY, "web access disabled"))
            } else if conn.stopped() {
                Some((CLOSE_REVOKED, "revoked"))
            } else {
                None
            }
        },
        |frame| server::dispatch(&ctx.app, &conn, frame),
    );
    server::conns().remove(&conn.id);
    server::on_device_offline(&ctx.app, &device.id, &end);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::web::http;
    use serde_json::json;
    use std::io::BufReader;
    use std::net::{TcpListener, TcpStream};

    fn read_message(client: &mut TcpStream, buffer: &mut Vec<u8>) -> proto::WsFrame {
        let mut chunk = [0u8; 4096];
        loop {
            if let Some((consumed, frame)) = proto::parse_frame(buffer, usize::MAX, false).unwrap()
            {
                buffer.drain(..consumed);
                return frame;
            }
            let read = client.read(&mut chunk).unwrap();
            assert!(read > 0, "server closed early");
            buffer.extend_from_slice(&chunk[..read]);
        }
    }

    fn send(client: &mut TcpStream, frame: &Frame) {
        let text = serde_json::to_vec(frame).unwrap();
        client
            .write_all(&proto::encode_frame(proto::OP_TEXT, &text, true))
            .unwrap();
    }

    /// 真实 TCP：HTTP 升级 → WebSocket 收发 Frame JSON → 应用层心跳 → 主机侧停止时收到 4403。
    #[test]
    fn upgrades_and_exchanges_frames_over_tcp() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = Arc::clone(&stop);
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(frame::READ_POLL)).unwrap();
            let mut reader = BufReader::new(stream);
            let request = loop {
                if let Some(request) = http::read_request(&mut reader).unwrap() {
                    break request;
                }
            };
            assert!(request.is_websocket_upgrade());
            let key = request.header("sec-websocket-key").unwrap().to_string();
            let leftover = reader.buffer().to_vec();
            let mut stream = reader.into_inner();
            stream
                .write_all(proto::upgrade_response(&key).as_bytes())
                .unwrap();
            let (_sender, outbound) = mpsc::channel::<Frame>();
            pump(
                stream,
                leftover,
                outbound,
                || {
                    server_stop
                        .load(Ordering::SeqCst)
                        .then_some((CLOSE_REVOKED, "revoked"))
                },
                |frame| match frame {
                    Frame::Req { id, cmd, .. } if cmd == "remote.hello" => {
                        Some(Frame::ok(id, json!({ "hostName": "h" })))
                    }
                    _ => None,
                },
            )
        });
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut buffer =
            proto::client_handshake(&mut client, "127.0.0.1", port, "/__multara/ws").unwrap();
        send(
            &mut client,
            &Frame::Req {
                id: 7,
                cmd: "remote.hello".into(),
                args: json!({}),
                approval: None,
            },
        );
        let reply: Frame =
            serde_json::from_slice(&read_message(&mut client, &mut buffer).payload).unwrap();
        assert!(matches!(
            reply,
            Frame::Res {
                id: 7,
                ok: true,
                ..
            }
        ));
        client
            .write_all(&proto::encode_frame(
                proto::OP_TEXT,
                br#"{"t":"ping"}"#,
                true,
            ))
            .unwrap();
        let pong = read_message(&mut client, &mut buffer);
        assert_eq!(pong.payload, br#"{"t":"pong"}"#);
        stop.store(true, Ordering::SeqCst);
        let closing = read_message(&mut client, &mut buffer);
        assert_eq!(closing.opcode, proto::OP_CLOSE);
        assert_eq!(
            u16::from_be_bytes([closing.payload[0], closing.payload[1]]),
            CLOSE_REVOKED
        );
        assert!(matches!(server.join().unwrap(), LoopEnd::Stopped));
    }
}

//! 一个只覆盖飞书长连接所需子集的同步 WebSocket 客户端。
//!
//! 不引入 tokio，也不依赖额外的 WebSocket crate：握手与帧编解码在 `crate::net::ws`，
//! TLS 在这里完成。读循环同时负责应用层心跳，因此同一连接只有一个写者。

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Once;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use rustls_platform_verifier::ConfigVerifierExt;

use crate::net::ws::{self as proto, FrameError, WsFrame};

const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

pub enum WsError {
    /// 这一段没有读到完整帧，调用方可以继续循环（也用来触发心跳）。
    Timeout,
    Closed(String),
}

pub struct WsConn {
    stream: StreamOwned<ClientConnection, TcpStream>,
    buffer: Vec<u8>,
    fragments: Vec<u8>,
    pending: Option<u8>,
}

impl WsConn {
    pub fn connect(url: &str, timeout: Duration) -> Result<WsConn, String> {
        let parsed =
            url::Url::parse(url).map_err(|error| tr!("长连接地址无效：{error}", error = error))?;
        if parsed.scheme() != "wss" {
            return Err(tr!("长连接只支持 wss"));
        }
        let host = parsed
            .host_str()
            .ok_or_else(|| tr!("长连接地址缺少主机"))?
            .to_string();
        let port = parsed.port_or_known_default().unwrap_or(443);
        let mut path = parsed.path().to_string();
        if path.is_empty() {
            path.push('/');
        }
        if let Some(query) = parsed.query() {
            path.push('?');
            path.push_str(query);
        }

        let mut addrs = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|error| tr!("无法解析长连接主机：{error}", error = error))?;
        let address = addrs.next().ok_or_else(|| tr!("长连接主机没有可用地址"))?;
        let tcp = TcpStream::connect_timeout(&address, timeout)
            .map_err(|error| tr!("连接长连接网关失败：{error}", error = error))?;
        let _ = tcp.set_nodelay(true);
        tcp.set_read_timeout(Some(Duration::from_secs(15)))
            .map_err(|error| error.to_string())?;
        tcp.set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(|error| error.to_string())?;

        let config = rustls_config()?;
        let server_name =
            ServerName::try_from(host.clone()).map_err(|_| tr!("无效的 TLS 主机名"))?;
        let connection =
            ClientConnection::new(config, server_name).map_err(|error| error.to_string())?;
        let mut stream = StreamOwned {
            conn: connection,
            sock: tcp,
        };
        // 先完成 TLS 握手，再发 Upgrade，错误信息更清晰。
        while stream.conn.is_handshaking() {
            stream
                .conn
                .complete_io(&mut stream.sock)
                .map_err(|error| tr!("TLS 握手失败：{error}", error = error))?;
        }
        // 网关经常把第一条 Hello 跟 101 响应打在同一个包里。读过响应头的字节要留住，
        // 否则登录帧被丢掉，对端会直接掐掉连接。
        let leftover = proto::client_handshake(&mut stream, &host, port, &path)?;
        let _ = stream.sock.set_read_timeout(Some(Duration::from_secs(2)));
        Ok(WsConn {
            stream,
            buffer: leftover,
            fragments: Vec::new(),
            pending: None,
        })
    }

    pub fn send_binary(&mut self, payload: &[u8]) -> Result<(), String> {
        self.write_frame(proto::OP_BINARY, payload)
    }

    pub fn send_text(&mut self, payload: &str) -> Result<(), String> {
        self.write_frame(proto::OP_TEXT, payload.as_bytes())
    }

    pub fn send_pong(&mut self, payload: &[u8]) -> Result<(), String> {
        self.write_frame(proto::OP_PONG, payload)
    }

    pub fn send_close(&mut self) {
        let _ = self.write_frame(
            proto::OP_CLOSE,
            &proto::close_payload(proto::CLOSE_NORMAL, ""),
        );
    }

    /// 读下一条完整的二进制消息。控制帧在内部处理（ping 直接回 pong）。
    pub fn read_binary(&mut self) -> Result<Vec<u8>, WsError> {
        loop {
            if let Some(frame) = self.take_frame()? {
                match frame.opcode {
                    proto::OP_CONTINUATION => {
                        self.fragments.extend_from_slice(&frame.payload);
                        if frame.fin {
                            let data = std::mem::take(&mut self.fragments);
                            return Ok(data);
                        }
                    }
                    proto::OP_TEXT | proto::OP_BINARY => {
                        if frame.fin {
                            let _ = self.pending.take();
                            return Ok(frame.payload);
                        }
                        self.fragments = frame.payload;
                        self.pending = Some(frame.opcode);
                    }
                    proto::OP_CLOSE => {
                        return Err(WsError::Closed(close_message(&frame.payload)));
                    }
                    proto::OP_PING => {
                        let payload = frame.payload;
                        let _ = self.send_pong(&payload);
                    }
                    _ => {}
                }
            }
        }
    }

    fn take_frame(&mut self) -> Result<Option<WsFrame>, WsError> {
        loop {
            match proto::parse_frame(&self.buffer, MAX_FRAME_BYTES, false) {
                Ok(Some((consumed, frame))) => {
                    self.buffer.drain(..consumed);
                    return Ok(Some(frame));
                }
                Ok(None) => {}
                Err(FrameError::TooLarge | FrameError::Unmasked | FrameError::Fragmented) => {
                    return Err(WsError::Closed(tr!("长连接帧过大")));
                }
            }
            let mut chunk = [0u8; 16 * 1024];
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    return Err(WsError::Closed(tr!("长连接被对端关闭")));
                }
                Ok(read) => self.buffer.extend_from_slice(&chunk[..read]),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Err(WsError::Timeout);
                }
                Err(error) => return Err(WsError::Closed(error.to_string())),
            }
            if self.buffer.len() > MAX_FRAME_BYTES {
                return Err(WsError::Closed(tr!("长连接帧过大")));
            }
        }
    }

    fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let frame = proto::encode_frame(opcode, payload, true);
        self.stream
            .write_all(&frame)
            .map_err(|error| tr!("写入长连接失败：{error}", error = error))?;
        self.stream
            .flush()
            .map_err(|error| tr!("刷新长连接失败：{error}", error = error))
    }
}

fn close_message(payload: &[u8]) -> String {
    if payload.len() < 2 {
        return tr!("对端关闭了长连接");
    }
    let code = u16::from_be_bytes([payload[0], payload[1]]);
    let detail = String::from_utf8_lossy(&payload[2..]);
    let detail = detail.trim();
    if detail.is_empty() {
        tr!("对端关闭了长连接（{code}）", code = code)
    } else {
        let detail: String = detail.chars().take(80).collect();
        tr!(
            "对端关闭了长连接（{code}：{detail}）",
            code = code,
            detail = detail
        )
    }
}

fn rustls_config() -> Result<std::sync::Arc<rustls::ClientConfig>, String> {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    let config = rustls::ClientConfig::with_platform_verifier()
        .map_err(|error| tr!("初始化 TLS 失败：{error}", error = error))?;
    Ok(std::sync::Arc::new(config))
}

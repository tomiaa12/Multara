//! 最小同步 WebSocket（RFC 6455）：握手、SHA-1、帧编解码。
//!
//! 客户端方向给飞书等 IM 长连接用（写帧加掩码），服务端方向给主机网页访问用
//! （读帧必须带掩码、写帧不加掩码）。不支持分片消息与扩展。

use std::io::{Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HANDSHAKE_BYTES: usize = 16 * 1024;
const HANDSHAKE_CHUNK: usize = 1024;
const CLIENT_KEY_BYTES: usize = 16;
const MASK_BYTES: usize = 4;
/// 7 位长度字段里表示「后跟 16 位 / 64 位长度」的两个值。
const LENGTH_16: u8 = 126;
const LENGTH_64: u8 = 127;
const FIN_BIT: u8 = 0x80;
const MASK_BIT: u8 = 0x80;
const OPCODE_BITS: u8 = 0x0f;
const LENGTH_BITS: u8 = 0x7f;

pub const OP_CONTINUATION: u8 = 0x0;
pub const OP_TEXT: u8 = 0x1;
pub const OP_BINARY: u8 = 0x2;
pub const OP_CLOSE: u8 = 0x8;
pub const OP_PING: u8 = 0x9;
pub const OP_PONG: u8 = 0xA;
pub const CLOSE_NORMAL: u16 = 1000;

pub struct WsFrame {
    pub fin: bool,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    TooLarge,
    /// 服务端收到未加掩码的帧（RFC 6455 §5.1 要求断开）。
    Unmasked,
    /// 分片消息（FIN=0 或续帧），本实现不重组。
    Fragmented,
}

/// 解析缓冲区开头的一帧；数据不够返回 `Ok(None)`，返回值里带消耗的字节数。
pub fn parse_frame(
    buffer: &[u8],
    max_payload: usize,
    require_mask: bool,
) -> Result<Option<(usize, WsFrame)>, FrameError> {
    if buffer.len() < 2 {
        return Ok(None);
    }
    let fin = buffer[0] & FIN_BIT != 0;
    let opcode = buffer[0] & OPCODE_BITS;
    let masked = buffer[1] & MASK_BIT != 0;
    if require_mask && !masked {
        return Err(FrameError::Unmasked);
    }
    let mut offset = 2;
    let length = match buffer[1] & LENGTH_BITS {
        LENGTH_16 => {
            let Some(bytes) = buffer.get(offset..offset + 2) else {
                return Ok(None);
            };
            offset += 2;
            u16::from_be_bytes([bytes[0], bytes[1]]) as usize
        }
        LENGTH_64 => {
            let Some(bytes) = buffer.get(offset..offset + 8) else {
                return Ok(None);
            };
            offset += 8;
            let mut value = [0u8; 8];
            value.copy_from_slice(bytes);
            usize::try_from(u64::from_be_bytes(value)).unwrap_or(usize::MAX)
        }
        value => value as usize,
    };
    if length > max_payload {
        return Err(FrameError::TooLarge);
    }
    let mask = if masked {
        let Some(bytes) = buffer.get(offset..offset + MASK_BYTES) else {
            return Ok(None);
        };
        offset += MASK_BYTES;
        Some([bytes[0], bytes[1], bytes[2], bytes[3]])
    } else {
        None
    };
    let Some(body) = buffer.get(offset..offset + length) else {
        return Ok(None);
    };
    let mut payload = body.to_vec();
    if let Some(mask) = mask {
        apply_mask(&mut payload, mask);
    }
    Ok(Some((
        offset + length,
        WsFrame {
            fin,
            opcode,
            payload,
        },
    )))
}

/// 服务端读：取出缓冲区里下一条完整的单帧消息，拒绝未掩码、超限与分片。
pub fn take_client_frame(
    buffer: &mut Vec<u8>,
    max_payload: usize,
) -> Result<Option<WsFrame>, FrameError> {
    let Some((consumed, frame)) = parse_frame(buffer, max_payload, true)? else {
        return Ok(None);
    };
    buffer.drain(..consumed);
    if !frame.fin || frame.opcode == OP_CONTINUATION {
        return Err(FrameError::Fragmented);
    }
    Ok(Some(frame))
}

fn apply_mask(payload: &mut [u8], mask: [u8; 4]) {
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % MASK_BYTES];
    }
}

/// 编码一帧（FIN=1）。客户端必须 `mask = true`，服务端必须 `mask = false`。
pub fn encode_frame(opcode: u8, payload: &[u8], mask: bool) -> Vec<u8> {
    let mask_bit = if mask { MASK_BIT } else { 0 };
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(FIN_BIT | opcode);
    if payload.len() < LENGTH_16 as usize {
        frame.push(mask_bit | payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        frame.push(mask_bit | LENGTH_16);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(mask_bit | LENGTH_64);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    if !mask {
        frame.extend_from_slice(payload);
        return frame;
    }
    let key = mask_key();
    frame.extend_from_slice(&key);
    let start = frame.len();
    frame.extend_from_slice(payload);
    apply_mask(&mut frame[start..], key);
    frame
}

/// 关闭帧的负载：2 字节关闭码 + UTF-8 原因。
pub fn close_payload(code: u16, reason: &str) -> Vec<u8> {
    let mut payload = code.to_be_bytes().to_vec();
    payload.extend_from_slice(reason.as_bytes());
    payload
}

/// 客户端握手：发送 Upgrade 并校验 101。返回响应头之后已读到的字节（可能已含第一帧）。
pub fn client_handshake<S: Read + Write>(
    stream: &mut S,
    host: &str,
    port: u16,
    path: &str,
) -> Result<Vec<u8>, String> {
    let key = base64_encode(&random_bytes(CLIENT_KEY_BYTES));
    let host_header = if port == 443 || port == 80 {
        host.to_string()
    } else {
        format!("{host}:{port}")
    };
    let request = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         User-Agent: Multara\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| tr!("发送 WebSocket 握手失败：{error}", error = error))?;
    stream.flush().map_err(|error| error.to_string())?;

    let mut response = Vec::new();
    let mut chunk = [0u8; HANDSHAKE_CHUNK];
    loop {
        let read = stream
            .read(&mut chunk)
            .map_err(|error| tr!("读取 WebSocket 握手响应失败：{error}", error = error))?;
        if read == 0 {
            return Err(tr!("WebSocket 握手被对端关闭"));
        }
        response.extend_from_slice(&chunk[..read]);
        if response.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if response.len() > MAX_HANDSHAKE_BYTES {
            return Err(tr!("WebSocket 握手响应过大"));
        }
    }
    let status_line = String::from_utf8_lossy(&response)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if !status_line.starts_with("HTTP/1.1 101") && !status_line.starts_with("HTTP/1.0 101") {
        return Err(tr!("长连接网关拒绝了握手：{status}", status = status_line));
    }
    let header_end = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
        .unwrap_or(response.len());
    Ok(response.split_off(header_end))
}

/// 服务端握手响应（101）。
pub fn upgrade_response(client_key: &str) -> String {
    format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {}\r\n\r\n",
        accept_key(client_key.trim())
    )
}

fn mask_key() -> [u8; 4] {
    let bytes = random_bytes(MASK_BYTES);
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos() as u64)
        .unwrap_or(0);
    while out.len() < len {
        let uuid = uuid::Uuid::new_v4();
        for byte in uuid.as_bytes() {
            if out.len() >= len {
                break;
            }
            out.push(byte ^ (now.rotate_left(out.len() as u32) as u8));
        }
    }
    out
}

fn base64_encode(value: &[u8]) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    STANDARD.encode(value)
}

/// WebSocket 握手用的 SHA-1（RFC 3174）。只用于 `Sec-WebSocket-Accept`。
fn sha1(value: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut data = value.to_vec();
    let bit_len = (value.len() as u64) * 8;
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in data.chunks(64) {
        let mut w = [0u32; 80];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                chunk[index * 4],
                chunk[index * 4 + 1],
                chunk[index * 4 + 2],
                chunk[index * 4 + 3],
            ]);
        }
        for index in 16..80 {
            w[index] = (w[index - 3] ^ w[index - 8] ^ w[index - 14] ^ w[index - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (index, word) in w.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (index, value) in h.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&value.to_be_bytes());
    }
    out
}

pub fn accept_key(key: &str) -> String {
    base64_encode(&sha1(format!("{key}{WS_GUID}").as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: usize = 1024;

    #[test]
    fn accept_key_matches_rfc_example() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        let response = upgrade_response(" dGhlIHNhbXBsZSBub25jZQ== ");
        assert!(response.starts_with("HTTP/1.1 101"));
        assert!(response.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n"));
    }

    #[test]
    fn server_reads_masked_frames_of_every_length_class() {
        for size in [0, 5, 125, 126, 300, 70_000] {
            let payload: Vec<u8> = (0..size).map(|index| (index % 251) as u8).collect();
            let mut buffer = encode_frame(OP_TEXT, &payload, true);
            assert_ne!(buffer[1] & MASK_BIT, 0);
            let frame = take_client_frame(&mut buffer, usize::MAX).unwrap().unwrap();
            assert_eq!(frame.opcode, OP_TEXT);
            assert_eq!(frame.payload, payload, "size {size}");
            assert!(buffer.is_empty());
        }
    }

    #[test]
    fn server_waits_for_partial_frames() {
        let full = encode_frame(OP_TEXT, b"hello", true);
        let mut buffer = full[..full.len() - 1].to_vec();
        assert!(take_client_frame(&mut buffer, LIMIT).unwrap().is_none());
        buffer.push(full[full.len() - 1]);
        assert_eq!(
            take_client_frame(&mut buffer, LIMIT)
                .unwrap()
                .unwrap()
                .payload,
            b"hello"
        );
    }

    #[test]
    fn server_rejects_unmasked_oversized_and_fragmented_frames() {
        let mut unmasked = encode_frame(OP_TEXT, b"x", false);
        assert_eq!(
            take_client_frame(&mut unmasked, LIMIT).err(),
            Some(FrameError::Unmasked)
        );

        // 只给出帧头就要能拒绝，不等整帧到达。
        let mut oversized = encode_frame(OP_TEXT, &vec![0; LIMIT + 1], true);
        oversized.truncate(8);
        assert_eq!(
            take_client_frame(&mut oversized, LIMIT).err(),
            Some(FrameError::TooLarge)
        );

        let mut fragment = encode_frame(OP_TEXT, b"part", true);
        fragment[0] &= !FIN_BIT;
        assert_eq!(
            take_client_frame(&mut fragment, LIMIT).err(),
            Some(FrameError::Fragmented)
        );
    }

    #[test]
    fn server_frames_are_unmasked_and_client_can_read_them() {
        let encoded = encode_frame(OP_CLOSE, &close_payload(4401, "unpaired"), false);
        assert_eq!(encoded[1] & MASK_BIT, 0);
        let (consumed, frame) = parse_frame(&encoded, LIMIT, false).unwrap().unwrap();
        assert_eq!(consumed, encoded.len());
        assert_eq!(frame.opcode, OP_CLOSE);
        assert_eq!(
            u16::from_be_bytes([frame.payload[0], frame.payload[1]]),
            4401
        );
        assert_eq!(&frame.payload[2..], b"unpaired");
    }
}

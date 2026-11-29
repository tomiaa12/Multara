use std::sync::Arc;

use rustls::{crypto::ring, ServerConfig};

use crate::remote::identity::Identity;

const ALPN_HTTP1: &[u8] = b"http/1.1";

/// 网页访问的 HTTPS：用主机身份证书（自签名），不要求客户端证书（区别于 `remote/tls.rs` 的 mTLS）。
/// 同时开 TLS 1.2，照顾内核较旧的安卓浏览器。
pub fn server_config(identity: &Identity) -> Result<Arc<ServerConfig>, String> {
    let mut config = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|error| error.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![identity.cert.clone()], identity.private_key())
        .map_err(|error| error.to_string())?;
    config.alpn_protocols = vec![ALPN_HTTP1.to_vec()];
    Ok(Arc::new(config))
}

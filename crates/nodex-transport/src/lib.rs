pub mod config;
pub mod framing;

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use nodex_crypto::{build_client_config, build_server_config, extract_fingerprint_from_cert, DeviceIdentity};
use nodex_protocol::{packetize_frame, StreamKind, VideoCodec, DEFAULT_FEC_GROUP_SIZE, DEFAULT_MAX_DATAGRAM_BYTES};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{Connection, Endpoint, RecvStream, SendStream};
use rustls::pki_types::CertificateDer;

pub use config::build_transport_config;
pub use framing::{read_framed, read_stream_kind, write_framed, write_stream_kind};

pub fn extract_peer_fingerprint(conn: &Connection) -> Result<String> {
    let identity = conn
        .peer_identity()
        .ok_or_else(|| anyhow!("QUIC connection missing peer identity"))?;
    let certs = identity
        .downcast::<Vec<CertificateDer<'static>>>()
        .map_err(|_| anyhow!("unexpected peer identity type"))?;
    let leaf = certs
        .first()
        .ok_or_else(|| anyhow!("peer presented empty certificate chain"))?;
    extract_fingerprint_from_cert(leaf.as_ref())
}

pub fn send_video_frame(
    conn: &Connection,
    frame_id: u32,
    pts_us: u64,
    codec: VideoCodec,
    is_keyframe: bool,
    chroma_444: bool,
    data: &[u8],
) -> Result<usize> {
    let max_dgram = conn
        .max_datagram_size()
        .unwrap_or(DEFAULT_MAX_DATAGRAM_BYTES)
        .min(DEFAULT_MAX_DATAGRAM_BYTES);
    let packets = packetize_frame(
        frame_id,
        pts_us,
        codec,
        is_keyframe,
        chroma_444,
        data,
        max_dgram,
        DEFAULT_FEC_GROUP_SIZE,
    );
    let count = packets.len();
    let pace_burst = count > 24;
    for (idx, pkt) in packets.into_iter().enumerate() {
        conn.send_datagram(pkt)
            .map_err(|e| anyhow!("send video datagram failed: {e}"))?;
        if pace_burst && (idx + 1) % 16 == 0 && idx + 1 < count {
            std::thread::sleep(std::time::Duration::from_micros(150));
        }
    }
    Ok(count)
}

pub async fn open_typed_bi_stream(
    conn: &Connection,
    kind: StreamKind,
) -> Result<(SendStream, RecvStream)> {
    let (mut send, recv) = conn.open_bi().await.context("open QUIC bi stream")?;
    let priority = match kind {
        StreamKind::Control | StreamKind::Input | StreamKind::Ping | StreamKind::Unlock => 10,
        StreamKind::Terminal | StreamKind::Clipboard => 5,
        StreamKind::FileTransfer => -5,
    };
    let _ = send.set_priority(priority);
    write_stream_kind(&mut send, kind).await?;
    Ok((send, recv))
}

#[derive(Clone)]
pub struct QuicServer {
    endpoint: Endpoint,
}

impl QuicServer {
    pub fn bind(bind_addr: SocketAddr, identity: &DeviceIdentity) -> Result<Self> {
        let tls_cfg = build_server_config(identity)?;
        let quic_tls = QuicServerConfig::try_from(tls_cfg)
            .context("convert rustls ServerConfig into QuicServerConfig")?;
        let mut server_cfg = quinn::ServerConfig::with_crypto(Arc::new(quic_tls));
        server_cfg.transport_config(Arc::new(build_transport_config()?));

        let endpoint = Endpoint::server(server_cfg, bind_addr)
            .with_context(|| format!("bind QUIC server on {bind_addr}"))?;
        Ok(Self { endpoint })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.endpoint.local_addr().context("get QUIC server local_addr")
    }

    pub async fn accept(&self) -> Option<quinn::Incoming> {
        self.endpoint.accept().await
    }

    pub fn close(&self) {
        self.endpoint.close(0u32.into(), b"host shutdown");
    }
}

#[derive(Clone)]
pub struct QuicClient {
    endpoint: Endpoint,
}

impl QuicClient {
    pub fn new(identity: &DeviceIdentity, expected_fingerprint: Option<String>) -> Result<Self> {
        let bind_addr: SocketAddr = "0.0.0.0:0".parse().unwrap();
        let mut endpoint = Endpoint::client(bind_addr).context("bind QUIC client socket")?;
        let tls_cfg = build_client_config(identity, expected_fingerprint)?;
        let quic_tls = QuicClientConfig::try_from(tls_cfg)
            .context("convert rustls ClientConfig into QuicClientConfig")?;
        let mut client_cfg = quinn::ClientConfig::new(Arc::new(quic_tls));
        client_cfg.transport_config(Arc::new(build_transport_config()?));
        endpoint.set_default_client_config(client_cfg);
        Ok(Self { endpoint })
    }

    pub async fn connect(&self, addr: SocketAddr) -> Result<(Connection, String)> {
        let conn = self
            .endpoint
            .connect(addr, "nodex.local")
            .with_context(|| format!("initiate QUIC connect to {addr}"))?
            .await
            .with_context(|| format!("complete QUIC handshake with {addr}"))?;
        let peer_fp = extract_peer_fingerprint(&conn)?;
        Ok((conn, peer_fp))
    }
}

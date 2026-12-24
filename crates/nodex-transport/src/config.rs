use std::time::Duration;

use anyhow::{Context, Result};
use quinn::{IdleTimeout, TransportConfig};

pub fn build_transport_config() -> Result<TransportConfig> {
    let mut cfg = TransportConfig::default();
    // 4MB datagram buffers prevent silent IDR keyframe bursts from dropping on localhost/LAN.
    cfg.datagram_receive_buffer_size(Some(4 * 1024 * 1024));
    cfg.datagram_send_buffer_size(4 * 1024 * 1024);
    cfg.keep_alive_interval(Some(Duration::from_secs(2)));
    cfg.max_idle_timeout(Some(
        IdleTimeout::try_from(Duration::from_secs(15)).context("invalid idle timeout")?,
    ));
    cfg.max_concurrent_bidi_streams(64u32.into());
    cfg.max_concurrent_uni_streams(64u32.into());
    Ok(cfg)
}

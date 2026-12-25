use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use quinn::congestion::BbrConfig;
use quinn::{AckFrequencyConfig, IdleTimeout, MtuDiscoveryConfig, TransportConfig, VarInt};

pub fn build_transport_config() -> Result<TransportConfig> {
    let mut cfg = TransportConfig::default();
    // BBR avoids router/Wi-Fi bufferbloat under real-time video bursts.
    cfg.congestion_controller_factory(Arc::new(BbrConfig::default()));
    // LAN-appropriate initial RTT (instead of RFC default 333ms).
    cfg.initial_rtt(Duration::from_millis(10));
    // Lower peer ACK delay from 25ms default down to 2ms for snappy RTT & loss recovery.
    let mut ack_cfg = AckFrequencyConfig::default();
    ack_cfg
        .ack_eliciting_threshold(VarInt::from_u32(2))
        .max_ack_delay(Some(Duration::from_millis(2)));
    cfg.ack_frequency_config(Some(ack_cfg));
    // Discover larger path MTU automatically on LAN.
    cfg.mtu_discovery_config(Some(MtuDiscoveryConfig::default()));
    // Cap send buffer to 384KB so stale frames never pile up hundreds of ms of bufferbloat.
    cfg.datagram_send_buffer_size(384 * 1024);
    cfg.datagram_receive_buffer_size(Some(2 * 1024 * 1024));
    cfg.keep_alive_interval(Some(Duration::from_secs(2)));
    cfg.max_idle_timeout(Some(
        IdleTimeout::try_from(Duration::from_secs(15)).context("invalid idle timeout")?,
    ));
    cfg.max_concurrent_bidi_streams(64u32.into());
    cfg.max_concurrent_uni_streams(64u32.into());
    Ok(cfg)
}

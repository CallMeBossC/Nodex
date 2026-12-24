pub mod wol;

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, RwLock};
use std::thread;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tracing::{debug, warn};

pub use wol::{build_magic_packet, parse_mac, send_wol};

pub const SERVICE_TYPE: &str = "_nodex._udp.local.";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredPeer {
    pub device_id: String,
    pub fingerprint: String,
    pub name: String,
    pub os: String,
    pub addresses: Vec<String>,
    pub port: u16,
    pub mac_addr: Option<String>,
    pub version: u32,
    pub last_seen: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub enum DiscoveryEvent {
    PeerUp(DiscoveredPeer),
    PeerRemoved { fullname: String, fingerprint: Option<String> },
}

pub fn local_os_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

pub fn local_hostname() -> String {
    hostname::get()
        .ok()
        .and_then(|s| s.into_string().ok())
        .map(|s| s.trim_end_matches(".local").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "NodeX-Device".to_string())
}

pub fn local_lan_ipv4s() -> Vec<Ipv4Addr> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        if let if_addrs::IfAddr::V4(v4) = iface.addr {
            if !v4.ip.is_link_local() && !out.contains(&v4.ip) {
                out.push(v4.ip);
            }
        }
    }
    out
}

pub fn primary_mac_address() -> Option<String> {
    mac_address::get_mac_address()
        .ok()
        .flatten()
        .map(|m| m.to_string())
}

#[derive(Clone)]
pub struct DiscoveryService {
    daemon: Arc<ServiceDaemon>,
    peers: Arc<RwLock<HashMap<String, DiscoveredPeer>>>,
    events: broadcast::Sender<DiscoveryEvent>,
    registered_fullname: Arc<RwLock<Option<String>>>,
}

impl DiscoveryService {
    pub fn start_browser() -> Result<Self> {
        let daemon = ServiceDaemon::new().context("start mDNS ServiceDaemon")?;
        let receiver = daemon.browse(SERVICE_TYPE).context("browse _nodex._udp.local.")?;
        let peers: Arc<RwLock<HashMap<String, DiscoveredPeer>>> =
            Arc::new(RwLock::new(HashMap::new()));
        let (events, _) = broadcast::channel(64);

        let peers_bg = peers.clone();
        let events_bg = events.clone();
        thread::Builder::new()
            .name("nodex-mdns-browser".into())
            .spawn(move || {
                while let Ok(event) = receiver.recv() {
                    match event {
                        ServiceEvent::ServiceResolved(info) => {
                            let props = info.get_properties();
                            let device_id = props
                                .get_property_val_str("id")
                                .unwrap_or("UNKNOWN")
                                .to_string();
                            let fp = props
                                .get_property_val_str("fp")
                                .unwrap_or("")
                                .to_string();
                            if fp.is_empty() {
                                continue;
                            }
                            let host = props
                                .get_property_val_str("host")
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| info.get_fullname().to_string());
                            let os = props
                                .get_property_val_str("os")
                                .unwrap_or("unknown")
                                .to_string();
                            let mac_addr = props
                                .get_property_val_str("mac")
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string());
                            let version = props
                                .get_property_val_str("ver")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(1);

                            let mut addresses: Vec<String> = info
                                .get_addresses()
                                .iter()
                                .filter(|a| a.is_ipv4())
                                .map(|a| a.to_string())
                                .collect();
                            addresses.sort();
                            addresses.dedup();
                            if addresses.is_empty() {
                                continue;
                            }

                            let peer = DiscoveredPeer {
                                device_id,
                                fingerprint: fp.clone(),
                                name: host,
                                os,
                                addresses,
                                port: info.get_port(),
                                mac_addr,
                                version,
                                last_seen: Utc::now(),
                            };
                            debug!("mDNS resolved peer: {} ({})", peer.name, peer.device_id);
                            peers_bg.write().unwrap().insert(fp, peer.clone());
                            let _ = events_bg.send(DiscoveryEvent::PeerUp(peer));
                        }
                        ServiceEvent::ServiceRemoved(_ty, fullname) => {
                            let removed_fp = {
                                let mut map = peers_bg.write().unwrap();
                                let key = map
                                    .iter()
                                    .find(|(_, p)| fullname.contains(&p.device_id))
                                    .map(|(k, _)| k.clone());
                                if let Some(ref k) = key {
                                    map.remove(k);
                                }
                                key
                            };
                            let _ = events_bg.send(DiscoveryEvent::PeerRemoved {
                                fullname,
                                fingerprint: removed_fp,
                            });
                        }
                        _ => {}
                    }
                }
            })
            .context("spawn mDNS browser thread")?;

        Ok(Self {
            daemon: Arc::new(daemon),
            peers,
            events,
            registered_fullname: Arc::new(RwLock::new(None)),
        })
    }

    pub fn advertise(
        &self,
        device_id: &str,
        fingerprint: &str,
        display_name: &str,
        port: u16,
    ) -> Result<()> {
        let lan_ips = local_lan_ipv4s();
        let ip_strings: Vec<String> = if lan_ips.is_empty() {
            vec!["127.0.0.1".to_string()]
        } else {
            lan_ips.iter().map(|ip| ip.to_string()).collect()
        };
        let host_label = format!(
            "{}.local.",
            display_name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
                .collect::<String>()
                .trim_matches('-')
        );
        let host_name = if host_label == ".local." {
            "nodex-host.local.".to_string()
        } else {
            host_label
        };

        let mac = primary_mac_address().unwrap_or_default();
        let properties = [
            ("id", device_id),
            ("fp", fingerprint),
            ("host", display_name),
            ("os", local_os_name()),
            ("mac", mac.as_str()),
            ("ver", "1"),
        ];

        let info = ServiceInfo::new(
            SERVICE_TYPE,
            device_id,
            &host_name,
            ip_strings.join(",").as_str(),
            port,
            &properties[..],
        )
        .context("create mDNS ServiceInfo")?;

        let fullname = info.get_fullname().to_string();
        if let Err(e) = self.daemon.register(info) {
            warn!("mDNS register failed (LAN discovery may be unavailable): {e}");
            return Err(anyhow::anyhow!("mDNS register failed: {e}"));
        }
        *self.registered_fullname.write().unwrap() = Some(fullname);
        Ok(())
    }

    pub fn unadvertise(&self) {
        if let Some(fullname) = self.registered_fullname.write().unwrap().take() {
            let _ = self.daemon.unregister(&fullname);
        }
    }

    pub fn list_peers(&self) -> Vec<DiscoveredPeer> {
        self.peers.read().unwrap().values().cloned().collect()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DiscoveryEvent> {
        self.events.subscribe()
    }
}

impl Drop for DiscoveryService {
    fn drop(&mut self) {
        if Arc::strong_count(&self.daemon) == 1 {
            self.unadvertise();
            let _ = self.daemon.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lan_helpers_do_not_panic() {
        let host = local_hostname();
        assert!(!host.is_empty());
        let _ips = local_lan_ipv4s();
        assert!(!local_os_name().is_empty());
    }

    #[test]
    fn wol_magic_packet_format() {
        let mac = parse_mac("AA:BB:CC:DD:EE:FF").unwrap();
        let pkt = build_magic_packet(mac);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[0..6], &[0xFF; 6]);
        for i in 0..16 {
            let start = 6 + i * 6;
            assert_eq!(&pkt[start..start + 6], &mac);
        }
        let mac_dash = parse_mac("aa-bb-cc-dd-ee-ff").unwrap();
        assert_eq!(mac_dash, mac);
        assert!(parse_mac("not-a-mac").is_err());
    }
}

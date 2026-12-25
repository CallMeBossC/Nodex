pub mod session;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result};
use nodex_crypto::{default_data_dir, DeviceIdentity, TrustStore, TrustedPeer};
use nodex_discovery::{local_hostname, local_lan_ipv4s, DiscoveryService};
use nodex_platform::test_source::{virtual_display_descriptor, VirtualInputState};
use nodex_platform::{check_permissions, list_displays, PermissionStatus};
use nodex_protocol::DisplayDescriptor;
use nodex_transport::QuicServer;
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};
use tracing::{info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSourceKind {
    VirtualTestCanvas,
    RealScreen,
}

impl CaptureSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptureSourceKind::VirtualTestCanvas => "virtual",
            CaptureSourceKind::RealScreen => "screen",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HostConfig {
    pub bind_addr: SocketAddr,
    pub data_dir: PathBuf,
    pub capture_source: CaptureSourceKind,
    pub initial_pairing_code: Option<String>,
    pub unattended_password: Option<String>,
    pub allow_loopback_input: bool,
    pub download_dir: PathBuf,
    pub enable_mdns: bool,
}

impl Default for HostConfig {
    fn default() -> Self {
        let download_dir = dirs::download_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            bind_addr: format!("0.0.0.0:{}", nodex_protocol::DEFAULT_PORT)
                .parse()
                .unwrap(),
            data_dir: default_data_dir(),
            capture_source: CaptureSourceKind::RealScreen,
            initial_pairing_code: None,
            unattended_password: None,
            allow_loopback_input: false,
            download_dir,
            enable_mdns: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HostEvent {
    ClientConnected { device_id: String, name: String, trusted: bool },
    ClientDisconnected { device_id: String },
    FileReceived { file_name: String, saved_path: String, bytes: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostStatusSnapshot {
    pub device_id: String,
    pub fingerprint: String,
    pub host_name: String,
    pub lan_ips: Vec<String>,
    pub port: u16,
    pub running: bool,
    pub pairing_code: String,
    pub has_unattended_password: bool,
    pub capture_source: CaptureSourceKind,
    pub allow_loopback_input: bool,
    pub active_sessions: usize,
    pub virtual_display_active: bool,
    pub has_physical_display: bool,
    pub permissions: PermissionStatus,
    pub displays: Vec<DisplayDescriptor>,
    pub trusted_peers: Vec<TrustedPeer>,
}

pub(crate) struct HostSharedState {
    pub identity: DeviceIdentity,
    pub trust_store: TrustStore,
    pub host_name: String,
    pub port: u16,
    pub pairing_code: RwLock<String>,
    pub unattended_password: RwLock<Option<String>>,
    pub capture_source: RwLock<CaptureSourceKind>,
    pub allow_loopback_input: AtomicBool,
    pub accepting: AtomicBool,
    pub active_sessions: AtomicUsize,
    pub download_dir: PathBuf,
    pub virtual_input: Arc<Mutex<VirtualInputState>>,
    pub events: broadcast::Sender<HostEvent>,
}

impl HostSharedState {
    pub fn available_displays(&self) -> Vec<DisplayDescriptor> {
        let src = *self.capture_source.read().unwrap();
        match src {
            CaptureSourceKind::VirtualTestCanvas => {
                vec![virtual_display_descriptor(1280, 720)]
            }
            CaptureSourceKind::RealScreen => list_displays(),
        }
    }
}

pub fn generate_pairing_code() -> String {
    let n: u32 = rand::thread_rng().gen_range(0..1_000_000);
    format!("{n:06}")
}

#[derive(Clone)]
pub struct HostHandle {
    state: Arc<HostSharedState>,
    shutdown_tx: watch::Sender<bool>,
    discovery: Option<DiscoveryService>,
    server: QuicServer,
}

impl HostHandle {
    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.server.local_addr()
    }

    pub fn device_id(&self) -> &str {
        self.state.identity.device_id()
    }

    pub fn fingerprint(&self) -> &str {
        self.state.identity.fingerprint()
    }

    pub fn pairing_code(&self) -> String {
        self.state.pairing_code.read().unwrap().clone()
    }

    pub fn rotate_pairing_code(&self) -> String {
        let next = generate_pairing_code();
        *self.state.pairing_code.write().unwrap() = next.clone();
        next
    }

    pub fn set_unattended_password(&self, password: Option<String>) {
        let cleaned = password.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        *self.state.unattended_password.write().unwrap() = cleaned;
    }

    pub fn set_capture_source(&self, source: CaptureSourceKind) {
        *self.state.capture_source.write().unwrap() = source;
    }

    pub fn set_loopback_input(&self, allow: bool) {
        self.state.allow_loopback_input.store(allow, Ordering::Relaxed);
    }

    pub fn set_virtual_display(&self, enabled: bool) -> Result<HostStatusSnapshot> {
        if enabled {
            nodex_platform::ensure_virtual_display(1920, 1080, 60)?;
        } else {
            nodex_platform::destroy_virtual_display();
        }
        Ok(self.status())
    }

    pub fn set_accepting(&self, enabled: bool) {
        self.state.accepting.store(enabled, Ordering::Relaxed);
        if let Some(disc) = &self.discovery {
            if enabled {
                let _ = disc.advertise(
                    self.state.identity.device_id(),
                    self.state.identity.fingerprint(),
                    &self.state.host_name,
                    self.state.port,
                );
            } else {
                disc.unadvertise();
            }
        }
    }

    pub fn revoke_trusted_peer(&self, fingerprint: &str) -> Result<bool> {
        self.state.trust_store.remove(fingerprint)
    }

    pub fn trust_store(&self) -> &TrustStore {
        &self.state.trust_store
    }

    pub fn virtual_input_state(&self) -> Arc<Mutex<VirtualInputState>> {
        self.state.virtual_input.clone()
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<HostEvent> {
        self.state.events.subscribe()
    }

    pub fn status(&self) -> HostStatusSnapshot {
        let lan_ips = local_lan_ipv4s()
            .into_iter()
            .map(|ip| ip.to_string())
            .collect();
        HostStatusSnapshot {
            device_id: self.state.identity.device_id().to_string(),
            fingerprint: self.state.identity.fingerprint().to_string(),
            host_name: self.state.host_name.clone(),
            lan_ips,
            port: self.state.port,
            running: self.state.accepting.load(Ordering::Relaxed),
            pairing_code: self.pairing_code(),
            has_unattended_password: self.state.unattended_password.read().unwrap().is_some(),
            capture_source: *self.state.capture_source.read().unwrap(),
            allow_loopback_input: self.state.allow_loopback_input.load(Ordering::Relaxed),
            active_sessions: self.state.active_sessions.load(Ordering::Relaxed),
            virtual_display_active: nodex_platform::virtual_display_id().is_some(),
            has_physical_display: nodex_platform::has_physical_display(),
            permissions: check_permissions(),
            displays: self.state.available_displays(),
            trusted_peers: self.state.trust_store.list(),
        }
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(disc) = &self.discovery {
            disc.unadvertise();
        }
        nodex_platform::destroy_virtual_display();
        self.server.close();
    }
}

pub struct HostRuntime;

impl HostRuntime {
    pub fn start(config: HostConfig, discovery: Option<DiscoveryService>) -> Result<HostHandle> {
        nodex_crypto::install_ring_provider();
        let identity = DeviceIdentity::load_or_create(&config.data_dir)
            .context("load/create host DeviceIdentity")?;
        let trust_store = TrustStore::load_or_create(&config.data_dir)
            .context("load/create host TrustStore")?;
        let server = QuicServer::bind(config.bind_addr, &identity)?;
        let actual_port = server.local_addr()?.port();
        let host_name = local_hostname();

        let pairing_code = config
            .initial_pairing_code
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(generate_pairing_code);

        if config.capture_source == CaptureSourceKind::RealScreen
            && !nodex_platform::has_physical_display()
        {
            if let Err(e) = nodex_platform::ensure_virtual_display(1920, 1080, 60) {
                warn!("auto virtual display skipped: {e}");
            }
        }

        if config.enable_mdns {
            if let Some(disc) = &discovery {
                if let Err(e) = disc.advertise(
                    identity.device_id(),
                    identity.fingerprint(),
                    &host_name,
                    actual_port,
                ) {
                    warn!("mDNS advertise skipped: {e}");
                }
            }
        }

        let (events, _) = broadcast::channel(64);
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let state = Arc::new(HostSharedState {
            identity,
            trust_store,
            host_name,
            port: actual_port,
            pairing_code: RwLock::new(pairing_code),
            unattended_password: RwLock::new(
                config
                    .unattended_password
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            ),
            capture_source: RwLock::new(config.capture_source),
            allow_loopback_input: AtomicBool::new(config.allow_loopback_input),
            accepting: AtomicBool::new(true),
            active_sessions: AtomicUsize::new(0),
            download_dir: config.download_dir,
            virtual_input: Arc::new(Mutex::new(VirtualInputState::default())),
            events,
        });

        info!(
            "NodeX Host listening on {} (id={}, source={})",
            server.local_addr()?,
            state.identity.device_id(),
            config.capture_source.as_str()
        );

        let server_loop = server.clone();
        let state_loop = state.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    incoming = server_loop.accept() => {
                        let Some(incoming) = incoming else {
                            break;
                        };
                        if !state_loop.accepting.load(Ordering::Relaxed) {
                            incoming.refuse();
                            continue;
                        }
                        let st = state_loop.clone();
                        tokio::spawn(async move {
                            match incoming.await {
                                Ok(conn) => {
                                    if let Err(e) = session::handle_connection(conn, st).await {
                                        warn!("session ended with error: {e}");
                                    }
                                }
                                Err(e) => {
                                    warn!("QUIC incoming handshake failed: {e}");
                                }
                            }
                        });
                    }
                }
            }
        });

        Ok(HostHandle {
            state,
            shutdown_tx,
            discovery,
            server,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_screen_available_displays_never_returns_virtual_canvas_id() {
        nodex_crypto::install_ring_provider();
        let dir = std::env::temp_dir().join(format!("nodex_host_unit_{}", rand::random::<u64>()));
        let identity = DeviceIdentity::load_or_create(&dir).unwrap();
        let trust_store = TrustStore::load_or_create(&dir).unwrap();
        let (events, _) = broadcast::channel(4);
        let state = HostSharedState {
            identity,
            trust_store,
            host_name: "test-host".to_string(),
            port: 45880,
            pairing_code: RwLock::new("123456".to_string()),
            unattended_password: RwLock::new(None),
            capture_source: RwLock::new(CaptureSourceKind::RealScreen),
            allow_loopback_input: AtomicBool::new(false),
            accepting: AtomicBool::new(true),
            active_sessions: AtomicUsize::new(0),
            download_dir: dir.clone(),
            virtual_input: Arc::new(Mutex::new(VirtualInputState::default())),
            events,
        };
        let displays = state.available_displays();
        assert!(
            displays
                .iter()
                .all(|d| d.id != nodex_platform::test_source::VIRTUAL_DISPLAY_ID),
            "RealScreen mode must never advertise VIRTUAL_DISPLAY_ID (9999): {displays:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

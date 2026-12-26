pub mod identity;
pub mod pake;
pub mod tls;
pub mod trust;
pub mod vault;

pub use identity::{default_data_dir, fingerprint_to_device_id, sha256_hex, DeviceIdentity};
pub use pake::Spake2Session;
pub use tls::{
    build_client_config, build_server_config, extract_ed25519_pubkey_from_cert,
    extract_fingerprint_from_cert, install_ring_provider,
};
pub use trust::{TrustStore, TrustedPeer};
pub use vault::{decrypt_peer_secret, encrypt_peer_secret};

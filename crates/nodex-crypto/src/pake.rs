use hmac::{Hmac, Mac};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use thiserror::Error;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Error)]
pub enum PakeError {
    #[error("SPAKE2 finish failed")]
    Spake2Failed,
    #[error("invalid HMAC confirmation tag")]
    InvalidConfirmation,
}

pub struct Spake2Session {
    state: Spake2<Ed25519Group>,
    outbound_msg: Vec<u8>,
}

impl Spake2Session {
    pub fn new_client(secret: &str, client_fp: &str, server_fp: &str) -> Self {
        let (state, outbound_msg) = Spake2::<Ed25519Group>::start_a(
            &Password::new(secret.as_bytes()),
            &Identity::new(client_fp.as_bytes()),
            &Identity::new(server_fp.as_bytes()),
        );
        Self { state, outbound_msg }
    }

    pub fn new_server(secret: &str, client_fp: &str, server_fp: &str) -> Self {
        let (state, outbound_msg) = Spake2::<Ed25519Group>::start_b(
            &Password::new(secret.as_bytes()),
            &Identity::new(client_fp.as_bytes()),
            &Identity::new(server_fp.as_bytes()),
        );
        Self { state, outbound_msg }
    }

    pub fn outbound_msg(&self) -> &[u8] {
        &self.outbound_msg
    }

    pub fn finish(self, peer_msg: &[u8]) -> Result<Vec<u8>, PakeError> {
        self.state.finish(peer_msg).map_err(|_| PakeError::Spake2Failed)
    }

    pub fn compute_confirm(shared_key: &[u8], label: &[u8]) -> [u8; 32] {
        let mut mac = HmacSha256::new_from_slice(shared_key).expect("HMAC accepts any key size");
        mac.update(label);
        let bytes = mac.finalize().into_bytes();
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        out
    }

    pub fn verify_confirm(shared_key: &[u8], label: &[u8], tag: &[u8; 32]) -> Result<(), PakeError> {
        let mut mac = HmacSha256::new_from_slice(shared_key).expect("HMAC accepts any key size");
        mac.update(label);
        mac.verify_slice(tag).map_err(|_| PakeError::InvalidConfirmation)
    }
}

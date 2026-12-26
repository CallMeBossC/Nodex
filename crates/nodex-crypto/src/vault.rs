use anyhow::{anyhow, Context, Result};
use hmac::{Hmac, Mac};
use rand::rngs::OsRng;
use rand::RngCore;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use sha2::Sha256;

use crate::DeviceIdentity;

const VAULT_DOMAIN: &[u8] = b"nodex-peer-unlock-vault-v1";

type HmacSha256 = Hmac<Sha256>;

fn derive_vault_key(identity: &DeviceIdentity) -> Result<LessSafeKey> {
    let mut mac = HmacSha256::new_from_slice(identity.secret_key_material())
        .map_err(|_| anyhow!("invalid identity key material for HMAC"))?;
    mac.update(VAULT_DOMAIN);
    let key_bytes = mac.finalize().into_bytes();
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| anyhow!("failed to initialize AES-256-GCM key"))?;
    Ok(LessSafeKey::new(unbound))
}

fn peer_aad(peer_fingerprint: &str) -> Aad<Vec<u8>> {
    Aad::from(peer_fingerprint.trim().to_ascii_lowercase().into_bytes())
}

pub fn encrypt_peer_secret(
    identity: &DeviceIdentity,
    peer_fingerprint: &str,
    plaintext: &str,
) -> Result<String> {
    let key = derive_vault_key(identity)?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, peer_aad(peer_fingerprint), &mut in_out)
        .map_err(|_| anyhow!("failed to encrypt peer secret"))?;

    let mut combined = Vec::with_capacity(NONCE_LEN + in_out.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&in_out);
    Ok(hex::encode(combined))
}

pub fn decrypt_peer_secret(
    identity: &DeviceIdentity,
    peer_fingerprint: &str,
    encoded_hex: &str,
) -> Result<String> {
    let raw = hex::decode(encoded_hex.trim()).context("decode encrypted peer secret hex")?;
    let tag_len = AES_256_GCM.tag_len();
    if raw.len() < NONCE_LEN + tag_len {
        return Err(anyhow!("encrypted peer secret is truncated"));
    }

    let (nonce_slice, ciphertext_slice) = raw.split_at(NONCE_LEN);
    let nonce_bytes: [u8; NONCE_LEN] = nonce_slice
        .try_into()
        .map_err(|_| anyhow!("invalid nonce length"))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let key = derive_vault_key(identity)?;
    let mut buf = ciphertext_slice.to_vec();
    let plaintext = key
        .open_in_place(nonce, peer_aad(peer_fingerprint), &mut buf)
        .map_err(|_| anyhow!("failed to decrypt peer secret (key or peer mismatch)"))?;

    String::from_utf8(plaintext.to_vec()).context("decrypted peer secret is not valid UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_spaces_and_unicode() {
        let id = DeviceIdentity::generate_ephemeral().unwrap();
        let fp = "ABCDEF0123456789";
        let secret = "  p@ss word🔒  ";

        let enc = encrypt_peer_secret(&id, fp, secret).unwrap();
        let dec = decrypt_peer_secret(&id, &fp.to_ascii_lowercase(), &enc).unwrap();
        assert_eq!(dec, secret);
    }

    #[test]
    fn wrong_fingerprint_fails() {
        let id = DeviceIdentity::generate_ephemeral().unwrap();
        let enc = encrypt_peer_secret(&id, "fp-a", "secret").unwrap();
        assert!(decrypt_peer_secret(&id, "fp-b", &enc).is_err());
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let id = DeviceIdentity::generate_ephemeral().unwrap();
        let enc = encrypt_peer_secret(&id, "fp-a", "secret").unwrap();
        let mut bytes = hex::decode(&enc).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        let tampered = hex::encode(bytes);
        assert!(decrypt_peer_secret(&id, "fp-a", &tampered).is_err());
    }

    #[test]
    fn different_identity_fails() {
        let id1 = DeviceIdentity::generate_ephemeral().unwrap();
        let id2 = DeviceIdentity::generate_ephemeral().unwrap();
        let enc = encrypt_peer_secret(&id1, "fp-a", "secret").unwrap();
        assert!(decrypt_peer_secret(&id2, "fp-a", &enc).is_err());
    }
}

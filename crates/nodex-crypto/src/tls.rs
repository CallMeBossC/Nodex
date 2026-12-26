use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use nodex_protocol::ALPN_PROTOCOL;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{ring, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, DistinguishedName, Error as TlsError, ServerConfig, SignatureScheme};
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::identity::{sha256_hex, DeviceIdentity};

/// Installs the `ring` rustls crypto provider idempotently.
#[allow(deprecated)]
pub fn install_ring_provider() {
    let _ = ring::default_provider().install_default();
}

/// Extracts the raw 32-byte Ed25519 public key from a DER-encoded X.509 certificate.
pub fn extract_ed25519_pubkey_from_cert(cert_der: &[u8]) -> Result<[u8; 32]> {
    let (_, cert) = X509Certificate::from_der(cert_der)
        .map_err(|e| anyhow!("parse X.509 certificate DER: {e}"))?;
    let spki = cert.public_key();
    let raw = spki.subject_public_key.data.as_ref();
    if raw.len() != 32 {
        return Err(anyhow!(
            "expected 32-byte Ed25519 public key in cert, got {} bytes",
            raw.len()
        ));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(raw);
    Ok(out)
}

pub fn extract_fingerprint_from_cert(cert_der: &[u8]) -> Result<String> {
    let pubkey = extract_ed25519_pubkey_from_cert(cert_der)?;
    Ok(sha256_hex(&pubkey))
}

#[derive(Debug)]
struct PinnedOrTofuServerVerifier {
    expected_fingerprint: Option<String>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedOrTofuServerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let fp = extract_fingerprint_from_cert(end_entity.as_ref())
            .map_err(|e| TlsError::General(e.to_string()))?;
        if let Some(expected) = &self.expected_fingerprint {
            if !fp.eq_ignore_ascii_case(expected) {
                return Err(TlsError::General(format!(
                    "server fingerprint mismatch: expected {expected}, got {fp}"
                )));
            }
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::General("TLS 1.2 is disabled; NodeX requires TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[derive(Debug)]
struct NodeXClientCertVerifier {
    provider: Arc<CryptoProvider>,
}

impl ClientCertVerifier for NodeXClientCertVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, TlsError> {
        let _fp = extract_fingerprint_from_cert(end_entity.as_ref())
            .map_err(|e| TlsError::General(e.to_string()))?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::General("TLS 1.2 is disabled; NodeX requires TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[allow(deprecated)]
pub fn build_server_config(identity: &DeviceIdentity) -> Result<ServerConfig> {
    install_ring_provider();
    let provider = Arc::new(ring::default_provider());
    let client_verifier = Arc::new(NodeXClientCertVerifier {
        provider: provider.clone(),
    });
    let mut cfg = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .context("select TLS 1.3 for server")?
        .with_client_cert_verifier(client_verifier)
        .with_single_cert(vec![identity.cert_der()], identity.private_key_der())
        .context("configure server Ed25519 cert")?;
    cfg.alpn_protocols = vec![ALPN_PROTOCOL.to_vec()];
    Ok(cfg)
}

#[allow(deprecated)]
pub fn build_client_config(
    identity: &DeviceIdentity,
    expected_fingerprint: Option<String>,
) -> Result<ClientConfig> {
    install_ring_provider();
    let provider = Arc::new(ring::default_provider());
    let verifier = Arc::new(PinnedOrTofuServerVerifier {
        expected_fingerprint,
        provider: provider.clone(),
    });
    let mut cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .context("select TLS 1.3 for client")?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(vec![identity.cert_der()], identity.private_key_der())
        .context("configure client Ed25519 cert")?;
    cfg.alpn_protocols = vec![ALPN_PROTOCOL.to_vec()];
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pake::Spake2Session;
    use crate::trust::{TrustStore, TrustedPeer};
    use chrono::Utc;

    #[test]
    fn identity_cert_pubkey_extraction_matches() {
        let id = DeviceIdentity::generate_ephemeral().unwrap();
        let extracted = extract_ed25519_pubkey_from_cert(id.cert_der().as_ref()).unwrap();
        assert_eq!(extracted, id.public_key());
        assert_eq!(
            extract_fingerprint_from_cert(id.cert_der().as_ref()).unwrap(),
            id.fingerprint()
        );
    }

    #[test]
    fn identity_and_trust_store_persist() {
        let dir = std::env::temp_dir().join(format!("nodex_crypto_test_{}", rand::random::<u64>()));
        let id1 = DeviceIdentity::load_or_create(&dir).unwrap();
        let id2 = DeviceIdentity::load_or_create(&dir).unwrap();
        assert_eq!(id1.fingerprint(), id2.fingerprint());
        assert_eq!(id1.device_id(), id2.device_id());

        let store = TrustStore::load_or_create(&dir).unwrap();
        assert!(!store.is_trusted("abc"));
        store
            .add_or_update(TrustedPeer {
                device_id: "NX-1234-5678".into(),
                fingerprint: "abcdef".into(),
                name: "Test Mac".into(),
                last_addr: "127.0.0.1:45880".into(),
                mac_addr: None,
                os: "macos".into(),
                trusted_at: Utc::now(),
                unlock_password_enc: None,
            })
            .unwrap();
        let reloaded = TrustStore::load_or_create(&dir).unwrap();
        assert!(reloaded.is_trusted("abcdef"));
        reloaded.remove("abcdef").unwrap();
        assert!(!reloaded.is_trusted("abcdef"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spake2_matching_and_mismatching_secrets() {
        let c = Spake2Session::new_client("123456", "client_fp", "server_fp");
        let s = Spake2Session::new_server("123456", "client_fp", "server_fp");
        let cm = c.outbound_msg().to_vec();
        let sm = s.outbound_msg().to_vec();
        let ck = c.finish(&sm).unwrap();
        let sk = s.finish(&cm).unwrap();
        assert_eq!(ck, sk);
        let tag = Spake2Session::compute_confirm(&ck, b"client-confirm");
        Spake2Session::verify_confirm(&sk, b"client-confirm", &tag).unwrap();

        let c_bad = Spake2Session::new_client("654321", "client_fp", "server_fp");
        let s_ok = Spake2Session::new_server("123456", "client_fp", "server_fp");
        let cbm = c_bad.outbound_msg().to_vec();
        let som = s_ok.outbound_msg().to_vec();
        let cbk = c_bad.finish(&som).unwrap();
        let sok = s_ok.finish(&cbm).unwrap();
        assert_ne!(cbk, sok);
        let bad_tag = Spake2Session::compute_confirm(&cbk, b"client-confirm");
        assert!(Spake2Session::verify_confirm(&sok, b"client-confirm", &bad_tag).is_err());
    }
}

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ed25519_dalek::pkcs8::{DecodePrivateKey, EncodePrivateKey, spki::der::pem::LineEnding};
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use rcgen::{CertificateParams, KeyPair, PKCS_ED25519};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};

pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            return home.join("Library/Application Support/NodeX");
        }
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("nodex")
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    hex::encode(digest)
}

pub fn fingerprint_to_device_id(fingerprint_hex: &str) -> String {
    let upper = fingerprint_hex.to_uppercase();
    if upper.len() >= 8 {
        format!("NX-{}-{}", &upper[0..4], &upper[4..8])
    } else {
        format!("NX-{}", upper)
    }
}

#[derive(Clone)]
pub struct DeviceIdentity {
    pkcs8_pem: String,
    pkcs8_der: Vec<u8>,
    public_key: [u8; 32],
    fingerprint: String,
    device_id: String,
    cert_der: Vec<u8>,
}

impl std::fmt::Debug for DeviceIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceIdentity")
            .field("device_id", &self.device_id)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

impl DeviceIdentity {
    pub fn load_or_create(data_dir: &Path) -> Result<Self> {
        fs::create_dir_all(data_dir)
            .with_context(|| format!("create data dir {}", data_dir.display()))?;
        let key_path = data_dir.join("identity.pem");
        if key_path.exists() {
            let pem = fs::read_to_string(&key_path)
                .with_context(|| format!("read {}", key_path.display()))?;
            let signing_key = SigningKey::from_pkcs8_pem(&pem)
                .context("parse existing Ed25519 identity.pem")?;
            Self::from_signing_key(signing_key)
        } else {
            let identity = Self::generate_ephemeral()?;
            let tmp_path = data_dir.join("identity.pem.tmp");
            fs::write(&tmp_path, &identity.pkcs8_pem)
                .with_context(|| format!("write {}", tmp_path.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
            }
            fs::rename(&tmp_path, &key_path)
                .with_context(|| format!("rename {} to {}", tmp_path.display(), key_path.display()))?;
            Ok(identity)
        }
    }

    pub fn generate_ephemeral() -> Result<Self> {
        let signing_key = SigningKey::generate(&mut OsRng);
        Self::from_signing_key(signing_key)
    }

    fn from_signing_key(signing_key: SigningKey) -> Result<Self> {
        let pkcs8_pem = signing_key
            .to_pkcs8_pem(LineEnding::LF)
            .context("encode Ed25519 PKCS#8 PEM")?
            .to_string();
        let pkcs8_der = signing_key
            .to_pkcs8_der()
            .context("encode Ed25519 PKCS#8 DER")?
            .as_bytes()
            .to_vec();
        let public_key = signing_key.verifying_key().to_bytes();
        let fingerprint = sha256_hex(&public_key);
        let device_id = fingerprint_to_device_id(&fingerprint);

        let key_pair = KeyPair::from_pkcs8_pem_and_sign_algo(&pkcs8_pem, &PKCS_ED25519)
            .context("build rcgen KeyPair from Ed25519 PKCS#8")?;
        let mut params = CertificateParams::new(vec![
            "nodex.local".to_string(),
            "localhost".to_string(),
            device_id.clone(),
        ])
        .context("build certificate params")?;
        params.distinguished_name.push(rcgen::DnType::CommonName, &device_id);
        let cert = params
            .self_signed(&key_pair)
            .context("generate self-signed Ed25519 X.509 cert")?;
        let cert_der = cert.der().to_vec();

        Ok(Self {
            pkcs8_pem,
            pkcs8_der,
            public_key,
            fingerprint,
            device_id,
            cert_der,
        })
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public_key
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn cert_der(&self) -> CertificateDer<'static> {
        CertificateDer::from(self.cert_der.clone())
    }

    pub fn private_key_der(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.pkcs8_der.clone()))
    }

    pub(crate) fn secret_key_material(&self) -> &[u8] {
        &self.pkcs8_der
    }
}

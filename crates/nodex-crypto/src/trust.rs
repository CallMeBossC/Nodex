use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedPeer {
    pub device_id: String,
    pub fingerprint: String,
    pub name: String,
    pub last_addr: String,
    pub mac_addr: Option<String>,
    pub os: String,
    pub trusted_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock_password_enc: Option<String>,
}

#[derive(Clone)]
pub struct TrustStore {
    path: PathBuf,
    peers: Arc<RwLock<Vec<TrustedPeer>>>,
}

impl TrustStore {
    pub fn load_or_create(data_dir: &Path) -> Result<Self> {
        fs::create_dir_all(data_dir)
            .with_context(|| format!("create data dir {}", data_dir.display()))?;
        let path = data_dir.join("trusted_peers.json");
        let peers = if path.exists() {
            let text = fs::read_to_string(&path)
                .with_context(|| format!("read {}", path.display()))?;
            serde_json::from_str::<Vec<TrustedPeer>>(&text).unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(Self {
            path,
            peers: Arc::new(RwLock::new(peers)),
        })
    }

    pub fn is_trusted(&self, fingerprint: &str) -> bool {
        let guard = self.peers.read().unwrap();
        guard
            .iter()
            .any(|p| p.fingerprint.eq_ignore_ascii_case(fingerprint))
    }

    pub fn get(&self, fingerprint: &str) -> Option<TrustedPeer> {
        let guard = self.peers.read().unwrap();
        guard
            .iter()
            .find(|p| p.fingerprint.eq_ignore_ascii_case(fingerprint))
            .cloned()
    }

    pub fn list(&self) -> Vec<TrustedPeer> {
        self.peers.read().unwrap().clone()
    }

    pub fn reload(&self) -> Result<()> {
        let mut guard = self.peers.write().unwrap();
        Self::reload_into_guard(&self.path, &mut guard)
    }

    fn reload_into_guard(path: &Path, guard: &mut Vec<TrustedPeer>) -> Result<()> {
        if !path.exists() {
            return Ok(());
        }
        let text = fs::read_to_string(path)
            .with_context(|| format!("read {}", path.display()))?;
        let peers = serde_json::from_str::<Vec<TrustedPeer>>(&text)
            .with_context(|| format!("parse {}", path.display()))?;
        *guard = peers;
        Ok(())
    }

    pub fn add_or_update(&self, mut peer: TrustedPeer) -> Result<()> {
        {
            let mut guard = self.peers.write().unwrap();
            let _ = Self::reload_into_guard(&self.path, &mut guard);
            if let Some(existing) = guard
                .iter_mut()
                .find(|p| p.fingerprint.eq_ignore_ascii_case(&peer.fingerprint))
            {
                if peer.unlock_password_enc.is_none() {
                    peer.unlock_password_enc = existing.unlock_password_enc.clone();
                }
                *existing = peer;
            } else {
                guard.push(peer);
            }
        }
        self.persist()
    }

    pub fn set_unlock_password_enc(
        &self,
        fingerprint: &str,
        encrypted: Option<String>,
    ) -> Result<bool> {
        let updated = {
            let mut guard = self.peers.write().unwrap();
            let _ = Self::reload_into_guard(&self.path, &mut guard);
            if let Some(existing) = guard
                .iter_mut()
                .find(|p| p.fingerprint.eq_ignore_ascii_case(fingerprint))
            {
                existing.unlock_password_enc = encrypted;
                true
            } else {
                false
            }
        };
        if updated {
            self.persist()?;
        }
        Ok(updated)
    }

    pub fn update_last_addr(&self, fingerprint: &str, last_addr: &str) -> Result<()> {
        let changed = {
            let mut guard = self.peers.write().unwrap();
            let _ = Self::reload_into_guard(&self.path, &mut guard);
            if let Some(existing) = guard
                .iter_mut()
                .find(|p| p.fingerprint.eq_ignore_ascii_case(fingerprint))
            {
                if existing.last_addr != last_addr {
                    existing.last_addr = last_addr.to_string();
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if changed {
            self.persist()?;
        }
        Ok(())
    }

    pub fn remove(&self, fingerprint: &str) -> Result<bool> {
        let removed = {
            let mut guard = self.peers.write().unwrap();
            let _ = Self::reload_into_guard(&self.path, &mut guard);
            let before = guard.len();
            guard.retain(|p| !p.fingerprint.eq_ignore_ascii_case(fingerprint));
            guard.len() != before
        };
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    fn persist(&self) -> Result<()> {
        let snapshot = self.peers.read().unwrap().clone();
        let json = serde_json::to_string_pretty(&snapshot).context("serialize trusted_peers.json")?;
        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, json).with_context(|| format!("write {}", tmp_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp_path, &self.path)
            .with_context(|| format!("rename {} to {}", tmp_path.display(), self.path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nodex-trust-test-{}-{}",
            name,
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_peer(fp: &str, enc: Option<String>) -> TrustedPeer {
        TrustedPeer {
            device_id: "NX-TEST-0001".to_string(),
            fingerprint: fp.to_string(),
            name: "Test Mac".to_string(),
            last_addr: "127.0.0.1:45880".to_string(),
            mac_addr: None,
            os: "macos".to_string(),
            trusted_at: Utc::now(),
            unlock_password_enc: enc,
        }
    }

    #[test]
    fn add_or_update_preserves_unlock_password() {
        let dir = temp_dir("preserve");
        let store = TrustStore::load_or_create(&dir).unwrap();
        store
            .add_or_update(sample_peer("abc123", Some("enc_val".to_string())))
            .unwrap();
        store
            .add_or_update(sample_peer("abc123", None))
            .unwrap();
        let peer = store.get("abc123").unwrap();
        assert_eq!(peer.unlock_password_enc.as_deref(), Some("enc_val"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_unlock_password_sets_and_clears() {
        let dir = temp_dir("setclear");
        let store = TrustStore::load_or_create(&dir).unwrap();
        assert!(!store
            .set_unlock_password_enc("missing", Some("x".to_string()))
            .unwrap());

        store.add_or_update(sample_peer("abc123", None)).unwrap();
        assert!(store
            .set_unlock_password_enc("ABC123", Some("cipher".to_string()))
            .unwrap());
        assert_eq!(
            store.get("abc123").unwrap().unlock_password_enc.as_deref(),
            Some("cipher")
        );

        assert!(store.set_unlock_password_enc("abc123", None).unwrap());
        assert_eq!(store.get("abc123").unwrap().unlock_password_enc, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_sees_edits_from_other_instance() {
        let dir = temp_dir("reload");
        let store_a = TrustStore::load_or_create(&dir).unwrap();
        let store_b = TrustStore::load_or_create(&dir).unwrap();
        store_a.add_or_update(sample_peer("abc123", None)).unwrap();
        store_b.reload().unwrap();
        assert!(store_b.is_trusted("abc123"));

        store_a
            .set_unlock_password_enc("abc123", Some("cipher".to_string()))
            .unwrap();
        store_b.reload().unwrap();
        assert_eq!(
            store_b.get("abc123").unwrap().unlock_password_enc.as_deref(),
            Some("cipher")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

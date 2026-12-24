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

    pub fn add_or_update(&self, peer: TrustedPeer) -> Result<()> {
        {
            let mut guard = self.peers.write().unwrap();
            if let Some(existing) = guard
                .iter_mut()
                .find(|p| p.fingerprint.eq_ignore_ascii_case(&peer.fingerprint))
            {
                *existing = peer;
            } else {
                guard.push(peer);
            }
        }
        self.persist()
    }

    pub fn update_last_addr(&self, fingerprint: &str, last_addr: &str) -> Result<()> {
        let changed = {
            let mut guard = self.peers.write().unwrap();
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
        fs::rename(&tmp_path, &self.path)
            .with_context(|| format!("rename {} to {}", tmp_path.display(), self.path.display()))?;
        Ok(())
    }
}

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SYNC_SUBDIRS: [&str; 4] = ["memory", "schematics", "modpacks", "configs"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub rel_path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub modified_epoch_ms: u64,
    pub device_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncManifest {
    pub device_id: String,
    pub generated_at_ms: u64,
    pub entries: BTreeMap<String, ManifestEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncAction {
    Upload(String),
    Download(String),
    ConflictKeepBoth { rel_path: String, conflict_copy: String },
    Unchanged(String),
}

pub fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn build_local_manifest(root: &Path, device_id: &str) -> Result<SyncManifest> {
    let mut entries = BTreeMap::new();
    for subdir in SYNC_SUBDIRS {
        let dir = root.join(subdir);
        if dir.exists() {
            collect_dir(root, &dir, device_id, &mut entries)?;
        }
    }
    Ok(SyncManifest {
        device_id: device_id.to_string(),
        generated_at_ms: now_epoch_ms(),
        entries,
    })
}

fn collect_dir(
    root: &Path,
    dir: &Path,
    device_id: &str,
    out: &mut BTreeMap<String, ManifestEntry>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_dir(root, &path, device_id, out)?;
        } else if path.is_file() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.ends_with(".db-wal") || name.ends_with(".db-shm") || name == "manifest.json" {
                continue;
            }
            let bytes = fs::read(&path)?;
            let meta = entry.metadata()?;
            let mod_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let rel = normalize_rel(root, &path);
            out.insert(
                rel.clone(),
                ManifestEntry {
                    rel_path: rel,
                    sha256: sha256_bytes(&bytes),
                    size_bytes: bytes.len() as u64,
                    modified_epoch_ms: mod_ms,
                    device_id: device_id.to_string(),
                },
            );
        }
    }
    Ok(())
}

fn normalize_rel(root: &Path, path: &Path) -> String {
    let rel: PathBuf = path.strip_prefix(root).unwrap_or(path).to_path_buf();
    rel.to_string_lossy().replace('\\', "/")
}

pub fn make_conflict_name(rel_path: &str, device_id: &str) -> String {
    if let Some(dot) = rel_path.rfind('.') {
        format!("{}.conflict-{}{}", &rel_path[..dot], device_id, &rel_path[dot..])
    } else {
        format!("{}.conflict-{}", rel_path, device_id)
    }
}

pub fn compute_sync_plan(
    local: &SyncManifest,
    remote: &SyncManifest,
    last_synced: Option<&SyncManifest>,
) -> Vec<SyncAction> {
    let mut all_paths = std::collections::BTreeSet::new();
    for k in local.entries.keys() {
        all_paths.insert(k.clone());
    }
    for k in remote.entries.keys() {
        all_paths.insert(k.clone());
    }

    let mut actions = Vec::new();
    for path in all_paths {
        let loc = local.entries.get(&path);
        let rem = remote.entries.get(&path);
        let base = last_synced.and_then(|m| m.entries.get(&path));

        match (loc, rem) {
            (Some(l), None) => {
                actions.push(SyncAction::Upload(l.rel_path.clone()));
            }
            (None, Some(r)) => {
                actions.push(SyncAction::Download(r.rel_path.clone()));
            }
            (Some(l), Some(r)) if l.sha256 == r.sha256 => {
                actions.push(SyncAction::Unchanged(path));
            }
            (Some(l), Some(r)) => {
                let loc_changed = base.map(|b| b.sha256 != l.sha256).unwrap_or(true);
                let rem_changed = base.map(|b| b.sha256 != r.sha256).unwrap_or(true);
                if loc_changed && rem_changed {
                    actions.push(SyncAction::ConflictKeepBoth {
                        rel_path: path.clone(),
                        conflict_copy: make_conflict_name(&path, &local.device_id),
                    });
                } else if loc_changed {
                    actions.push(SyncAction::Upload(path));
                } else {
                    actions.push(SyncAction::Download(path));
                }
            }
            (None, None) => {}
        }
    }
    actions
}

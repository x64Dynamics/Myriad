use crate::manifest::{
    build_local_manifest, compute_sync_plan, now_epoch_ms, sha256_bytes, ManifestEntry, SyncAction,
    SyncManifest,
};
use crate::oauth::OAuthTokenManager;
use anyhow::{Context, Result};
use reqwest::{multipart, Client};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudFileMeta {
    pub id: String,
    pub rel_path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncReport {
    pub uploaded: Vec<String>,
    pub downloaded: Vec<String>,
    pub conflicts: Vec<String>,
    pub unchanged: usize,
    pub synced_at_ms: u64,
}

pub trait CloudSyncBackend: Send + Sync {
    fn backend_name(&self) -> &str;
    fn read_file<'a>(&'a self, rel_path: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>>;
    fn write_file<'a>(&'a self, rel_path: &'a str, bytes: Vec<u8>) -> BoxFuture<'a, Result<()>>;
    fn list_files<'a>(&'a self) -> BoxFuture<'a, Result<Vec<CloudFileMeta>>>;
}

/// Local or desktop-mounted Google Drive folder backend.
pub struct DirectoryMirrorBackend {
    root_dir: PathBuf,
}

impl DirectoryMirrorBackend {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    fn target_path(&self, rel_path: &str) -> PathBuf {
        self.root_dir.join(rel_path)
    }

    fn walk_collect(base: &Path, dir: &Path, out: &mut Vec<CloudFileMeta>) -> Result<()> {
        if !dir.exists() {
            return Ok(());
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                Self::walk_collect(base, &path, out)?;
            } else if path.is_file() {
                let rel = path
                    .strip_prefix(base)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let size_bytes = entry.metadata()?.len();
                out.push(CloudFileMeta {
                    id: rel.clone(),
                    rel_path: rel,
                    size_bytes,
                });
            }
        }
        Ok(())
    }
}

impl CloudSyncBackend for DirectoryMirrorBackend {
    fn backend_name(&self) -> &str {
        "directory_mirror"
    }

    fn read_file<'a>(&'a self, rel_path: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        Box::pin(async move {
            let p = self.target_path(rel_path);
            if !p.exists() {
                return Ok(None);
            }
            Ok(Some(tokio::fs::read(p).await?))
        })
    }

    fn write_file<'a>(&'a self, rel_path: &'a str, bytes: Vec<u8>) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let p = self.target_path(rel_path);
            if let Some(parent) = p.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(p, bytes).await?;
            Ok(())
        })
    }

    fn list_files<'a>(&'a self) -> BoxFuture<'a, Result<Vec<CloudFileMeta>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            Self::walk_collect(&self.root_dir, &self.root_dir, &mut out)?;
            Ok(out)
        })
    }
}

/// Real Google Drive REST API v3 client using OAuth2 Bearer tokens.
pub struct GoogleDriveV3Backend {
    http: Client,
    oauth: OAuthTokenManager,
    api_base: String,
    upload_base: String,
    root_folder_name: String,
}

#[derive(Debug, Deserialize)]
struct DriveFileList {
    files: Vec<DriveFileItem>,
}

#[derive(Debug, Deserialize)]
struct DriveFileItem {
    id: String,
    name: String,
    size: Option<String>,
}

impl GoogleDriveV3Backend {
    pub fn new(oauth: OAuthTokenManager, root_folder_name: impl Into<String>) -> Self {
        Self {
            http: Client::new(),
            oauth,
            api_base: "https://www.googleapis.com/drive/v3".to_string(),
            upload_base: "https://www.googleapis.com/upload/drive/v3".to_string(),
            root_folder_name: root_folder_name.into(),
        }
    }

    pub fn with_custom_endpoints(
        oauth: OAuthTokenManager,
        root_folder_name: impl Into<String>,
        api_base: impl Into<String>,
        upload_base: impl Into<String>,
    ) -> Self {
        Self {
            http: Client::new(),
            oauth,
            api_base: api_base.into().trim_end_matches('/').to_string(),
            upload_base: upload_base.into().trim_end_matches('/').to_string(),
            root_folder_name: root_folder_name.into(),
        }
    }

    fn scoped_name(&self, rel_path: &str) -> String {
        format!("{}/{}", self.root_folder_name, rel_path)
    }

    async fn find_file_id(&self, token: &str, name: &str) -> Result<Option<String>> {
        let escaped = name.replace('\'', "\\'");
        let q = format!("name = '{}' and trashed = false", escaped);
        let url = format!("{}/files", self.api_base);
        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .query(&[("q", q.as_str()), ("fields", "files(id,name,size)")])
            .send()
            .await
            .context("Google Drive files.list failed")?
            .error_for_status()?
            .json::<DriveFileList>()
            .await?;
        Ok(resp.files.into_iter().next().map(|f| f.id))
    }
}

impl CloudSyncBackend for GoogleDriveV3Backend {
    fn backend_name(&self) -> &str {
        "google_drive_v3"
    }

    fn read_file<'a>(&'a self, rel_path: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        Box::pin(async move {
            let token = self.oauth.get_bearer_token().await?;
            let scoped = self.scoped_name(rel_path);
            let Some(file_id) = self.find_file_id(&token, &scoped).await? else {
                return Ok(None);
            };
            let url = format!("{}/files/{}", self.api_base, file_id);
            let bytes = self
                .http
                .get(&url)
                .bearer_auth(&token)
                .query(&[("alt", "media")])
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?;
            Ok(Some(bytes.to_vec()))
        })
    }

    fn write_file<'a>(&'a self, rel_path: &'a str, bytes: Vec<u8>) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let token = self.oauth.get_bearer_token().await?;
            let scoped = self.scoped_name(rel_path);
            let existing = self.find_file_id(&token, &scoped).await?;
            let meta_json = serde_json::json!({ "name": scoped }).to_string();

            let form = multipart::Form::new()
                .part(
                    "metadata",
                    multipart::Part::text(meta_json).mime_str("application/json")?,
                )
                .part(
                    "file",
                    multipart::Part::bytes(bytes).mime_str("application/octet-stream")?,
                );

            let req = if let Some(id) = existing {
                let url = format!("{}/files/{}?uploadType=multipart", self.upload_base, id);
                self.http.patch(&url)
            } else {
                let url = format!("{}/files?uploadType=multipart", self.upload_base);
                self.http.post(&url)
            };

            req.bearer_auth(&token)
                .multipart(form)
                .send()
                .await
                .context("Google Drive multipart upload failed")?
                .error_for_status()?;
            Ok(())
        })
    }

    fn list_files<'a>(&'a self) -> BoxFuture<'a, Result<Vec<CloudFileMeta>>> {
        Box::pin(async move {
            let token = self.oauth.get_bearer_token().await?;
            let prefix = format!("{}/", self.root_folder_name);
            let q = format!("name contains '{}' and trashed = false", prefix.replace('\'', "\\'"));
            let url = format!("{}/files", self.api_base);
            let resp = self
                .http
                .get(&url)
                .bearer_auth(&token)
                .query(&[("q", q.as_str()), ("fields", "files(id,name,size)")])
                .send()
                .await?
                .error_for_status()?
                .json::<DriveFileList>()
                .await?;
            Ok(resp
                .files
                .into_iter()
                .filter_map(|f| {
                    f.name.strip_prefix(&prefix).map(|rel| CloudFileMeta {
                        id: f.id,
                        rel_path: rel.to_string(),
                        size_bytes: f.size.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0),
                    })
                })
                .collect())
        })
    }
}

pub struct SyncCoordinator;

impl SyncCoordinator {
    const MANIFEST_FILE: &'static str = "manifest.json";
    const LAST_SYNC_CACHE: &'static str = ".last_sync_manifest.json";

    pub async fn sync_now(
        local_root: &Path,
        device_id: &str,
        backend: &dyn CloudSyncBackend,
    ) -> Result<SyncReport> {
        tokio::fs::create_dir_all(local_root).await?;
        let local_manifest = build_local_manifest(local_root, device_id)?;

        let remote_manifest: SyncManifest = match backend.read_file(Self::MANIFEST_FILE).await? {
            Some(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            None => SyncManifest::default(),
        };

        let cache_path = local_root.join(Self::LAST_SYNC_CACHE);
        let last_synced: Option<SyncManifest> = if cache_path.exists() {
            let raw = tokio::fs::read(&cache_path).await?;
            serde_json::from_slice(&raw).ok()
        } else {
            None
        };

        let plan = compute_sync_plan(&local_manifest, &remote_manifest, last_synced.as_ref());
        let mut merged_entries: BTreeMap<String, ManifestEntry> = BTreeMap::new();
        let mut report = SyncReport {
            synced_at_ms: now_epoch_ms(),
            ..Default::default()
        };

        for action in plan {
            match action {
                SyncAction::Unchanged(rel) => {
                    report.unchanged += 1;
                    if let Some(e) = local_manifest.entries.get(&rel) {
                        merged_entries.insert(rel, e.clone());
                    }
                }
                SyncAction::Upload(rel) => {
                    let abs = local_root.join(&rel);
                    let data = tokio::fs::read(&abs).await?;
                    backend.write_file(&rel, data.clone()).await?;
                    if let Some(e) = local_manifest.entries.get(&rel) {
                        merged_entries.insert(rel.clone(), e.clone());
                    }
                    report.uploaded.push(rel);
                }
                SyncAction::Download(rel) => {
                    if let Some(data) = backend.read_file(&rel).await? {
                        let abs = local_root.join(&rel);
                        if let Some(parent) = abs.parent() {
                            tokio::fs::create_dir_all(parent).await?;
                        }
                        tokio::fs::write(&abs, &data).await?;
                        merged_entries.insert(
                            rel.clone(),
                            ManifestEntry {
                                rel_path: rel.clone(),
                                sha256: sha256_bytes(&data),
                                size_bytes: data.len() as u64,
                                modified_epoch_ms: now_epoch_ms(),
                                device_id: remote_manifest
                                    .entries
                                    .get(&rel)
                                    .map(|e| e.device_id.clone())
                                    .unwrap_or_else(|| "remote".to_string()),
                            },
                        );
                        report.downloaded.push(rel);
                    }
                }
                SyncAction::ConflictKeepBoth {
                    rel_path,
                    conflict_copy,
                } => {
                    // Preserve local copy under conflict_copy both locally & remotely, then download remote authoritative
                    let local_abs = local_root.join(&rel_path);
                    let local_bytes = tokio::fs::read(&local_abs).await?;
                    let conflict_abs = local_root.join(&conflict_copy);
                    if let Some(parent) = conflict_abs.parent() {
                        tokio::fs::create_dir_all(parent).await?;
                    }
                    tokio::fs::write(&conflict_abs, &local_bytes).await?;
                    backend.write_file(&conflict_copy, local_bytes.clone()).await?;
                    merged_entries.insert(
                        conflict_copy.clone(),
                        ManifestEntry {
                            rel_path: conflict_copy.clone(),
                            sha256: sha256_bytes(&local_bytes),
                            size_bytes: local_bytes.len() as u64,
                            modified_epoch_ms: now_epoch_ms(),
                            device_id: device_id.to_string(),
                        },
                    );
                    if let Some(rem_bytes) = backend.read_file(&rel_path).await? {
                        tokio::fs::write(&local_abs, &rem_bytes).await?;
                        merged_entries.insert(
                            rel_path.clone(),
                            ManifestEntry {
                                rel_path: rel_path.clone(),
                                sha256: sha256_bytes(&rem_bytes),
                                size_bytes: rem_bytes.len() as u64,
                                modified_epoch_ms: now_epoch_ms(),
                                device_id: "remote".to_string(),
                            },
                        );
                    }
                    report.conflicts.push(conflict_copy);
                }
            }
        }

        let new_manifest = SyncManifest {
            device_id: device_id.to_string(),
            generated_at_ms: now_epoch_ms(),
            entries: merged_entries,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&new_manifest)?;
        backend.write_file(Self::MANIFEST_FILE, manifest_bytes.clone()).await?;
        tokio::fs::write(&cache_path, manifest_bytes).await?;

        Ok(report)
    }
}

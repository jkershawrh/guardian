//! Backup scheduling and storage (local and optional cloud)
//!
//! Copies log data and optionally config to a local directory or cloud storage (S3/Azure).

use crate::{GuardianError, GuardianResult};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::fs;
use tokio::io::AsyncWriteExt;
use walkdir::WalkDir;

use crate::config::BackupConfig;

/// Result of a backup run (path, timestamp, size)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupResult {
    pub timestamp: String,
    pub local_path: Option<PathBuf>,
    pub size_bytes: u64,
    pub s3_uploaded: bool,
    pub azure_uploaded: bool,
}

/// Backup manager: runs backups to local path and optionally S3/Azure
pub struct BackupManager {
    config: BackupConfig,
    /// Source: log file or directory to back up
    log_path: PathBuf,
    /// Optional config file path to include in backup
    config_path: Option<PathBuf>,
}

impl BackupManager {
    pub fn new(config: BackupConfig, log_path: PathBuf, config_path: Option<PathBuf>) -> Self {
        Self {
            config,
            log_path,
            config_path,
        }
    }

    /// Run a full backup: copy to local path, then optionally upload to S3/Azure.
    /// When backup is enabled, local_path should be set; otherwise returns an error.
    pub async fn run_backup(&self) -> GuardianResult<BackupResult> {
        let timestamp = Utc::now().format("%Y-%m-%dT%H-%M-%SZ").to_string();
        let backup_name = format!("guardian-backup-{}", timestamp);

        let (local_path, size_bytes) = if let Some(ref local_base) = self.config.local_path {
            let backup_dir = local_base.join(&backup_name);
            fs::create_dir_all(&backup_dir)
                .await
                .map_err(GuardianError::from)?;
            let size = self.copy_to_dir(&backup_dir).await?;
            (Some(backup_dir), size)
        } else if self.config.s3_bucket.is_some() || self.config.azure_container.is_some() {
            return Err(GuardianError::ConfigError(
                "Backup enabled with cloud destination but local_path not set; set backup.local_path for staging".to_string(),
            ));
        } else {
            (None, 0)
        };

        let mut s3_uploaded = false;
        let mut azure_uploaded = false;

        if self.config.s3_bucket.is_some() {
            s3_uploaded = self.upload_s3(&backup_name, local_path.as_deref()).await?;
        }
        if self.config.azure_container.is_some() {
            azure_uploaded = self.upload_azure(&backup_name, local_path.as_deref()).await?;
        }

        Ok(BackupResult {
            timestamp,
            local_path,
            size_bytes,
            s3_uploaded,
            azure_uploaded,
        })
    }

    /// Copy log_path (file or directory) and optional config into backup_dir
    async fn copy_to_dir(&self, backup_dir: &Path) -> GuardianResult<u64> {
        let mut total: u64 = 0;

        if self.log_path.is_file() {
            let dest = backup_dir.join(
                self.log_path
                    .file_name()
                    .unwrap_or(std::ffi::OsStr::new("log.jsonl")),
            );
            let n = copy_file(&self.log_path, &dest).await?;
            total += n;
        } else if self.log_path.is_dir() {
            for entry in WalkDir::new(&self.log_path)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                let path = entry.path();
                if path.is_file() {
                    let rel = path.strip_prefix(&self.log_path).unwrap_or(path);
                    let dest = backup_dir.join(rel);
                    if let Some(parent) = dest.parent() {
                        fs::create_dir_all(parent).await.map_err(GuardianError::from)?;
                    }
                    total += copy_file(path, &dest).await?;
                }
            }
        }

        if let Some(ref config_path) = self.config_path {
            if config_path.is_file() {
                let dest = backup_dir.join(
                    config_path
                        .file_name()
                        .unwrap_or(std::ffi::OsStr::new("guardian.yaml")),
                );
                total += copy_file(config_path, &dest).await?;
            }
        }

        Ok(total)
    }

    /// Upload backup to S3 (stub: cloud upload not implemented; returns Ok(false))
    async fn upload_s3(&self, _backup_name: &str, _local_path: Option<&Path>) -> GuardianResult<bool> {
        if self.config.s3_bucket.is_none() {
            return Ok(false);
        }
        let _ = (_backup_name, _local_path);
        // TODO: integrate aws-sdk-s3 to upload backup archive when aws-s3 feature is added
        tracing::warn!("S3 backup configured but not implemented; backup saved locally only");
        Ok(false)
    }

    /// Upload backup to Azure Blob (stub: cloud upload not implemented; returns Ok(false))
    async fn upload_azure(&self, _backup_name: &str, _local_path: Option<&Path>) -> GuardianResult<bool> {
        if self.config.azure_container.is_none() {
            return Ok(false);
        }
        let _ = (_backup_name, _local_path);
        // TODO: integrate azure_storage_blobs when azure-blob feature is added
        tracing::warn!("Azure backup configured but not implemented; backup saved locally only");
        Ok(false)
    }
}

async fn copy_file(from: &Path, to: &Path) -> GuardianResult<u64> {
    let content = fs::read(from).await.map_err(GuardianError::from)?;
    let len = content.len() as u64;
    let mut f = fs::File::create(to).await.map_err(GuardianError::from)?;
    f.write_all(&content).await.map_err(GuardianError::from)?;
    Ok(len)
}

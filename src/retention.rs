//! Data retention policies for log lifecycle management

use crate::{GuardianError, GuardianResult};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;
use walkdir::WalkDir;

/// Retention policy configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetentionPolicy {
    /// Number of days to retain logs
    pub retention_days: u32,
    /// Number of days after which to archive logs (optional)
    pub archive_after_days: Option<u32>,
    /// Archive location (S3, Azure Blob, local path)
    pub archive_location: Option<String>,
    /// Whether deletion is enabled
    pub deletion_enabled: bool,
    /// Whether legal hold overrides deletion
    pub legal_hold_override: bool,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            retention_days: 90,
            archive_after_days: Some(30),
            archive_location: None,
            deletion_enabled: true,
            legal_hold_override: true,
        }
    }
}

/// Retention configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetentionConfig {
    /// Default retention policy
    pub default_policy: RetentionPolicy,
    /// Per-event-type retention policies
    pub per_event_policies: HashMap<String, RetentionPolicy>,
    /// Cron schedule for retention job (e.g., "0 2 * * *" = daily at 2am)
    pub cron_schedule: String,
    /// Whether retention is enabled
    pub enabled: bool,
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            default_policy: RetentionPolicy::default(),
            per_event_policies: HashMap::new(),
            cron_schedule: "0 2 * * *".to_string(), // Daily at 2am
            enabled: false,
        }
    }
}

/// Retention manager
pub struct RetentionManager {
    config: Arc<RwLock<RetentionConfig>>,
    log_directory: PathBuf,
    legal_holds: Arc<RwLock<Vec<String>>>, // Log entry IDs or file paths on legal hold
    last_run_stats: Arc<RwLock<Option<RetentionStats>>>,
    /// Where the legal-hold list persists across restarts (state_dir). A
    /// restart without persistence used to resume deleting held files.
    holds_state_path: Option<PathBuf>,
}

impl RetentionManager {
    /// Create a new retention manager. When `state_dir` is provided, the
    /// legal-hold list is loaded from it and every mutation is persisted.
    pub fn new(config: RetentionConfig, log_directory: PathBuf, state_dir: Option<PathBuf>) -> Self {
        let holds_state_path = state_dir.map(|dir| dir.join("retention_holds.json"));
        // Fail-open-with-warning on load: a missing or corrupt state file
        // means "no holds recorded", logged by state_store.
        let holds = holds_state_path
            .as_ref()
            .and_then(|path| crate::state_store::load_json::<Vec<String>>(path))
            .unwrap_or_default();
        Self {
            config: Arc::new(RwLock::new(config)),
            log_directory,
            legal_holds: Arc::new(RwLock::new(holds)),
            last_run_stats: Arc::new(RwLock::new(None)),
            holds_state_path,
        }
    }

    /// Apply retention policy to a log file
    pub async fn apply_retention(&self, log_file: &Path) -> GuardianResult<RetentionAction> {
        let config = self.config.read().await;
        
        if !config.enabled {
            return Ok(RetentionAction::NoAction);
        }

        // Get file metadata
        let metadata = std::fs::metadata(log_file)?;
        let modified = DateTime::from_timestamp(
            metadata.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs() as i64,
            0,
        ).ok_or_else(|| GuardianError::InternalError("Invalid file timestamp".to_string()))?;

        let age_days = (Utc::now() - modified).num_days() as u32;

        // Check if file is on legal hold
        let legal_holds = self.legal_holds.read().await;
        let file_str = log_file.to_string_lossy().to_string();
        if legal_holds.contains(&file_str) {
            return Ok(RetentionAction::LegalHold);
        }

        // Get policy for this file (could be enhanced to detect event type from file)
        let policy = config.default_policy.clone();

        // Check if we should archive
        if let Some(archive_after) = policy.archive_after_days {
            if age_days >= archive_after && age_days < policy.retention_days {
                self.archive_log(log_file, &policy.archive_location).await?;
                return Ok(RetentionAction::Archived);
            }
        }

        // Check if we should delete
        if policy.deletion_enabled && age_days >= policy.retention_days {
            std::fs::remove_file(log_file)?;
            return Ok(RetentionAction::Deleted);
        }

        Ok(RetentionAction::NoAction)
    }

    /// Archive a log file
    async fn archive_log(&self, log_file: &Path, _archive_location: &Option<String>) -> GuardianResult<()> {
        // For now, just move to archive subdirectory
        // In production, this would upload to S3, Azure Blob, etc.
        let archive_dir = self.log_directory.join("archive");
        std::fs::create_dir_all(&archive_dir)?;

        let filename = log_file.file_name()
            .ok_or_else(|| GuardianError::InternalError("Invalid log file path".to_string()))?;
        let archive_path = archive_dir.join(filename);

        std::fs::rename(log_file, archive_path)?;
        Ok(())
    }

    /// Process all log files in the log directory
    pub async fn process_all_logs(&self) -> GuardianResult<RetentionStats> {
        let mut stats = RetentionStats::default();
        
        if !self.log_directory.exists() {
            return Ok(stats);
        }

        for entry in WalkDir::new(&self.log_directory)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file() && e.path().extension().map(|s| s == "jsonl").unwrap_or(false))
        {
            match self.apply_retention(entry.path()).await {
                Ok(action) => {
                    match action {
                        RetentionAction::Deleted => stats.deleted += 1,
                        RetentionAction::Archived => stats.archived += 1,
                        RetentionAction::LegalHold => stats.on_legal_hold += 1,
                        RetentionAction::NoAction => stats.no_action += 1,
                    }
                }
                Err(e) => {
                    stats.errors += 1;
                    tracing::warn!("Failed to process log file {:?}: {}", entry.path(), e);
                }
            }
        }

        *self.last_run_stats.write().await = Some(stats.clone());
        Ok(stats)
    }

    /// Get stats from the last retention run (if any)
    pub async fn get_last_stats(&self) -> RetentionStats {
        self.last_run_stats.read().await.clone().unwrap_or_default()
    }

    /// Add a file to legal hold (persisted to state_dir when configured)
    pub async fn add_legal_hold(&self, file_path: String) -> GuardianResult<()> {
        let mut legal_holds = self.legal_holds.write().await;
        if !legal_holds.contains(&file_path) {
            legal_holds.push(file_path);
        }
        self.persist_holds(&legal_holds);
        Ok(())
    }

    /// Remove a file from legal hold (persisted to state_dir when configured)
    pub async fn remove_legal_hold(&self, file_path: &str) -> GuardianResult<()> {
        let mut legal_holds = self.legal_holds.write().await;
        legal_holds.retain(|f| f != file_path);
        self.persist_holds(&legal_holds);
        Ok(())
    }

    /// Best-effort persistence of the hold list; a failure is logged and
    /// never blocks the in-memory operation.
    fn persist_holds(&self, holds: &[String]) {
        if let Some(ref path) = self.holds_state_path {
            let to_write = holds.to_vec();
            if let Err(e) = crate::state_store::save_json(path, &to_write) {
                tracing::warn!(
                    "retention: cannot persist legal holds to {}: {}",
                    path.display(),
                    e
                );
            }
        }
    }

    /// List file paths currently on legal hold
    pub async fn list_legal_holds(&self) -> Vec<String> {
        self.legal_holds.read().await.clone()
    }

    /// Get current retention configuration
    pub async fn get_config(&self) -> RetentionConfig {
        self.config.read().await.clone()
    }

    /// Update retention configuration
    pub async fn update_config(&self, config: RetentionConfig) -> GuardianResult<()> {
        *self.config.write().await = config;
        Ok(())
    }
}

/// Retention action taken
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RetentionAction {
    NoAction,
    Archived,
    Deleted,
    LegalHold,
}

/// Retention processing statistics
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RetentionStats {
    pub deleted: u64,
    pub archived: u64,
    pub on_legal_hold: u64,
    pub no_action: u64,
    pub errors: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use tokio::time::{sleep, Duration as TokioDuration};

    #[tokio::test]
    async fn test_retention_manager_creation() {
        let temp_dir = TempDir::new().unwrap();
        let log_dir = temp_dir.path().to_path_buf();
        
        let config = RetentionConfig::default();
        let manager = RetentionManager::new(config, log_dir, None);
        
        assert!(manager.log_directory.exists() || manager.log_directory.parent().unwrap().exists());
    }

    #[tokio::test]
    async fn test_retention_policy_default() {
        let policy = RetentionPolicy::default();
        assert_eq!(policy.retention_days, 90);
        assert_eq!(policy.archive_after_days, Some(30));
    }

    /// A legal hold must survive a restart: previously the hold list was
    /// in-memory only, so a restart resumed deleting held files.
    #[tokio::test]
    async fn test_legal_holds_survive_restart() {
        let dir = TempDir::new().unwrap();
        let state = dir.path().join("state");
        let log_dir_orig = dir.path().join("logs");
        std::fs::create_dir_all(&log_dir_orig).unwrap();
        let config = RetentionConfig::default();

        {
            let manager =
                RetentionManager::new(config.clone(), log_dir_orig.clone(), Some(state.clone()));
            manager
                .add_legal_hold("/var/lib/guardian/hold-me.jsonl".to_string())
                .await
                .unwrap();
        }

        // "restart": a fresh manager over the same state directory
        let restarted =
            RetentionManager::new(config, log_dir_orig.clone(), Some(state.clone()));
        assert_eq!(
            restarted.list_legal_holds().await,
            vec!["/var/lib/guardian/hold-me.jsonl".to_string()]
        );

        // and removal also persists
        restarted
            .remove_legal_hold("/var/lib/guardian/hold-me.jsonl")
            .await
            .unwrap();
        let after_removal =
            RetentionManager::new(RetentionConfig::default(), log_dir_orig, Some(state));
        assert!(after_removal.list_legal_holds().await.is_empty());
    }

    /// Holds state must never apply when no state dir is configured.
    #[tokio::test]
    async fn test_legal_holds_without_state_dir_stay_volatile() {
        let dir = TempDir::new().unwrap();
        let log_dir = dir.path().to_path_buf();
        let config = RetentionConfig::default();
        let manager = RetentionManager::new(config.clone(), log_dir, None);
        manager
            .add_legal_hold("/tmp/held.jsonl".to_string())
            .await
            .unwrap();
        assert!(manager.list_legal_holds().await.len() == 1);
    }
}


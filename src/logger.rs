//! Immutable append-only logger with cryptographic signatures

use crate::{GuardianError, GuardianResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use hmac::{Hmac, Mac};
use std::path::{Path, PathBuf};
use std::fs::{File, OpenOptions};
use std::io::{Write, BufWriter};
use std::sync::Arc;
use tokio::sync::Mutex;
use chrono::Utc;

type HmacSha256 = Hmac<Sha256>;

/// Log entry structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub event_type: String,
    pub action: serde_json::Value,
    pub verdict: serde_json::Value,
    pub metadata: serde_json::Value,
    pub signature: String,
}

/// Immutable logger with cryptographic signatures
pub struct ImmutableLogger {
    log_path: PathBuf,
    signing_key: Arc<[u8; 32]>,
    file: Arc<Mutex<BufWriter<File>>>,
    rotate_size_mb: u64,
}

impl ImmutableLogger {
    /// Create a new immutable logger with an explicit signing key (e.g. from env or secrets manager).
    pub async fn new_with_key(
        log_path: impl AsRef<Path>,
        signing_key: [u8; 32],
        rotate_size_mb: u64,
    ) -> GuardianResult<Self> {
        let log_path = log_path.as_ref().to_path_buf();
        if let Some(parent) = log_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        let writer = BufWriter::new(file);
        Ok(Self {
            log_path,
            signing_key: Arc::new(signing_key),
            file: Arc::new(Mutex::new(writer)),
            rotate_size_mb,
        })
    }

    /// Create a new immutable logger (loads or generates key from path, or generates in-memory).
    pub async fn new(
        log_path: impl AsRef<Path>,
        signing_key_path: Option<impl AsRef<Path>>,
        rotate_size_mb: u64,
    ) -> GuardianResult<Self> {
        let log_path = log_path.as_ref().to_path_buf();
        
        // Ensure log directory exists
        if let Some(parent) = log_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // Load or generate signing key
        let signing_key = if let Some(key_path) = signing_key_path {
            Self::load_or_generate_key(key_path.as_ref())?
        } else {
            Self::generate_key()?
        };

        // Open log file
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        let writer = BufWriter::new(file);

        Ok(Self {
            log_path,
            signing_key: Arc::new(signing_key),
            file: Arc::new(Mutex::new(writer)),
            rotate_size_mb,
        })
    }

    /// Load or generate signing key.
    ///
    /// A key file that exists but is not exactly 32 bytes is a hard error:
    /// silently regenerating it would mint a new key that invalidates HMAC
    /// verification of every previously signed log entry, turning a possibly
    /// truncated write into an integrity break. Restore the original key or
    /// deliberately remove the file instead.
    fn load_or_generate_key(key_path: &Path) -> GuardianResult<[u8; 32]> {
        if key_path.exists() {
            let key = std::fs::read(key_path)?;
            if key.len() == 32 {
                let mut key_array = [0u8; 32];
                key_array.copy_from_slice(&key);
                return Ok(key_array);
            }
            return Err(GuardianError::InternalError(format!(
                "signing key file {} is {} bytes, expected 32. Refusing to regenerate: \
                 a new key would break verification of previously signed log entries. \
                 Restore the original key file, or archive the old logs and remove \
                 the key file deliberately",
                key_path.display(),
                key.len()
            )));
        }

        // Generate new key
        let key = Self::generate_key()?;
        
        // Ensure directory exists
        if let Some(parent) = key_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        
        // Save key
        std::fs::write(key_path, &key)?;
        
        // Set restrictive permissions (Unix-like)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(key_path)?.permissions();
            perms.set_mode(0o600);
            std::fs::set_permissions(key_path, perms)?;
        }

        Ok(key)
    }

    /// Generate a new signing key
    fn generate_key() -> GuardianResult<[u8; 32]> {
        use rand::RngCore;
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        Ok(key)
    }

    /// Sign a log entry (public for encryption path: sign then encrypt).
    pub fn sign_entry(&self, entry: &LogEntry) -> GuardianResult<String> {
        // Create entry without signature for signing
        let mut entry_for_signing = entry.clone();
        entry_for_signing.signature = String::new();
        
        let entry_json = serde_json::to_string(&entry_for_signing)?;
        let mut mac = HmacSha256::new_from_slice(&self.signing_key[..])
            .map_err(|e| GuardianError::InternalError(format!("HMAC error: {}", e)))?;
        mac.update(entry_json.as_bytes());
        let signature = hex::encode(mac.finalize().into_bytes());
        Ok(signature)
    }

    /// Log an event
    pub async fn log(
        &self,
        event_type: &str,
        action: &serde_json::Value,
        verdict: &serde_json::Value,
        metadata: &serde_json::Value,
    ) -> GuardianResult<()> {
        // Check if rotation is needed
        self.rotate_if_needed().await?;

        // Create log entry
        let mut entry = LogEntry {
            timestamp: Utc::now().to_rfc3339(),
            event_type: event_type.to_string(),
            action: action.clone(),
            verdict: verdict.clone(),
            metadata: metadata.clone(),
            signature: String::new(),
        };

        // Sign entry
        entry.signature = self.sign_entry(&entry)?;

        // Write to file
        let entry_json = serde_json::to_string(&entry)?;
        let mut file = self.file.lock().await;
        writeln!(file, "{}", entry_json)?;
        file.flush()?;
        
        // Sync to disk (async)
        // Note: File handle will be synced when dropped, but we can't easily do async sync here
        // The flush() above is sufficient for most use cases

        Ok(())
    }

    /// Write an encrypted log line (opaque JSON of EncryptedLogEntry). Used when encryption at rest is enabled.
    pub async fn log_encrypted_line(&self, line: &str) -> GuardianResult<()> {
        self.rotate_if_needed().await?;
        let mut file = self.file.lock().await;
        writeln!(file, "{}", line)?;
        file.flush()?;
        Ok(())
    }

    /// Rotate log file if needed
    async fn rotate_if_needed(&self) -> GuardianResult<()> {
        if !self.log_path.exists() {
            return Ok(());
        }

        let metadata = std::fs::metadata(&self.log_path)?;
        let size_mb = metadata.len() / (1024 * 1024);

        if size_mb >= self.rotate_size_mb {
            let timestamp = Utc::now().format("%Y%m%d_%H%M%S");
            let rotated_path = self.log_path
                .parent()
                .unwrap()
                .join(format!("{}_{}.jsonl", 
                    self.log_path.file_stem().unwrap().to_string_lossy(),
                    timestamp));

            // Close current file
            drop(self.file.lock().await);

            // Rename
            std::fs::rename(&self.log_path, &rotated_path)?;

            // Open new file
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.log_path)?;
            *self.file.lock().await = BufWriter::new(file);
        }

        Ok(())
    }

    /// Verify a log entry signature
    pub fn verify_entry(&self, entry: &LogEntry) -> bool {
        if let Ok(signature) = self.sign_entry(entry) {
            signature == entry.signature
        } else {
            false
        }
    }

    /// Get device ID from signing key
    pub fn get_device_id(&self) -> String {
        let hash = Sha256::digest(&self.signing_key[..]);
        hex::encode(&hash[..8])  // First 16 characters
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_logger_creation() {
        let temp_dir = TempDir::new().unwrap();
        let log_path = temp_dir.path().join("test.log");
        
        let logger = ImmutableLogger::new(&log_path, None::<&Path>, 100)
            .await
            .unwrap();
        
        assert!(log_path.exists() || log_path.parent().unwrap().exists());
    }

    #[tokio::test]
    async fn test_logging() {
        let temp_dir = TempDir::new().unwrap();
        let log_path = temp_dir.path().join("test.log");
        
        let logger = ImmutableLogger::new(&log_path, None::<&Path>, 100)
            .await
            .unwrap();
        
        let action = serde_json::json!({"type": "file_write"});
        let verdict = serde_json::json!({"allowed": true});
        let metadata = serde_json::json!({});
        
        logger.log("test_event", &action, &verdict, &metadata)
            .await
            .unwrap();
        
        assert!(log_path.exists());
    }

    /// A corrupt (wrong-size) signing key file must be a hard error, never
    /// silently regenerated: a fresh key would break HMAC verification of
    /// every previously signed log entry.
    #[tokio::test]
    async fn test_corrupt_signing_key_file_is_rejected() {
        let temp_dir = TempDir::new().unwrap();
        let log_path = temp_dir.path().join("test.log");
        let key_path = temp_dir.path().join("signing.key");
        std::fs::write(&key_path, b"truncated").unwrap();

        let outcome = ImmutableLogger::new(&log_path, Some(&key_path), 100).await;

        let err_msg = match outcome {
            Err(e) => e.to_string(),
            Ok(_) => panic!("a non-32-byte key file must be rejected"),
        };
        assert!(
            err_msg.contains("Refusing to regenerate"),
            "the error must explain the integrity reason, got: {}",
            err_msg
        );
        // And the file must not have been touched.
        assert_eq!(std::fs::read(&key_path).unwrap(), b"truncated");
    }

    /// A valid 32-byte key file is loaded (not regenerated), so device_id
    /// stays stable across restarts.
    #[tokio::test]
    async fn test_valid_signing_key_file_is_reused() {
        let temp_dir = TempDir::new().unwrap();
        let log_path = temp_dir.path().join("test.log");
        let key_path = temp_dir.path().join("signing.key");

        let first = ImmutableLogger::new(&log_path, Some(&key_path), 100).await.unwrap();
        let device_id = first.get_device_id();
        drop(first);

        // "restart": the key file (32 bytes) must be loaded, so the device
        // identity derived from it is stable.
        let second = ImmutableLogger::new(&log_path, Some(&key_path), 100).await.unwrap();
        assert_eq!(second.get_device_id(), device_id);
        assert_eq!(std::fs::read(&key_path).unwrap().len(), 32);
    }
}


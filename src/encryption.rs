//! Encryption at rest for log entries

use crate::{GuardianError, GuardianResult};
use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

fn default_region() -> String {
    "us-east-1".to_string()
}

/// Encryption algorithms
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncryptionAlgorithm {
    Aes256Gcm,
    ChaCha20Poly1305, // Not implemented yet
}

/// Key source for encryption
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum KeySource {
    /// AWS KMS
    AWSKMS {
        key_id: String,
        #[serde(default = "default_region")]
        region: String,
    },
    /// Azure Key Vault
    AzureKeyVault {
        vault_url: String,
        key_name: String,
    },
    /// HashiCorp Vault
    HashiCorpVault {
        vault_url: String,
        key_path: String,
    },
    /// Local key file
    Local {
        path: std::path::PathBuf,
    },
    /// Environment variable (hex or base64, 32 bytes). Preferred in production over config.
    Env {
        env_var: String,
    },
}

/// Encryption configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptionConfig {
    /// Enable encryption
    pub enabled: bool,
    /// Encryption algorithm
    pub algorithm: EncryptionAlgorithm,
    /// Key source
    pub key_source: KeySource,
    /// Key rotation interval in days (optional)
    pub key_rotation_days: Option<u32>,
    /// Encrypt archived logs
    pub encrypt_archived: bool,
    /// Encrypt rotated logs
    pub encrypt_rotated: bool,
}

impl Default for EncryptionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            algorithm: EncryptionAlgorithm::Aes256Gcm,
            key_source: KeySource::Local {
                path: std::path::PathBuf::from("/var/lib/guardian/keys/encryption_key"),
            },
            key_rotation_days: Some(90),
            encrypt_archived: true,
            encrypt_rotated: true,
        }
    }
}

/// Encrypted log entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedLogEntry {
    pub encrypted_data: Vec<u8>,
    pub nonce: Vec<u8>,
    pub key_id: String,
    pub encryption_metadata: HashMap<String, String>,
}

/// Encryption manager
pub struct EncryptionManager {
    config: EncryptionConfig,
    cipher: Option<Aes256Gcm>,
    current_key_id: String,
}

impl EncryptionManager {
    /// Create a new encryption manager
    pub async fn new(config: EncryptionConfig) -> GuardianResult<Self> {
        let cipher = if config.enabled {
            let key_bytes = Self::load_key(&config.key_source).await?;
            let key = aes_gcm::Key::<Aes256Gcm>::from_slice(&key_bytes);
            let cipher = Aes256Gcm::new(key);
            Some(cipher)
        } else {
            None
        };

        let current_key_id = if let Some(ref c) = cipher {
            Self::generate_key_id(&config.key_source.clone().into())
        } else {
            String::new()
        };

        Ok(Self {
            config,
            cipher,
            current_key_id,
        })
    }

    /// Load encryption key from source
    async fn load_key(key_source: &KeySource) -> GuardianResult<Vec<u8>> {
        match key_source {
            KeySource::Env { env_var } => {
                let key = crate::secrets::load_key_from_env(env_var)?;
                Ok(key.to_vec())
            }
            KeySource::Local { path } => {
                if path.exists() {
                    let key_bytes = std::fs::read(path)?;
                    if key_bytes.len() < 32 {
                        return Err(GuardianError::InternalError(
                            "Encryption key must be at least 32 bytes for AES-256".to_string(),
                        ));
                    }
                    Ok(key_bytes[..32].to_vec())
                } else {
                    // Generate and save key
                    use rand::Rng;
                    let mut key_bytes = vec![0u8; 32];
                    rand::thread_rng().fill_bytes(&mut key_bytes);

                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(path, &key_bytes)?;

                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let mut perms = std::fs::metadata(path)?.permissions();
                        perms.set_mode(0o600);
                        std::fs::set_permissions(path, perms)?;
                    }

                    Ok(key_bytes)
                }
            }
            KeySource::AWSKMS { key_id, region } => {
                #[cfg(feature = "aws-kms")]
                {
                    Self::get_aws_kms_key_static(key_id, Some(region.as_str())).await
                }
                #[cfg(not(feature = "aws-kms"))]
                {
                    Err(GuardianError::InternalError(
                        "AWS KMS feature not enabled. Enable with 'aws-kms' feature flag.".to_string(),
                    ))
                }
            }
            KeySource::AzureKeyVault { vault_url, key_name } => {
                #[cfg(feature = "azure-kv")]
                {
                    Self::get_azure_keyvault_key_static(vault_url, key_name).await
                }
                #[cfg(not(feature = "azure-kv"))]
                {
                    Err(GuardianError::InternalError(
                        "Azure Key Vault feature not enabled. Enable with 'azure-kv' feature flag.".to_string(),
                    ))
                }
            }
            KeySource::HashiCorpVault { vault_url, key_path } => {
                Self::get_vault_key_static(vault_url, key_path).await
            }
        }
    }

    /// Get encryption key from AWS KMS (static method)
    #[cfg(feature = "aws-kms")]
    async fn get_aws_kms_key_static(key_id: &str, region: Option<&str>) -> GuardianResult<Vec<u8>> {
        use aws_config::{BehaviorVersion, Region};
        use aws_sdk_kms::Client;

        let region = region.unwrap_or("us-east-1");
        let region = Region::new(region.to_string());

        let sdk_config = aws_config::defaults(BehaviorVersion::latest())
            .region(region)
            .load()
            .await;

        let _client = Client::new(&sdk_config);

        // Note: For encryption at rest, we typically use GenerateDataKey to create a data key
        // encrypted with the KMS key. For now, we'll return an error suggesting to use
        // GenerateDataKey first. In production, you'd store the encrypted data key and decrypt it here.
        Err(GuardianError::InternalError(
            format!("AWS KMS key '{}' requires a data key to be generated first. Use 'aws kms generate-data-key' to create one, or implement GenerateDataKey call here.", key_id)
        ))
    }

    /// Get encryption key from Azure Key Vault (static method)
    #[cfg(feature = "azure-kv")]
    async fn get_azure_keyvault_key_static(_vault_url: &str, _key_name: &str) -> GuardianResult<Vec<u8>> {
        // Azure SDK integration - requires proper Azure SDK crates
        // For now, return error indicating Azure SDK needs to be configured
        Err(GuardianError::InternalError(
            "Azure Key Vault integration requires Azure SDK crates to be configured in Cargo.toml".to_string()
        ))
    }

    /// Get encryption key from HashiCorp Vault (static method)
    async fn get_vault_key_static(vault_url: &str, key_path: &str) -> GuardianResult<Vec<u8>> {
        use std::env;

        let client = reqwest::Client::new();

        let vault_token = env::var("VAULT_TOKEN")
            .map_err(|_| GuardianError::InternalError(
                "VAULT_TOKEN environment variable not set".to_string()
            ))?;

        let url = format!("{}/v1/{}", vault_url.trim_end_matches('/'), key_path.trim_start_matches('/'));

        let response = client
            .get(&url)
            .header("X-Vault-Token", vault_token)
            .send()
            .await
            .map_err(|e| GuardianError::InternalError(format!("Vault API error: {}", e)))?;

        if !response.status().is_success() {
            return Err(GuardianError::InternalError(format!(
                "Vault API returned status: {}",
                response.status()
            )));
        }

        let result: serde_json::Value = response.json().await
            .map_err(|e| GuardianError::InternalError(format!("Failed to parse Vault response: {}", e)))?;

        let data = result.get("data")
            .and_then(|d| d.get("data"))
            .ok_or_else(|| GuardianError::InternalError("Vault response missing 'data.data' field".to_string()))?;

        let key_str = data.get("key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| GuardianError::InternalError("Vault response missing 'key' field".to_string()))?;

        // Try to decode as hex first, then use raw bytes
        let key_bytes = if let Ok(decoded) = hex::decode(key_str) {
            decoded
        } else {
            key_str.as_bytes().to_vec()
        };

        if key_bytes.len() < 32 {
            return Err(GuardianError::InternalError(
                "Vault key must be at least 32 bytes for AES-256".to_string()
            ));
        }

        Ok(key_bytes[..32].to_vec())
    }

    /// Generate key ID from key source
    fn generate_key_id(key_source: &KeySource) -> String {
        use sha2::{Digest, Sha256};
        let key_str = match key_source {
            KeySource::Local { path } => format!("local:{}", path.display()),
            KeySource::AWSKMS { key_id, .. } => format!("aws:{}", key_id),
            KeySource::AzureKeyVault { key_name, .. } => format!("azure:{}", key_name),
            KeySource::HashiCorpVault { key_path, .. } => format!("vault:{}", key_path),
            KeySource::Env { env_var } => format!("env:{}", env_var),
        };
        let hash = Sha256::digest(key_str.as_bytes());
        hex::encode(&hash[..8])
    }

    /// Encrypt data
    pub fn encrypt(&self, data: &[u8]) -> GuardianResult<EncryptedLogEntry> {
        if !self.config.enabled {
            return Err(GuardianError::InternalError(
                "Encryption is not enabled".to_string(),
            ));
        }

        let cipher = self.cipher.as_ref().ok_or_else(|| {
            GuardianError::InternalError("Cipher not initialized".to_string())
        })?;

        // Generate random nonce (12 bytes for GCM)
        use aes_gcm::aead::generic_array::GenericArray;
        let mut nonce_bytes = [0u8; 12];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = GenericArray::from_slice(&nonce_bytes);

        // Encrypt
        let encrypted = cipher
            .encrypt(nonce, data)
            .map_err(|e| GuardianError::InternalError(format!("Encryption failed: {}", e)))?;

        let mut metadata = HashMap::new();
        metadata.insert("algorithm".to_string(), "AES-256-GCM".to_string());
        metadata.insert("key_id".to_string(), self.current_key_id.clone());

        Ok(EncryptedLogEntry {
            encrypted_data: encrypted,
            nonce: nonce.to_vec(),
            key_id: self.current_key_id.clone(),
            encryption_metadata: metadata,
        })
    }

    /// Decrypt data
    pub fn decrypt(&self, entry: &EncryptedLogEntry) -> GuardianResult<Vec<u8>> {
        if !self.config.enabled {
            return Err(GuardianError::InternalError(
                "Encryption is not enabled".to_string(),
            ));
        }

        let cipher = self.cipher.as_ref().ok_or_else(|| {
            GuardianError::InternalError("Cipher not initialized".to_string())
        })?;

        use aes_gcm::aead::generic_array::GenericArray;
        let nonce = GenericArray::from_slice(&entry.nonce);
        let decrypted = cipher
            .decrypt(nonce, entry.encrypted_data.as_ref())
            .map_err(|e| GuardianError::InternalError(format!("Decryption failed: {}", e)))?;

        Ok(decrypted)
    }

    /// Rotate encryption key
    pub async fn rotate_key(&mut self) -> GuardianResult<()> {
        // TODO: Implement key rotation
        // 1. Generate new key
        // 2. Re-encrypt all data with new key
        // 3. Update key source
        Err(GuardianError::InternalError(
            "Key rotation not yet implemented".to_string(),
        ))
    }

    /// Get current configuration
    pub fn get_config(&self) -> &EncryptionConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_encryption_decryption() {
        // The default key source is /var/lib/guardian/keys/encryption_key,
        // which a non-root test run cannot write. Pin the key inside a temp
        // directory so the test exercises encryption, not file permissions.
        let dir = tempfile::TempDir::new().unwrap();
        let config = EncryptionConfig {
            enabled: true,
            key_source: KeySource::Local {
                path: dir.path().join("encryption_key"),
            },
            ..Default::default()
        };

        let manager = EncryptionManager::new(config).await.unwrap();

        let data = b"test data";
        let encrypted = manager.encrypt(data).unwrap();
        let decrypted = manager.decrypt(&encrypted).unwrap();

        assert_eq!(data, decrypted.as_slice());
    }
}

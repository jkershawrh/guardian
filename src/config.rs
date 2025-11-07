//! Configuration management for Guardian Agent

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Guardian Agent configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuardianConfig {
    /// Policy file paths
    pub policy_paths: Vec<PathBuf>,
    
    /// Inline policies
    pub policies: Vec<String>,
    
    /// OPA server URL (if using OPA server mode)
    pub opa_url: Option<String>,
    
    /// Log file path
    pub log_path: PathBuf,
    
    /// Signing key path (auto-generated if not provided)
    pub signing_key_path: Option<PathBuf>,
    
    /// Cache configuration
    pub cache: CacheConfig,
    
    /// Rate limiting configuration
    pub rate_limiting: RateLimitConfig,
}

/// Cache configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheConfig {
    pub enabled: bool,
    pub ttl_seconds: u64,
    pub max_size: usize,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ttl_seconds: 300,
            max_size: 1000,
        }
    }
}

/// Rate limiting configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitConfig {
    pub enabled: bool,
    pub default_capacity: usize,
    pub default_refill_rate: f64,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            default_capacity: 100,
            default_refill_rate: 10.0,
        }
    }
}

impl Default for GuardianConfig {
    fn default() -> Self {
        Self {
            policy_paths: Vec::new(),
            policies: Vec::new(),
            opa_url: None,
            log_path: PathBuf::from("/var/lib/guardian/log.jsonl"),
            signing_key_path: None,
            cache: CacheConfig::default(),
            rate_limiting: RateLimitConfig::default(),
        }
    }
}

impl GuardianConfig {
    /// Load configuration from YAML file
    pub fn from_file(path: &PathBuf) -> crate::GuardianResult<Self> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| crate::GuardianError::ConfigError(format!("Failed to read config file: {}", e)))?;
        let config: GuardianConfig = serde_yaml::from_str(&content)
            .map_err(|e| crate::GuardianError::ConfigError(format!("Failed to parse YAML: {}", e)))?;
        Ok(config)
    }

    /// Save configuration to YAML file
    pub fn to_file(&self, path: &PathBuf) -> crate::GuardianResult<()> {
        let content = serde_yaml::to_string(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }
}


//! Configuration management for Guardian Agent

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use crate::retention::RetentionConfig;
use crate::pii::PIIDetectorConfig;
use crate::encryption::EncryptionConfig;
use crate::rbac::AccessControlConfig;
use crate::reasoner::ReasonerConfig;
use crate::mcp::MCPMonitorConfig;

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
    /// Environment variable for signing key (hex or base64, 32 bytes). Preferred over signing_key_path in production.
    pub signing_key_env: Option<String>,
    
    /// Cache configuration
    pub cache: CacheConfig,
    
    /// Rate limiting configuration
    pub rate_limiting: RateLimitConfig,
    
    /// Retention configuration
    #[serde(default)]
    pub retention: RetentionConfig,
    
    /// PII detection configuration
    #[serde(default)]
    pub pii: PIIDetectorConfig,
    
    /// Encryption configuration
    #[serde(default)]
    pub encryption: EncryptionConfig,
    
    /// RBAC configuration
    #[serde(default)]
    pub rbac: AccessControlConfig,

    /// LLM Reasoner configuration
    #[serde(default)]
    pub reasoner: ReasonerConfig,

    /// Capability gate configuration
    #[serde(default)]
    pub capabilities: CapabilityConfig,

    /// MCP monitoring configuration
    #[serde(default)]
    pub mcp: MCPMonitorConfig,

    /// API authentication configuration
    #[serde(default)]
    pub auth: AuthConfig,

    /// TLS configuration (HTTPS)
    #[serde(default)]
    pub tls: TlsConfig,

    /// CORS configuration (allowed origins; empty = same-origin only when server feature)
    #[serde(default)]
    pub cors: CorsConfig,

    /// Audit logging for admin operations
    #[serde(default)]
    pub audit: AuditConfig,

    /// Structured (tracing) log level and format
    #[serde(default)]
    pub logging: LoggingConfig,

    /// Directory for durable component state (legal holds, MFA secrets,
    /// the admin audit journal, RBAC users added at runtime). Defaults to
    /// `<parent of log_path>/state`.
    #[serde(default)]
    pub state_dir: Option<PathBuf>,

    /// Backup scheduling and destination (local and optional cloud)
    #[serde(default)]
    pub backup: BackupConfig,
}

/// Structured logging configuration (tracing subscriber)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoggingConfig {
    /// Log level: error, warn, info, debug, trace (or e.g. guardian=debug)
    #[serde(default = "default_log_level")]
    pub level: String,
    /// Emit logs as JSON (one JSON object per line)
    #[serde(default)]
    pub json_format: bool,
}

fn default_log_level() -> String {
    "info".to_string()
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".to_string(),
            json_format: false,
        }
    }
}

/// Audit log configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditConfig {
    /// Enable audit logging for admin operations
    #[serde(default)]
    pub enabled: bool,
    /// Maximum number of audit entries to retain in memory
    #[serde(default = "default_audit_max_entries")]
    pub max_entries: usize,
}

fn default_audit_max_entries() -> usize {
    10_000
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_entries: 10_000,
        }
    }
}

/// CORS configuration (replace permissive in production).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorsConfig {
    /// Allowed origins (e.g. ["https://app.example.com"]). Empty = no CORS (same-origin).
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    /// Allow credentials (cookies). Default false.
    #[serde(default)]
    pub allow_credentials: bool,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            allowed_origins: Vec::new(),
            allow_credentials: false,
        }
    }
}

/// Backup configuration (scheduling and destination)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupConfig {
    /// Enable scheduled backups
    #[serde(default)]
    pub enabled: bool,
    /// Cron schedule (e.g. "0 3 * * *" = daily at 3am)
    #[serde(default = "default_backup_cron")]
    pub cron_schedule: String,
    /// Local directory to write backups (required when enabled)
    pub local_path: Option<PathBuf>,
    /// S3 bucket for cloud backup (optional; requires aws-s3 feature)
    #[serde(default)]
    pub s3_bucket: Option<String>,
    /// S3 region (e.g. us-east-1)
    #[serde(default)]
    pub s3_region: Option<String>,
    /// Azure Blob container for cloud backup (optional; requires azure-blob feature)
    #[serde(default)]
    pub azure_container: Option<String>,
}

fn default_backup_cron() -> String {
    "0 3 * * *".to_string()
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            cron_schedule: "0 3 * * *".to_string(),
            local_path: None,
            s3_bucket: None,
            s3_region: None,
            azure_container: None,
        }
    }
}

/// API authentication configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Whether API authentication is required
    pub enabled: bool,
    /// JWT secret for validating Bearer tokens (use env GUARDIAN_JWT_SECRET in production)
    pub jwt_secret: Option<String>,
    /// Static API keys: map of key -> user_id for service-to-service auth
    #[serde(default)]
    pub api_keys: std::collections::HashMap<String, String>,
    /// Paths that do not require authentication (e.g. /health)
    #[serde(default)]
    pub public_paths: Vec<String>,
    /// Account lockout: enable after N failed auth attempts
    #[serde(default)]
    pub lockout_enabled: bool,
    /// Max failed attempts before lockout
    #[serde(default = "default_lockout_max_attempts")]
    pub lockout_max_attempts: u32,
    /// Lockout duration in minutes
    #[serde(default = "default_lockout_duration_minutes")]
    pub lockout_duration_minutes: u64,
    /// Session management: track sessions per user with expiry and concurrent limit
    #[serde(default)]
    pub session_enabled: bool,
    /// Session TTL in minutes (inactivity expiry)
    #[serde(default = "default_session_ttl_minutes")]
    pub session_ttl_minutes: u64,
    /// Max concurrent sessions per user (0 = unlimited)
    #[serde(default = "default_max_sessions_per_user")]
    pub max_sessions_per_user: usize,
    /// MFA TOTP issuer name (shown in authenticator apps)
    #[serde(default)]
    pub mfa_issuer: Option<String>,
}

fn default_lockout_max_attempts() -> u32 {
    5
}
fn default_lockout_duration_minutes() -> u64 {
    15
}
fn default_session_ttl_minutes() -> u64 {
    60
}
fn default_max_sessions_per_user() -> usize {
    10
}

/// TLS configuration for HTTPS
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TlsConfig {
    /// Enable TLS (HTTPS)
    pub enabled: bool,
    /// Path to TLS certificate (PEM)
    pub cert_path: PathBuf,
    /// Path to TLS private key (PEM)
    pub key_path: PathBuf,
    /// Optional: path to CA cert(s) for client certificate verification (mTLS)
    pub client_ca_path: Option<PathBuf>,
    /// Minimum TLS version (e.g. "1.2", "1.3")
    #[serde(default)]
    pub min_version: String,
}

impl Default for TlsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            cert_path: PathBuf::from("/etc/guardian/tls/cert.pem"),
            key_path: PathBuf::from("/etc/guardian/tls/key.pem"),
            client_ca_path: None,
            min_version: "1.2".to_string(),
        }
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            // Secure by default since 0.3.0: a Guardian server started with
            // no configuration at all refuses unauthenticated calls on
            // everything except the health endpoints. Deployments opt out
            // explicitly (auth.enabled=false in config) and receive a loud
            // startup warning when they do.
            enabled: true,
            jwt_secret: None,
            api_keys: std::collections::HashMap::new(),
            public_paths: vec!["/health".to_string(), "/health/live".to_string(), "/health/ready".to_string()],
            lockout_enabled: false,
            lockout_max_attempts: 5,
            lockout_duration_minutes: 15,
            session_enabled: false,
            session_ttl_minutes: 60,
            max_sessions_per_user: 10,
            mfa_issuer: Some("Guardian Agent".to_string()),
        }
    }
}

/// Capability gate configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityConfig {
    pub ttl_seconds: u64,
    pub algorithm: String,
}

impl Default for CapabilityConfig {
    fn default() -> Self {
        Self {
            ttl_seconds: 300,
            algorithm: "HS256".to_string(),
        }
    }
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
            signing_key_env: None,
            cache: CacheConfig::default(),
            rate_limiting: RateLimitConfig::default(),
            retention: RetentionConfig::default(),
            pii: PIIDetectorConfig::default(),
            encryption: EncryptionConfig::default(),
            rbac: AccessControlConfig::default(),
            reasoner: ReasonerConfig::default(),
            capabilities: CapabilityConfig {
                ttl_seconds: 300,
                algorithm: "HS256".to_string(),
            },
            mcp: MCPMonitorConfig::default(),
            auth: AuthConfig::default(),
            tls: TlsConfig::default(),
            cors: CorsConfig::default(),
            audit: AuditConfig::default(),
            logging: LoggingConfig::default(),
            state_dir: None,
            backup: BackupConfig::default(),
        }
    }
}

impl GuardianConfig {
    /// The directory durable component state lives in: `state_dir` when
    /// configured, otherwise `<parent of log_path>/state` (e.g.
    /// `/var/lib/guardian/state` for the default log path).
    pub fn effective_state_dir(&self) -> PathBuf {
        if let Some(ref dir) = self.state_dir {
            return dir.clone();
        }
        self.log_path
            .parent()
            .map(|p| p.join("state"))
            .unwrap_or_else(|| PathBuf::from("state"))
    }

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


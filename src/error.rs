//! Error types for Guardian Agent
//! Provides sanitization for production to avoid leaking internal details to clients.

use std::env;
use thiserror::Error;

/// Result type for Guardian operations
pub type GuardianResult<T> = Result<T, GuardianError>;

/// When true, client-facing error messages may include more detail (dev only).
fn is_debug_mode() -> bool {
    env::var("GUARDIAN_DEBUG").as_deref() == Ok("1")
        || env::var("GUARDIAN_DEBUG").as_deref() == Ok("true")
}

/// Error types for Guardian Agent
#[derive(Error, Debug)]
pub enum GuardianError {
    #[error("Policy validation error: {0}")]
    PolicyValidation(String),

    #[error("OPA error: {0}")]
    OpaError(String),

    #[error("JWT error: {0}")]
    JwtError(String),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    SerializationError(#[from] serde_json::Error),

    #[error("YAML error: {0}")]
    YamlError(#[from] serde_yaml::Error),

    #[error("Configuration error: {0}")]
    ConfigError(String),

    #[error("Cache error: {0}")]
    CacheError(String),

    #[error("Rate limit exceeded: {0}")]
    RateLimitExceeded(String),

    #[error("Internal error: {0}")]
    InternalError(String),

    #[error("System time error: {0}")]
    SystemTimeError(#[from] std::time::SystemTimeError),
}

impl From<jsonwebtoken::errors::Error> for GuardianError {
    fn from(err: jsonwebtoken::errors::Error) -> Self {
        GuardianError::JwtError(err.to_string())
    }
}

impl From<reqwest::Error> for GuardianError {
    fn from(err: reqwest::Error) -> Self {
        GuardianError::OpaError(format!("HTTP error: {}", err))
    }
}

impl GuardianError {
    /// Return a message safe to send to clients (no paths, stack traces, or internal details in production).
    pub fn sanitize_for_client(&self) -> String {
        if is_debug_mode() {
            return self.to_string();
        }
        match self {
            GuardianError::PolicyValidation(_) => "Policy validation failed".to_string(),
            GuardianError::OpaError(_) => "Policy engine error".to_string(),
            GuardianError::JwtError(_) => "Authentication error".to_string(),
            GuardianError::IoError(_) => "I/O error".to_string(),
            GuardianError::SerializationError(_) => "Invalid request format".to_string(),
            GuardianError::YamlError(_) => "Configuration error".to_string(),
            GuardianError::ConfigError(_) => "Configuration error".to_string(),
            GuardianError::CacheError(_) => "Cache error".to_string(),
            GuardianError::RateLimitExceeded(_) => "Rate limit exceeded".to_string(),
            GuardianError::InternalError(_) => "Internal error".to_string(),
            GuardianError::SystemTimeError(_) => "System error".to_string(),
        }
    }
}


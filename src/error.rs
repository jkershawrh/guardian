//! Error types for Guardian Agent

use thiserror::Error;

/// Result type for Guardian operations
pub type GuardianResult<T> = Result<T, GuardianError>;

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


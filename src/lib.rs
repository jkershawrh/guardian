//! Guardian Agent - High-performance core written in Rust
//!
//! This crate provides the core functionality for Guardian Agent:
//! - Policy validation with OPA
//! - Immutable logging with cryptographic signatures
//! - Capability gates (JWT tokens)
//! - High-performance HTTP server

pub mod policy_validator;
pub mod logger;
pub mod capability_gate;
pub mod config;
pub mod error;
pub mod metrics;
pub mod agent;
pub mod state_store;
pub mod retention;
pub mod pii;
pub mod encryption;
pub mod rbac;
pub mod compliance;
pub mod forensics;
pub mod tenant;
pub mod chain_of_custody;
pub mod regulatory_mapping;
pub mod analytics;
pub mod reasoner;
pub mod mcp;
pub mod middleware;
pub mod secrets;
pub mod audit;
pub mod backup;

#[cfg(feature = "mfa")]
pub mod mfa;

#[cfg(test)]
mod error_tests {
    mod tests {
        use crate::{GuardianError, GuardianResult};
        use std::io;

        #[test]
        fn test_error_display() {
            let err = GuardianError::PolicyValidation("test error".to_string());
            assert!(err.to_string().contains("Policy validation error"));
            assert!(err.to_string().contains("test error"));
        }

        #[test]
        fn test_error_from_io() {
            let io_err = io::Error::new(io::ErrorKind::NotFound, "file not found");
            let guardian_err: GuardianError = io_err.into();
            match guardian_err {
                GuardianError::IoError(_) => {}
                _ => panic!("Expected IoError"),
            }
        }

        #[test]
        fn test_error_from_json() {
            let invalid_json = "{ invalid json }";
            let json_err = serde_json::from_str::<serde_json::Value>(invalid_json).unwrap_err();
            let guardian_err: GuardianError = json_err.into();
            match guardian_err {
                GuardianError::SerializationError(_) => {}
                _ => panic!("Expected SerializationError"),
            }
        }

        #[test]
        fn test_error_from_yaml() {
            let invalid_yaml = "invalid: yaml: [";
            let yaml_err = serde_yaml::from_str::<serde_json::Value>(invalid_yaml).unwrap_err();
            let guardian_err: GuardianError = yaml_err.into();
            match guardian_err {
                GuardianError::YamlError(_) => {}
                _ => panic!("Expected YamlError"),
            }
        }
    }
}

#[cfg(feature = "server")]
pub mod server;

#[cfg(feature = "python")]
pub mod python;

// Re-export main types
pub use policy_validator::PolicyValidator;
pub use logger::ImmutableLogger;
pub use capability_gate::CapabilityGate;
pub use config::GuardianConfig;
pub use error::{GuardianError, GuardianResult};
pub use metrics::MetricsCollector;
pub use agent::GuardianAgent;
pub use retention::{RetentionManager, RetentionConfig, RetentionPolicy};
pub use pii::{PIIDetector, PIIDetectorConfig};
pub use encryption::{EncryptionManager, EncryptionConfig};
pub use rbac::{AccessControl, AccessControlConfig, Role, Permission, User};
pub use compliance::{ComplianceReporter, ComplianceReport, ComplianceFramework, DateRange as ComplianceDateRange};
pub use forensics::{ForensicEngine, LogQuery, QueryResult, DateRange as ForensicDateRange, SortOrder};
pub use tenant::{TenantManager, Tenant, TenantContext};
pub use chain_of_custody::{ChainOfCustodyManager, ChainOfCustody, TimestampToken};
pub use regulatory_mapping::{RegulatoryMapper, GapAnalysis, Gap};
pub use analytics::{AnalyticsEngine, Anomaly, ComplianceRiskScore};
pub use reasoner::{LLMReasoner, ReasonerConfig, ReasoningResult};
pub use mcp::{MCPMonitor, MCPMonitorConfig, MCPMessage, ParsedMCPMessage, MCPMonitorResult, MCPDirection, MCPMethod};
pub use config::{AuthConfig, TlsConfig, RateLimitConfig, CorsConfig, AuditConfig, BackupConfig};
pub use backup::{BackupManager, BackupResult};

#[cfg(feature = "mfa")]
pub use mfa::{MfaStore, MfaSetupResult};
pub use audit::{AuditLog, AuditEntry, AuditFilter};
pub use middleware::{
    AuthUser, AuthSource, RateLimitStore, LockoutStore, SessionStore, client_key_from_request,
    sanitize_path, validate_id, validate_framework, validate_json_structure,
    MAX_ID_LEN,
};

#[cfg(feature = "server")]
pub use server::{create_router, start_server, ServerState};

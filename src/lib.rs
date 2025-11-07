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

#[cfg(feature = "server")]
pub use server::{create_router, start_server, ServerState};

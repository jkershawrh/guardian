//! Guardian Agent HTTP server (Rust)

use guardian::{
    GuardianConfig, GuardianAgent, ServerState, start_server,
};
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize tracing
    tracing_subscriber::fmt::init();

    // Load configuration
    let config_path = std::env::var("GUARDIAN_CONFIG")
        .unwrap_or_else(|_| "guardian.yaml".to_string());
    let config = GuardianConfig::from_file(&PathBuf::from(config_path))
        .unwrap_or_else(|_| GuardianConfig::default());

    // Initialize agent
    let agent = Arc::new(GuardianAgent::new(config).await?);

    // Create server state
    let state = ServerState {
        agent,
    };

    // Get port from environment or default
    let port = std::env::var("PORT")
        .unwrap_or_else(|_| "8080".to_string())
        .parse::<u16>()
        .unwrap_or(8080);

    // Start server
    tracing::info!("Starting Guardian Agent server on port {}", port);
    start_server(state, port).await?;

    Ok(())
}


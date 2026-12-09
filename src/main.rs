//! Guardian Agent HTTP server (Rust)

use guardian::{
    GuardianConfig, GuardianAgent, ServerState, start_server,
    middleware::{RateLimitStore, LockoutStore, SessionStore},
    BackupManager,
};
#[cfg(feature = "mfa")]
use guardian::MfaStore;
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;
use tokio_cron_scheduler::{Job, JobScheduler};

/// Convert 5-field cron (min hour day month dow) to 6-field (sec min hour day month dow) for tokio-cron-scheduler.
fn retention_cron_to_six_field(cron: &str) -> String {
    let parts: Vec<&str> = cron.split_whitespace().collect();
    if parts.len() == 5 {
        format!("0 {}", cron) // prepend second 0
    } else {
        cron.to_string()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Load configuration first (needed for log level and format)
    let config_path = std::env::var("GUARDIAN_CONFIG")
        .unwrap_or_else(|_| "guardian.yaml".to_string());
    let config_path_buf = PathBuf::from(&config_path);
    let explicit_config = std::env::var("GUARDIAN_CONFIG").is_ok();
    let config = if config_path_buf.exists() {
        // A config file is present (or was explicitly requested): a parse
        // failure must be fatal. Silently falling back to defaults would
        // disable every configured compliance feature without any signal.
        GuardianConfig::from_file(&config_path_buf).unwrap_or_else(|e| {
            eprintln!("guardian-server: config file '{config_path}' failed to load: {e}");
            eprintln!(
                "guardian-server: refusing to fall back to defaults; fix the file or unset GUARDIAN_CONFIG"
            );
            std::process::exit(2);
        })
    } else if explicit_config {
        eprintln!(
            "guardian-server: GUARDIAN_CONFIG points to '{config_path}', which does not exist"
        );
        std::process::exit(2);
    } else {
        // No explicit config and no ./guardian.yaml in the working directory:
        // documented defaults. Logging is not initialized yet, so use stderr.
        eprintln!(
            "guardian-server: no config file at '{config_path}'; running with built-in defaults"
        );
        GuardianConfig::default()
    };

    // Initialize tracing with configurable level and JSON format
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(&config.logging.level));
    if config.logging.json_format {
        tracing_subscriber::fmt()
            .json()
            .with_env_filter(env_filter)
            .with_target(true)
            .init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .with_target(true)
            .init();
    }

    // Configuration posture warnings: secure-by-default since 0.3.0 - the
    // default has authentication ON. Opting out is allowed but is loud.
    if !config.auth.enabled {
        tracing::warn!(
            "API authentication is OPTED OUT (auth.enabled=false): every endpoint, \
             including admin, retention and RBAC routes, is open to any network \
             peer. Safe only on loopback or behind an authenticating reverse \
             proxy. Enable auth (api_keys or jwt_secret) and rbac for per-route \
             role enforcement"
        );
    } else if config.auth.api_keys.is_empty() && config.auth.jwt_secret.is_none() {
        tracing::warn!(
            "API authentication is enabled but no api_keys and no jwt_secret are \
             configured: clients cannot authenticate - every non-public route \
             will return 401 until credentials are configured"
        );
    }
    if config.auth.enabled && !config.rbac.enabled {
        tracing::warn!(
            "Authentication is enabled but RBAC is disabled (rbac.enabled=false): \
             any authenticated user can call every endpoint. Set \
             rbac.enabled=true for per-route role enforcement"
        );
    }

    // Rate limit config and store (from config before agent consumes it)
    let rate_limit_config = config.rate_limiting.clone();
    let rate_limit_store = Arc::new(RateLimitStore::new(
        rate_limit_config.default_capacity,
        rate_limit_config.default_refill_rate,
    ));

    // Retention config for scheduler (before agent consumes config)
    let retention_config = config.retention.clone();
    let cors_config = config.cors.clone();
    let backup_config = config.backup.clone();
    let log_path = config.log_path.clone();
    let state_dir = config.effective_state_dir();
    tracing::info!("Guardian state directory: {}", state_dir.display());

    // Initialize agent
    let agent = Arc::new(GuardianAgent::new(config).await?);

    // Start retention cron job when retention is enabled
    if retention_config.enabled {
        let cron_expr = retention_cron_to_six_field(&retention_config.cron_schedule);
        if let Ok(schedule) = cron_expr.parse::<cron::Schedule>() {
            let agent_retention = agent.clone();
            let job = Job::new_async(schedule, move |_uuid, _lock| {
                let a = agent_retention.clone();
                Box::pin(async move {
                    if let Err(e) = a.process_retention().await {
                        tracing::warn!("Retention job failed: {}", e);
                    }
                })
            });
            if let Ok(job) = job {
                if let Ok(sched) = JobScheduler::new().await {
                    if sched.add(job).await.is_ok() {
                        tokio::spawn(async move {
                            let _ = sched.start().await;
                        });
                        tracing::info!("Retention scheduler started (cron: {})", retention_config.cron_schedule);
                    }
                }
            }
        }
    }

    // Backup: create manager and optional cron job
    let config_path = std::env::var("GUARDIAN_CONFIG").ok().map(PathBuf::from);
    let (backup_manager, last_backup_result) = if backup_config.enabled && backup_config.local_path.is_some() {
        let manager = BackupManager::new(
            backup_config.clone(),
            log_path.clone(),
            config_path.clone(),
        );
        let backup_manager = Arc::new(manager);
        let last_result = Arc::new(tokio::sync::RwLock::new(None));
        let cron_expr = {
            let parts: Vec<&str> = backup_config.cron_schedule.split_whitespace().collect();
            if parts.len() == 5 {
                format!("0 {}", backup_config.cron_schedule)
            } else {
                backup_config.cron_schedule.clone()
            }
        };
        if let Ok(schedule) = cron_expr.parse::<cron::Schedule>() {
            let backup_manager_job = backup_manager.clone();
            let last_result_job = last_result.clone();
            let job = tokio_cron_scheduler::Job::new_async(schedule, move |_uuid, _lock| {
                let mgr = backup_manager_job.clone();
                let last = last_result_job.clone();
                Box::pin(async move {
                    if let Ok(result) = mgr.run_backup().await {
                        let mut w = last.write().await;
                        *w = Some(result);
                    }
                })
            });
            if let Ok(job) = job {
                if let Ok(sched) = tokio_cron_scheduler::JobScheduler::new().await {
                    if sched.add(job).await.is_ok() {
                        tokio::spawn(async move {
                            let _ = sched.start().await;
                        });
                        tracing::info!("Backup scheduler started (cron: {})", backup_config.cron_schedule);
                    }
                }
            }
        }
        (Some(backup_manager), last_result)
    } else {
        (None, Arc::new(tokio::sync::RwLock::new(None)))
    };

    // Create server state (auth and TLS config from agent)
    let mut auth_config = agent.auth_config().clone();
    // Resolve JWT secret from env if not in config (production: GUARDIAN_JWT_SECRET)
    if auth_config.jwt_secret.is_none() {
        auth_config.jwt_secret = std::env::var("GUARDIAN_JWT_SECRET").ok();
    }
    let tls_config = agent.tls_config().clone();
    let lockout_store = Arc::new(LockoutStore::new(
        auth_config.lockout_max_attempts,
        auth_config.lockout_duration_minutes,
    ));
    let session_store = Arc::new(SessionStore::new(
        auth_config.session_ttl_minutes,
        auth_config.max_sessions_per_user,
    ));
    #[cfg(feature = "mfa")]
    let mfa_store = Some(Arc::new(MfaStore::new(
        auth_config.mfa_issuer.clone().unwrap_or_else(|| "Guardian Agent".to_string()),
        Some(state_dir.clone()),
    )));

    let state = ServerState {
        agent,
        auth_config,
        tls_config,
        rate_limit_config,
        rate_limit_store,
        lockout_store,
        session_store,
        cors_config,
        #[cfg(feature = "mfa")]
        mfa_store,
        backup_manager,
        last_backup_result,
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


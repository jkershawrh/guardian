//! HTTP server for Guardian Agent using Axum

use axum::{
    extract::{Extension, Json, Path, Query, Request, State},
    http::StatusCode,
    middleware,
    response::Json as ResponseJson,
    routing::{get, post, put, delete},
    Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;
use jsonwebtoken::{decode, DecodingKey, Validation};
use crate::middleware::{AuthUser, AuthSource};

use crate::{
    GuardianAgent, GuardianError,
    middleware::{
        request_id_middleware, request_size_middleware,
        security_headers_middleware,
        RateLimitStore, LockoutStore, SessionStore, client_key_from_request,
        validate_id, validate_framework, MAX_ID_LEN,
    },
    rbac::Permission,
    config::{AuthConfig, TlsConfig, RateLimitConfig, CorsConfig},
};
#[cfg(feature = "mfa")]
use crate::MfaStore;
use tower_http::cors::AllowOrigin;
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};

/// Server error that logs full detail and returns sanitized message to client.
struct ServerError(GuardianError);

impl From<GuardianError> for ServerError {
    fn from(e: GuardianError) -> Self {
        tracing::error!("{}", e);
        ServerError(e)
    }
}

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        let body = serde_json::json!({ "error": self.0.sanitize_for_client() });
        (StatusCode::INTERNAL_SERVER_ERROR, ResponseJson(body)).into_response()
    }
}

/// Server state
#[derive(Clone)]
pub struct ServerState {
    pub agent: Arc<GuardianAgent>,
    /// Auth config for API authentication (when enabled)
    pub auth_config: AuthConfig,
    /// TLS config for HTTPS (when enabled)
    pub tls_config: TlsConfig,
    /// Rate limit config (when enabled)
    pub rate_limit_config: RateLimitConfig,
    /// Rate limit store (per-IP token bucket)
    pub rate_limit_store: Arc<RateLimitStore>,
    /// Lockout store (per-IP after N failed auth attempts)
    pub lockout_store: Arc<LockoutStore>,
    /// Session store (per-user sessions with TTL and concurrent limit)
    pub session_store: Arc<SessionStore>,
    /// CORS configuration
    pub cors_config: CorsConfig,
    /// MFA store (TOTP secrets); present when MFA feature is enabled
    #[cfg(feature = "mfa")]
    pub mfa_store: Option<Arc<MfaStore>>,
    /// Backup manager (when backup is enabled)
    pub backup_manager: Option<Arc<crate::BackupManager>>,
    /// Last backup result (for GET /admin/backup/status)
    pub last_backup_result: Arc<RwLock<Option<crate::BackupResult>>>,
}

/// Rate limiting middleware: returns 429 when over limit and adds rate limit headers.
pub async fn rate_limit_middleware(
    State(state): State<ServerState>,
    request: Request,
    next: middleware::Next,
) -> Result<axum::response::Response, StatusCode> {
    if !state.rate_limit_config.enabled {
        return Ok(next.run(request).await);
    }
    let key = client_key_from_request(&request);
    let (allowed, remaining) = state.rate_limit_store.check(&key);
    let capacity = state.rate_limit_config.default_capacity;
    if !allowed {
        let mut response = axum::response::Response::new(
            axum::body::Body::from("Too Many Requests"),
        );
        *response.status_mut() = StatusCode::TOO_MANY_REQUESTS;
        response.headers_mut().insert(
            axum::http::header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("1"),
        );
        response.headers_mut().insert(
            axum::http::header::HeaderName::from_static("x-ratelimit-limit"),
            axum::http::HeaderValue::from_str(&capacity.to_string()).unwrap_or_else(|_| axum::http::HeaderValue::from_static("100")),
        );
        response.headers_mut().insert(
            axum::http::header::HeaderName::from_static("x-ratelimit-remaining"),
            axum::http::HeaderValue::from_static("0"),
        );
        return Ok(response);
    }
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        axum::http::header::HeaderName::from_static("x-ratelimit-limit"),
        axum::http::HeaderValue::from_str(&capacity.to_string()).unwrap_or_else(|_| axum::http::HeaderValue::from_static("100")),
    );
    response.headers_mut().insert(
        axum::http::header::HeaderName::from_static("x-ratelimit-remaining"),
        axum::http::HeaderValue::from_str(&remaining.to_string()).unwrap_or_else(|_| axum::http::HeaderValue::from_static("99")),
    );
    Ok(response)
}

/// Map a request path to the permission required to call it.
///
/// Routes returning `None` are available to any authenticated caller (the
/// validation API, metrics, MFA self-service) or, when authentication is
/// disabled, to everyone. Routes returning `Some(permission)` are enforced
/// per route by `rbac_middleware` once `auth.enabled` and `rbac.enabled`
/// are both set.
///
/// Grouping rationale: RBAC/user and tenant management is administrative
/// (ManageRBAC); retention, legal holds and backups are data lifecycle
/// (ManageRetention); key and encryption settings are ManageEncryption;
/// policy reload and MCP policy config are ManagePolicies; the PII test
/// endpoint returns unredacted values and the admin audit trail exposes
/// privileged activity, so both require an unfiltered log read (ReadLogs);
/// forensics, chain-of-custody, analytics and regulatory endpoints read
/// log-derived data (ReadLogsFiltered); compliance report generation is
/// ExportLogs.
fn required_permission(path: &str) -> Option<Permission> {
    match path {
        p if p.starts_with("/rbac") => Some(Permission::ManageRBAC),
        p if p.starts_with("/tenants") => Some(Permission::ManageRBAC),
        p if p.starts_with("/retention") => Some(Permission::ManageRetention),
        p if p.starts_with("/legal-hold") => Some(Permission::ManageRetention),
        p if p.starts_with("/admin/backup") => Some(Permission::ManageRetention),
        p if p.starts_with("/encryption") => Some(Permission::ManageEncryption),
        "/policies/reload" => Some(Permission::ManagePolicies),
        p if p.starts_with("/mcp/config") => Some(Permission::ManagePolicies),
        p if p.starts_with("/pii") => Some(Permission::ReadLogs),
        p if p.starts_with("/admin/audit") => Some(Permission::ReadLogs),
        p if p.starts_with("/forensics") => Some(Permission::ReadLogsFiltered),
        p if p.starts_with("/chain-of-custody") => Some(Permission::ReadLogsFiltered),
        p if p.starts_with("/analytics") => Some(Permission::ReadLogsFiltered),
        p if p.starts_with("/regulatory") => Some(Permission::ReadLogsFiltered),
        p if p.starts_with("/compliance") => Some(Permission::ExportLogs),
        _ => None,
    }
}

/// Authorization middleware: enforces per-route RBAC permissions.
///
/// Must run *inside* `auth_middleware` (applied before it in the layer
/// stack, so auth executes first), because it authorizes the `AuthUser`
/// that authentication established. When authentication is disabled there
/// is no principal to authorize, so it allows every request through and
/// `main.rs` warns loudly at startup instead. When RBAC is disabled
/// (`rbac.enabled=false`), `GuardianAgent::check_permission` allows all
/// authenticated callers, preserving the documented authentication-only
/// posture.
pub async fn rbac_middleware(
    State(state): State<ServerState>,
    request: Request,
    next: middleware::Next,
) -> Result<axum::response::Response, StatusCode> {
    if !state.auth_config.enabled {
        return Ok(next.run(request).await);
    }
    let path = request.uri().path().to_string();
    let Some(permission) = required_permission(&path) else {
        return Ok(next.run(request).await);
    };
    let user_id = request
        .extensions()
        .get::<AuthUser>()
        .map(|user| user.user_id.clone());
    let Some(user_id) = user_id else {
        // Protected route with auth enabled but no authenticated principal:
        // the auth middleware only sets AuthUser on success, so this is
        // unreachable in practice; deny defensively.
        return Err(StatusCode::UNAUTHORIZED);
    };
    if state.agent.check_permission(&user_id, permission).await {
        Ok(next.run(request).await)
    } else {
        state
            .agent
            .record_audit(
                &user_id,
                "rbac_denied",
                "permission",
                &path,
                false,
                Some(serde_json::json!({
                    "permission": format!("{:?}", permission),
                })),
            )
            .await;
        tracing::warn!(
            "rbac: denied {} on {} for user {}",
            format!("{:?}", permission),
            path,
            user_id
        );
        Err(StatusCode::FORBIDDEN)
    }
}

/// Action validation request
#[derive(Deserialize)]
pub struct ValidateRequest {
    pub action: serde_json::Value,
    pub input_data: Option<serde_json::Value>,
    pub context: Option<serde_json::Value>,
}

/// Action validation response
#[derive(Serialize)]
pub struct ValidateResponse {
    pub allowed: bool,
    pub reason: String,
    pub verdict_id: String,
    pub device_id: String,
    pub confidence: f64,
    pub latency_ms: f64,
    /// Short-lived capability token for the approved action. Present only
    /// when the verdict is allowed and the request context asked for one
    /// ("requires_capability": true); omitted otherwise so the common
    /// response shape is unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capability_token: Option<String>,
}

/// Health check response
#[derive(Serialize)]
pub struct HealthResponse {
    pub status: String,
    pub device_id: String,
    pub uptime_seconds: f64,
    pub metrics: Option<serde_json::Value>,
}

/// JWT claims for API authentication
#[derive(Debug, serde::Deserialize, serde::Serialize)]
struct AuthJwtClaims {
    sub: String,
    exp: i64,
    iat: i64,
}

/// API authentication middleware: validates JWT or API key and sets AuthUser in extensions
pub async fn auth_middleware(
    State(state): State<ServerState>,
    request: Request,
    next: middleware::Next,
) -> Result<axum::response::Response, StatusCode> {
    let path = request.uri().path();
    let auth_config = &state.auth_config;
    let client_key = client_key_from_request(&request);

    // Public paths do not require authentication
    let is_public = auth_config.public_paths.iter().any(|p| {
        path == p || path.starts_with(&format!("{}/", p.trim_end_matches('/')))
    });
    if is_public {
        return Ok(next.run(request).await);
    }

    // When auth is disabled, allow all
    if !auth_config.enabled {
        return Ok(next.run(request).await);
    }

    // Account lockout: if this client is locked, return 403
    if auth_config.lockout_enabled && state.lockout_store.is_locked(&client_key) {
        return Err(StatusCode::FORBIDDEN);
    }

    // Paths where MFA second factor is not required (user is enabling or disabling MFA)
    let mfa_exemption = path == "/auth/mfa/setup" || path == "/auth/mfa/verify" || path == "/auth/mfa/disable";

    // Try X-API-Key first
    if let Some(key_header) = request.headers().get("x-api-key") {
        if let Ok(key) = key_header.to_str() {
            if let Some(user_id) = auth_config.api_keys.get(key) {
                let user_id = user_id.clone();
                #[cfg(feature = "mfa")]
                if !mfa_exemption {
                    if let Some(ref store) = state.mfa_store {
                        if let Some(user) = state.agent.get_user(&user_id).await {
                            if user.mfa_enabled {
                                let code = request.headers().get("x-mfa-code").and_then(|v| v.to_str().ok());
                                match code {
                                    None => return Err(StatusCode::FORBIDDEN),
                                    Some(c) if !store.verify(&user_id, c).await => {
                                        return Err(StatusCode::FORBIDDEN);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                if auth_config.lockout_enabled {
                    state.lockout_store.record_success(&client_key);
                }
                if auth_config.session_enabled {
                    state.session_store.record_session(&user_id, &client_key);
                }
                let mut request = request;
                request.extensions_mut().insert(AuthUser {
                    user_id,
                    source: AuthSource::ApiKey,
                });
                return Ok(next.run(request).await);
            }
        }
    }

    // Try Authorization: Bearer <token>
    if let Some(auth_header) = request.headers().get("authorization") {
        if let Ok(auth_str) = auth_header.to_str() {
            if let Some(token) = auth_str.strip_prefix("Bearer ") {
                if let Some(secret) = &auth_config.jwt_secret {
                    let key = DecodingKey::from_secret(secret.as_bytes());
                    let mut validation = Validation::default();
                    validation.validate_exp = true;
                    if let Ok(token_data) = decode::<AuthJwtClaims>(token, &key, &validation) {
                        let user_id = token_data.claims.sub.clone();
                        #[cfg(feature = "mfa")]
                        if !mfa_exemption {
                            if let Some(ref store) = state.mfa_store {
                                if let Some(user) = state.agent.get_user(&user_id).await {
                                    if user.mfa_enabled {
                                        let code = request.headers().get("x-mfa-code").and_then(|v| v.to_str().ok());
                                        match code {
                                            None => {
                                                return Err(StatusCode::FORBIDDEN);
                                            }
                                            Some(c) if !store.verify(&user_id, c).await => {
                                                return Err(StatusCode::FORBIDDEN);
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                        if auth_config.lockout_enabled {
                            state.lockout_store.record_success(&client_key);
                        }
                        if auth_config.session_enabled {
                            state.session_store.record_session(&user_id, &client_key);
                        }
                        let mut request = request;
                        request.extensions_mut().insert(AuthUser {
                            user_id,
                            source: AuthSource::Jwt,
                        });
                        return Ok(next.run(request).await);
                    }
                }
            }
        }
    }

    if auth_config.lockout_enabled {
        state.lockout_store.record_failure(&client_key);
    }
    Err(StatusCode::UNAUTHORIZED)
}

/// Build CORS layer from config. Empty allowed_origins = no cross-origin (strict).
fn cors_layer_from_config(config: &CorsConfig) -> CorsLayer {
    let origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|s| HeaderValue::from_str(s).ok())
        .collect();
    let layer = CorsLayer::new();
    if origins.is_empty() {
        // No cross-origin when list is empty (same-origin only)
        layer.allow_origin(AllowOrigin::list(std::iter::empty::<HeaderValue>()))
    } else {
        layer
            .allow_origin(AllowOrigin::list(origins))
            .allow_methods([
                axum::http::Method::GET,
                axum::http::Method::POST,
                axum::http::Method::PUT,
                axum::http::Method::DELETE,
                axum::http::Method::OPTIONS,
            ])
            .allow_headers(tower_http::cors::Any)
    }
}

/// Create the HTTP server router
pub fn create_router(state: ServerState) -> Router {
    let public_routes = Router::new()
        // Public health endpoints (no auth required)
        .route("/health", get(health))
        .route("/health/live", get(health_live))
        .route("/health/ready", get(health_ready));

    let protected_routes = Router::new()
        // Core endpoints
        .route("/validate", post(validate_action))
        .route("/validate/batch", post(validate_batch))
        .route("/capability", post(validate_capability))
        .route("/metrics", get(get_metrics))
        .route("/policies/reload", post(reload_policies))
        // Phase 1: Compliance endpoints
        .route("/retention/policies", get(get_retention_policies))
        .route("/retention/policies", post(update_retention_policies))
        .route("/retention/process", post(process_retention))
        .route("/retention/stats", get(get_retention_stats))
        .route("/legal-hold/holds", get(get_legal_holds))
        .route("/legal-hold/holds", post(add_legal_hold))
        .route("/legal-hold/holds/:id", delete(remove_legal_hold))
        .route("/pii/patterns", get(get_pii_patterns))
        .route("/pii/test", post(test_pii_detection))
        .route("/encryption/keys", get(get_encryption_keys))
        .route("/encryption/rotate", post(rotate_encryption_key))
        .route("/rbac/users", get(get_users))
        .route("/rbac/users", post(add_user))
        .route("/rbac/users/:id", put(update_user))
        .route("/rbac/users/:id", delete(delete_user))
        .route("/rbac/access-log", get(get_access_log))
        // Phase 2: Compliance reporting
        .route("/compliance/frameworks", get(get_compliance_frameworks))
        .route("/compliance/reports", post(generate_compliance_report))
        .route("/compliance/requirements/:framework", get(get_compliance_requirements))
        // Phase 2: Forensics
        .route("/forensics/query", post(query_logs))
        .route("/forensics/timeline", post(get_timeline))
        .route("/forensics/correlate/:id", get(correlate_events))
        // Phase 2: Multi-tenancy
        .route("/tenants", get(list_tenants))
        .route("/tenants", post(create_tenant))
        .route("/tenants/:id", get(get_tenant))
        .route("/tenants/:id", put(update_tenant))
        .route("/tenants/:id", delete(delete_tenant))
        // Phase 3: Advanced
        .route("/chain-of-custody/:id", get(get_chain_of_custody))
        .route("/regulatory/mappings/:framework", get(get_regulatory_mappings))
        .route("/regulatory/gap-analysis/:framework", post(analyze_gaps))
        .route("/analytics/anomalies", get(detect_anomalies))
        .route("/analytics/risk-score/:framework", get(get_risk_score))
        // MCP Monitoring endpoints
        .route("/mcp/monitor", post(monitor_mcp_message))
        .route("/mcp/config", get(get_mcp_config))
        .route("/mcp/config", post(update_mcp_config))
        .route("/mcp/stats", get(get_mcp_stats))
        .route("/admin/audit", get(get_audit_log))
        .route("/admin/backup", post(trigger_backup))
        .route("/admin/backup/status", get(get_backup_status));

    #[cfg(feature = "mfa")]
    let protected_routes = protected_routes
        .route("/auth/mfa/setup", post(mfa_setup))
        .route("/auth/mfa/verify", post(mfa_verify))
        .route("/auth/mfa/disable", post(mfa_disable));

    let protected_routes = protected_routes
        // rbac_middleware is added first so it runs INSIDE auth_middleware
        // (later layers wrap outer): auth identifies the user, rbac then
        // authorizes the identified user per route.
        .layer(middleware::from_fn_with_state(state.clone(), rbac_middleware))
        .layer(middleware::from_fn_with_state(state.clone(), auth_middleware));

    let app = public_routes
        .merge(protected_routes)
        .layer(middleware::from_fn_with_state(state.clone(), rate_limit_middleware))
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(middleware::from_fn(request_id_middleware))
        .layer(middleware::from_fn(request_size_middleware))
        .layer(cors_layer_from_config(&state.cors_config))
        .with_state(state);
    app
}

// Core endpoints
async fn health(State(state): State<ServerState>) -> ResponseJson<HealthResponse> {
    let metrics = state.agent.get_metrics().await;
    ResponseJson(HealthResponse {
        status: "healthy".to_string(),
        device_id: state.agent.device_id().to_string(),
        uptime_seconds: 0.0,
        metrics: Some(serde_json::json!(metrics)),
    })
}

/// Liveness: process is running (Kubernetes liveness probe).
async fn health_live() -> (StatusCode, ResponseJson<serde_json::Value>) {
    (
        StatusCode::OK,
        ResponseJson(serde_json::json!({ "status": "ok" })),
    )
}

/// Readiness: service is ready to accept traffic (Kubernetes readiness probe).
async fn health_ready(State(state): State<ServerState>) -> (StatusCode, ResponseJson<serde_json::Value>) {
    // Light check: agent can respond (e.g. device_id is available)
    let device_id = state.agent.device_id().to_string();
    (
        StatusCode::OK,
        ResponseJson(serde_json::json!({
            "status": "ready",
            "device_id": device_id,
        })),
    )
}

/// Batch validation request: each entry is the same shape as /validate.
#[derive(Deserialize)]
pub struct BatchValidateRequest {
    pub actions: Vec<ValidateRequest>,
    /// Run the validations concurrently (default false = sequential).
    #[serde(default)]
    pub parallel: bool,
}

/// Batch validation response
#[derive(Serialize)]
pub struct BatchValidateResponse {
    pub results: Vec<ValidateResponse>,
    pub total_latency_ms: f64,
    pub success_count: usize,
    pub denied_count: usize,
}

/// Run one validation and package it exactly like the /validate handler.
async fn run_validation(
    agent: std::sync::Arc<GuardianAgent>,
    request: ValidateRequest,
) -> Result<ValidateResponse, ServerError> {
    let start = std::time::Instant::now();

    let action_map: std::collections::HashMap<String, serde_json::Value> =
        serde_json::from_value(request.action.clone())
            .unwrap_or_default();

    let input_map: std::collections::HashMap<String, serde_json::Value> =
        request.input_data
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();

    let context_map: Option<std::collections::HashMap<String, serde_json::Value>> =
        request.context
            .and_then(|v| serde_json::from_value(v).ok());

    let result = agent.validate_action(
        &action_map,
        Some(&input_map),
        context_map.as_ref(),
    ).await?;

    let latency_ms = start.elapsed().as_secs_f64() * 1000.0;

    Ok(ValidateResponse {
        allowed: result.allowed,
        reason: result.reason,
        verdict_id: result.verdict_id,
        device_id: result.device_id,
        confidence: result.confidence,
        latency_ms,
        capability_token: result.capability_token,
    })
}

async fn validate_action(
    State(state): State<ServerState>,
    Json(request): Json<ValidateRequest>,
) -> Result<ResponseJson<ValidateResponse>, ServerError> {
    let response = run_validation(state.agent.clone(), request).await?;
    Ok(ResponseJson(response))
}

/// Batch validation: validate many actions in one request, optionally in
/// parallel. A per-action internal error does not abort the batch: that
/// entry comes back denied for safety, matching the single endpoint's
/// fail-closed posture.
async fn validate_batch(
    State(state): State<ServerState>,
    Json(request): Json<BatchValidateRequest>,
) -> Result<ResponseJson<BatchValidateResponse>, StatusCode> {
    if request.actions.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let start = std::time::Instant::now();

    let mut results: Vec<ValidateResponse> = Vec::with_capacity(request.actions.len());
    if request.parallel {
        let mut join_set: tokio::task::JoinSet<Result<ValidateResponse, ServerError>> =
            tokio::task::JoinSet::new();
        for item in request.actions {
            join_set.spawn(run_validation(state.agent.clone(), item));
        }
        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok(Ok(response)) => results.push(response),
                Ok(Err(e)) => {
                    // ServerError already logged the detail; deny for safety.
                    let _ = e;
                    results.push(ValidateResponse {
                        allowed: false,
                        reason: "Validation error (denied for safety)".to_string(),
                        verdict_id: String::new(),
                        device_id: state.agent.device_id().to_string(),
                        confidence: 0.0,
                        latency_ms: 0.0,
                        capability_token: None,
                    });
                }
                Err(join_error) => {
                    tracing::error!("batch validation task failed: {}", join_error);
                    results.push(ValidateResponse {
                        allowed: false,
                        reason: "Validation task failed (denied for safety)".to_string(),
                        verdict_id: String::new(),
                        device_id: state.agent.device_id().to_string(),
                        confidence: 0.0,
                        latency_ms: 0.0,
                        capability_token: None,
                    });
                }
            }
        }
    } else {
        for item in request.actions {
            match run_validation(state.agent.clone(), item).await {
                Ok(response) => results.push(response),
                Err(e) => {
                    let _ = e;
                    results.push(ValidateResponse {
                        allowed: false,
                        reason: "Validation error (denied for safety)".to_string(),
                        verdict_id: String::new(),
                        device_id: state.agent.device_id().to_string(),
                        confidence: 0.0,
                        latency_ms: 0.0,
                        capability_token: None,
                    });
                }
            }
        }
    }

    let success_count = results.iter().filter(|r| r.allowed).count();
    let denied_count = results.len() - success_count;
    Ok(ResponseJson(BatchValidateResponse {
        results,
        total_latency_ms: start.elapsed().as_secs_f64() * 1000.0,
        success_count,
        denied_count,
    }))
}

async fn validate_capability(
    State(state): State<ServerState>,
    Json(request): Json<serde_json::Value>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let token = request.get("token")
        .and_then(|v| v.as_str())
        .ok_or(StatusCode::BAD_REQUEST)?;
    
    let expected_action = request.get("action").and_then(|v| v.as_str());
    let expected_resource = request.get("resource").and_then(|v| v.as_str());

    // An undecodable token is an invalid credential, not a server error:
    // return 401 so callers can distinguish "bad token" (fix the token)
    // from "server problem" (retry later). A well-formed token whose
    // validation fails (expired, wrong action/resource claims) returns a
    // 200 body with valid: false, handled below.
    let result = state.agent.validate_capability(
        token,
        expected_action,
        expected_resource,
    ).await
    .map_err(|_| StatusCode::UNAUTHORIZED)?;

    Ok(ResponseJson(serde_json::json!({
        "valid": result.valid,
        "reason": result.reason,
        "payload": result.payload,
    })))
}

/// Render the validation-pipeline metrics in Prometheus text format
/// (0.0.4). Metric name set: guardian_validations_total, _allowed, _denied,
/// guardian_errors_total (+ errors_by_type labels), guardian_llm_reasoning_total,
/// guardian_cache_hits/_misses, and the guardian_validation_latency_seconds
/// histogram (cumulative buckets; the mean is exported since only the
/// summary average is tracked internally).
fn render_prometheus(m: &crate::metrics::MetricsSnapshot) -> String {
    use std::fmt::Write;
    let mut out = String::new();

    let _ = writeln!(out, "# HELP guardian_validations_total Total actions validated.");
    let _ = writeln!(out, "# TYPE guardian_validations_total counter");
    let _ = writeln!(out, "guardian_validations_total {}", m.validations_total);

    let _ = writeln!(out, "# TYPE guardian_validations_allowed counter");
    let _ = writeln!(out, "guardian_validations_allowed {}", m.validations_allowed);

    let _ = writeln!(out, "# TYPE guardian_validations_denied counter");
    let _ = writeln!(out, "guardian_validations_denied {}", m.validations_denied);

    let _ = writeln!(out, "# TYPE guardian_cache_hits counter");
    let _ = writeln!(out, "guardian_cache_hits {}", m.cache_hits);

    let _ = writeln!(out, "# TYPE guardian_cache_misses counter");
    let _ = writeln!(out, "guardian_cache_misses {}", m.cache_misses);

    let _ = writeln!(out, "# HELP guardian_errors_total Total validation errors.");
    let _ = writeln!(out, "# TYPE guardian_errors_total counter");
    let _ = writeln!(out, "guardian_errors_total {}", m.errors_total);

    let _ = writeln!(
        out,
        "# HELP guardian_llm_reasoning_total Times the LLM reasoner was consulted."
    );
    let _ = writeln!(out, "# TYPE guardian_llm_reasoning_total counter");
    let _ = writeln!(out, "guardian_llm_reasoning_total {}", m.llm_reasoning_total);

    // Errors by type, label-escaped, sorted for stable output.
    let mut by_type: Vec<(&String, &u64)> = m.error_by_type.iter().collect();
    by_type.sort_by(|a, b| a.0.cmp(b.0));
    for (kind, count) in by_type {
        let escaped = kind.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = writeln!(
            out,
            "guardian_errors_by_type{{type=\"{}\"}} {}",
            escaped,
            count
        );
    }

    // Latency histogram. Bucket counts are per-range internally; export
    // cumulative buckets as Prometheus requires. The bucket boundaries in
    // seconds match the internal ns thresholds: 1ms..5s.
    let bounds_secs: [f64; 8] = [0.001, 0.005, 0.01, 0.05, 0.1, 0.5, 1.0, 5.0];
    let _ = writeln!(
        out,
        "# HELP guardian_validation_latency_seconds Validation latency."
    );
    let _ = writeln!(out, "# TYPE guardian_validation_latency_seconds histogram");
    let mut cumulative = 0u64;
    for (i, (_ns, count)) in m.latency_histogram.iter().enumerate() {
        cumulative += count;
        let bound = bounds_secs.get(i).copied().unwrap_or(5.0);
        let _ = writeln!(
            out,
            "guardian_validation_latency_seconds_bucket{{le=\"{}\"}} {}",
            bound,
            cumulative
        );
    }
    let _ = writeln!(
        out,
        "guardian_validation_latency_seconds_bucket{{le=\"+Inf\"}} {}",
        m.latency_count
    );
    let sum_seconds = m.avg_latency_ms / 1000.0 * m.latency_count as f64;
    let _ = writeln!(out, "guardian_validation_latency_seconds_sum {}", sum_seconds);
    let _ = writeln!(out, "guardian_validation_latency_seconds_count {}", m.latency_count);

    out
}

/// Prometheus text exposition (format 0.0.4). The JSON snapshot remains
/// available via GET /health.
async fn get_metrics(State(state): State<ServerState>) -> Response {
    let metrics = state.agent.get_metrics().await;
    let body = render_prometheus(&metrics);
    (
        StatusCode::OK,
        [(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
        )],
        body,
    )
        .into_response()
}

async fn reload_policies(
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    let ok = state.agent.reload_policies().await.is_ok();
    state.agent.record_audit(actor, "policies.reload", "policies", "", ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "reloaded"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// Phase 1: Retention endpoints
async fn get_retention_policies(
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let config = state.agent.get_retention_config().await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!(config)))
}

async fn update_retention_policies(
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
    Json(config): Json<crate::retention::RetentionConfig>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    state.agent.update_retention_config(config).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    state.agent.record_audit(actor, "retention.update", "config", "retention", true, None).await;
    Ok(ResponseJson(serde_json::json!({"status": "updated"})))
}

async fn process_retention(
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let stats = state.agent.process_retention().await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!(stats)))
}

async fn get_retention_stats(
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let stats = state.agent.get_retention_stats().await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!(stats)))
}

async fn get_legal_holds(
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let holds = state.agent.get_legal_holds().await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!({"holds": holds})))
}

async fn add_legal_hold(
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
    Json(request): Json<serde_json::Value>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    let file_path = request.get("file_path")
        .and_then(|v| v.as_str())
        .ok_or(StatusCode::BAD_REQUEST)?;
    state.agent.add_legal_hold(file_path.to_string()).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    state.agent.record_audit(actor, "legal_hold.add", "file", file_path, true, None).await;
    Ok(ResponseJson(serde_json::json!({"status": "added"})))
}

async fn remove_legal_hold(
    Path(id): Path<String>,
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    state.agent.remove_legal_hold(&id).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    state.agent.record_audit(actor, "legal_hold.remove", "file", &id, true, None).await;
    Ok(ResponseJson(serde_json::json!({"status": "removed"})))
}

// Phase 1: PII endpoints
async fn get_pii_patterns(
    State(_state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    ResponseJson(serde_json::json!({
        "patterns": ["SSN", "Email", "CreditCard", "PhoneNumber", "IPAddress"]
    }))
}

async fn test_pii_detection(
    State(state): State<ServerState>,
    Json(mut request): Json<serde_json::Value>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let detections = state.agent.test_pii_detection(&mut request).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // Never echo unredacted values over HTTP, even to authorized callers:
    // report what was found, where, and what it became. The redacted
    // payload is returned alongside, which preserves the utility of the
    // endpoint without turning it into a PII oracle.
    let detections: Vec<serde_json::Value> = detections
        .iter()
        .map(|d| {
            serde_json::json!({
                "pii_type": d.pii_type,
                "field": d.field,
                "redacted": d.redacted,
            })
        })
        .collect();
    Ok(ResponseJson(serde_json::json!({
        "detections": detections,
        "redacted_data": request
    })))
}

// Phase 1: Encryption endpoints
async fn get_encryption_keys(
    State(_state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    ResponseJson(serde_json::json!({"keys": []}))
}

async fn rotate_encryption_key(
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    let ok = state.agent.rotate_encryption_key().await.is_ok();
    state.agent.record_audit(actor, "encryption.rotate", "key", "default", ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "rotated"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// Phase 1: RBAC endpoints
async fn get_users(
    State(state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    let users = state.agent.get_users().await;
    ResponseJson(serde_json::json!({"users": users}))
}

async fn add_user(
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
    Json(user): Json<crate::rbac::User>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    let user_id = user.user_id.clone();
    let ok = state.agent.add_user(user).await.is_ok();
    state.agent.record_audit(actor, "user.create", "user", &user_id, ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "created"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

async fn update_user(
    Path(id): Path<String>,
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
    Json(mut user): Json<crate::rbac::User>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    user.user_id = id.clone();
    let ok = state.agent.update_user(user).await.is_ok();
    state.agent.record_audit(actor, "user.update", "user", &id, ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "updated"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

async fn delete_user(
    Path(id): Path<String>,
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    let ok = state.agent.delete_user(&id).await.is_ok();
    state.agent.record_audit(actor, "user.delete", "user", &id, ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "deleted"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

async fn get_access_log(
    State(state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    let entries = state.agent.get_access_log().await;
    ResponseJson(serde_json::json!({"entries": entries}))
}

#[derive(Deserialize)]
struct AuditQueryParams {
    actor_id: Option<String>,
    operation: Option<String>,
    target_type: Option<String>,
    since: Option<String>,
    limit: Option<usize>,
}

async fn get_audit_log(
    State(state): State<ServerState>,
    Extension(auth_user): Extension<AuthUser>,
    Query(params): Query<AuditQueryParams>,
) -> ResponseJson<serde_json::Value> {
    let _ = auth_user; // Require auth to read audit log
    let mut filter = crate::AuditFilter::default();
    filter.actor_id = params.actor_id;
    filter.operation = params.operation;
    filter.target_type = params.target_type;
    filter.limit = params.limit;
    if let Some(ref s) = params.since {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
            filter.since = Some(dt.with_timezone(&chrono::Utc));
        }
    }
    let entries = state.agent.get_audit_entries(&filter).await;
    ResponseJson(serde_json::json!({"entries": entries}))
}

#[cfg(feature = "mfa")]
#[derive(Deserialize)]
struct MfaVerifyRequest {
    secret_base32: String,
    code: String,
}

#[cfg(feature = "mfa")]
#[derive(Deserialize)]
struct MfaDisableRequest {
    code: String,
}

#[cfg(feature = "mfa")]
async fn mfa_setup(
    State(state): State<ServerState>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<ResponseJson<crate::MfaSetupResult>, (StatusCode, String)> {
    let store = state.mfa_store.as_ref().ok_or((
        StatusCode::NOT_IMPLEMENTED,
        "MFA not enabled".to_string(),
    ))?;
    match store.create_secret(&auth_user.user_id) {
        Ok(result) => Ok(ResponseJson(result)),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[cfg(feature = "mfa")]
async fn mfa_verify(
    State(state): State<ServerState>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<MfaVerifyRequest>,
) -> Result<ResponseJson<serde_json::Value>, (StatusCode, String)> {
    let store = state.mfa_store.as_ref().ok_or((
        StatusCode::NOT_IMPLEMENTED,
        "MFA not enabled".to_string(),
    ))?;
    store
        .verify_and_enable(&auth_user.user_id, &body.secret_base32, &body.code)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let mut user = state
        .agent
        .get_user(&auth_user.user_id)
        .await
        .ok_or((StatusCode::NOT_FOUND, "User not found".to_string()))?;
    user.mfa_enabled = true;
    state
        .agent
        .update_user(user)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state
        .agent
        .record_audit(&auth_user.user_id, "mfa.enable", "user", &auth_user.user_id, true, None)
        .await;
    Ok(ResponseJson(serde_json::json!({"status": "MFA enabled"})))
}

#[cfg(feature = "mfa")]
async fn mfa_disable(
    State(state): State<ServerState>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<MfaDisableRequest>,
) -> Result<ResponseJson<serde_json::Value>, (StatusCode, String)> {
    let store = state.mfa_store.as_ref().ok_or((
        StatusCode::NOT_IMPLEMENTED,
        "MFA not enabled".to_string(),
    ))?;
    if !store.verify(&auth_user.user_id, &body.code).await {
        return Err((StatusCode::FORBIDDEN, "Invalid MFA code".to_string()));
    }
    store.disable(&auth_user.user_id).await;
    let mut user = state
        .agent
        .get_user(&auth_user.user_id)
        .await
        .ok_or((StatusCode::NOT_FOUND, "User not found".to_string()))?;
    user.mfa_enabled = false;
    state
        .agent
        .update_user(user)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state
        .agent
        .record_audit(&auth_user.user_id, "mfa.disable", "user", &auth_user.user_id, true, None)
        .await;
    Ok(ResponseJson(serde_json::json!({"status": "MFA disabled"})))
}

async fn trigger_backup(
    State(state): State<ServerState>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<ResponseJson<serde_json::Value>, (StatusCode, String)> {
    let _ = auth_user;
    let backup_manager = state.backup_manager.as_ref().ok_or((
        StatusCode::NOT_IMPLEMENTED,
        "Backup not enabled".to_string(),
    ))?;
    let result = backup_manager.run_backup().await.map_err(|e| {
        (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
    })?;
    {
        let mut last = state.last_backup_result.write().await;
        *last = Some(result.clone());
    }
    Ok(ResponseJson(serde_json::json!({
        "status": "ok",
        "timestamp": result.timestamp,
        "local_path": result.local_path,
        "size_bytes": result.size_bytes,
        "s3_uploaded": result.s3_uploaded,
        "azure_uploaded": result.azure_uploaded,
    })))
}

async fn get_backup_status(
    State(state): State<ServerState>,
    Extension(auth_user): Extension<AuthUser>,
) -> ResponseJson<serde_json::Value> {
    let _ = auth_user;
    let last = state.last_backup_result.read().await;
    let body = match last.as_ref() {
        Some(r) => serde_json::json!({
            "last_backup": {
                "timestamp": r.timestamp,
                "local_path": r.local_path,
                "size_bytes": r.size_bytes,
                "s3_uploaded": r.s3_uploaded,
                "azure_uploaded": r.azure_uploaded,
            }
        }),
        None => serde_json::json!({
            "last_backup": null,
            "message": if state.backup_manager.is_some() { "No backup run yet" } else { "Backup not enabled" }
        }),
    };
    ResponseJson(body)
}

// Phase 2: Compliance endpoints
async fn get_compliance_frameworks(
    State(_state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    ResponseJson(serde_json::json!({
        "frameworks": ["SOC2Type2", "HIPAA", "GDPR", "PCIDSS", "ISO27001"]
    }))
}

#[derive(Deserialize)]
struct ComplianceReportRequest {
    framework: String,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize)]
struct TimelineRequest {
    filters: Vec<crate::forensics::Filter>,
    date_range: crate::forensics::DateRange,
}

async fn generate_compliance_report(
    State(state): State<ServerState>,
    Json(request): Json<ComplianceReportRequest>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    use crate::ComplianceFramework;
    let framework = match request.framework.as_str() {
        "SOC2Type2" => ComplianceFramework::SOC2Type2,
        "HIPAA" => ComplianceFramework::HIPAA,
        "GDPR" => ComplianceFramework::GDPR,
        "PCIDSS" => ComplianceFramework::PCIDSS,
        "ISO27001" => ComplianceFramework::ISO27001,
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let period = crate::ComplianceDateRange {
        start: request.start,
        end: request.end,
    };

    let report = state.agent.generate_compliance_report(framework, period).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(ResponseJson(serde_json::json!(report)))
}

async fn get_compliance_requirements(
    Path(framework_str): Path<String>,
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_framework(&framework_str)?;
    use crate::ComplianceFramework;
    let framework = match framework_str.as_str() {
        "SOC2Type2" => ComplianceFramework::SOC2Type2,
        "HIPAA" => ComplianceFramework::HIPAA,
        "GDPR" => ComplianceFramework::GDPR,
        "PCIDSS" => ComplianceFramework::PCIDSS,
        "ISO27001" => ComplianceFramework::ISO27001,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let requirements = state.agent.get_compliance_requirements(framework);
    Ok(ResponseJson(serde_json::json!({"requirements": requirements})))
}

// Phase 2: Forensic endpoints
async fn query_logs(
    State(state): State<ServerState>,
    Json(query): Json<crate::LogQuery>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let result = state.agent.query_logs(&query).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!(result)))
}

async fn get_timeline(
    State(state): State<ServerState>,
    Json(request): Json<TimelineRequest>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let timeline = state.agent.get_timeline(&request.filters, &request.date_range).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!({"timeline": timeline})))
}

async fn correlate_events(
    Path(id): Path<String>,
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let correlated = state.agent.correlate_events(&id).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!({"correlated": correlated})))
}

// Phase 2: Tenant endpoints
async fn list_tenants(
    State(state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    let tenants = state.agent.list_tenants().await;
    ResponseJson(serde_json::json!({"tenants": tenants}))
}

async fn create_tenant(
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
    Json(tenant): Json<crate::Tenant>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    let tenant_id = tenant.tenant_id.clone();
    let ok = state.agent.create_tenant(tenant).await.is_ok();
    state.agent.record_audit(actor, "tenant.create", "tenant", &tenant_id, ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "created"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

async fn get_tenant(
    Path(id): Path<String>,
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let tenant = state.agent.get_tenant(&id).await
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(ResponseJson(serde_json::json!(tenant)))
}

async fn update_tenant(
    Path(id): Path<String>,
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
    Json(mut tenant): Json<crate::Tenant>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    tenant.tenant_id = id.clone();
    let ok = state.agent.update_tenant(tenant).await.is_ok();
    state.agent.record_audit(actor, "tenant.update", "tenant", &id, ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "updated"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

async fn delete_tenant(
    Path(id): Path<String>,
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    let ok = state.agent.delete_tenant(&id).await.is_ok();
    state.agent.record_audit(actor, "tenant.delete", "tenant", &id, ok, None).await;
    if ok {
        Ok(ResponseJson(serde_json::json!({"status": "deleted"})))
    } else {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

// Phase 3: Advanced endpoints
async fn get_chain_of_custody(
    Path(id): Path<String>,
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_id(&id, MAX_ID_LEN)?;
    let chain = state.agent.get_chain_of_custody(&id).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!(chain)))
}

async fn get_regulatory_mappings(
    Path(framework_str): Path<String>,
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_framework(&framework_str)?;
    use crate::ComplianceFramework;
    let framework = match framework_str.as_str() {
        "SOC2Type2" => ComplianceFramework::SOC2Type2,
        "HIPAA" => ComplianceFramework::HIPAA,
        "GDPR" => ComplianceFramework::GDPR,
        "PCIDSS" => ComplianceFramework::PCIDSS,
        "ISO27001" => ComplianceFramework::ISO27001,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let mappings = state.agent.get_regulatory_mappings(framework)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!(mappings)))
}

async fn analyze_gaps(
    Path(framework_str): Path<String>,
    State(state): State<ServerState>,
    Json(_request): Json<serde_json::Value>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_framework(&framework_str)?;
    use crate::ComplianceFramework;
    let framework = match framework_str.as_str() {
        "SOC2Type2" => ComplianceFramework::SOC2Type2,
        "HIPAA" => ComplianceFramework::HIPAA,
        "GDPR" => ComplianceFramework::GDPR,
        "PCIDSS" => ComplianceFramework::PCIDSS,
        "ISO27001" => ComplianceFramework::ISO27001,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let analysis = state.agent.analyze_gaps(framework)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!(analysis)))
}

async fn detect_anomalies(
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let anomalies = state.agent.detect_anomalies().await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ResponseJson(serde_json::json!({"anomalies": anomalies})))
}

async fn get_risk_score(
    Path(framework_str): Path<String>,
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    validate_framework(&framework_str)?;
    use crate::ComplianceFramework;
    let framework = match framework_str.as_str() {
        "SOC2Type2" => ComplianceFramework::SOC2Type2,
        "HIPAA" => ComplianceFramework::HIPAA,
        "GDPR" => ComplianceFramework::GDPR,
        "PCIDSS" => ComplianceFramework::PCIDSS,
        "ISO27001" => ComplianceFramework::ISO27001,
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let risk_score = state.agent.get_risk_score(framework).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(ResponseJson(serde_json::json!(risk_score)))
}

// MCP Monitoring endpoints
#[derive(Deserialize)]
struct MCPMonitorRequest {
    message: String,
    direction: String, // "client_to_server" or "server_to_client"
}

async fn monitor_mcp_message(
    State(state): State<ServerState>,
    Json(request): Json<MCPMonitorRequest>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    use crate::MCPDirection;
    
    let direction = match request.direction.as_str() {
        "client_to_server" => MCPDirection::ClientToServer,
        "server_to_client" => MCPDirection::ServerToClient,
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let result = state.agent.monitor_mcp_message(&request.message, direction).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(ResponseJson(serde_json::json!({
        "allowed": result.allowed,
        "reason": result.reason,
        "should_block": result.should_block,
        "metadata": result.metadata,
    })))
}

async fn get_mcp_config(
    State(state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    if let Some(config) = state.agent.get_mcp_config() {
        ResponseJson(serde_json::json!(config))
    } else {
        ResponseJson(serde_json::json!({
            "enabled": false,
            "monitor_tool_calls": false,
            "monitor_resources": false
        }))
    }
}

async fn update_mcp_config(
    State(state): State<ServerState>,
    auth_user: Option<Extension<AuthUser>>,
    Json(_config): Json<serde_json::Value>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let actor = auth_user.as_ref().map(|e| e.0.user_id.as_str()).unwrap_or("system");
    // MCP config is loaded at startup; runtime updates not yet persisted
    state.agent.record_audit(actor, "mcp.config.update", "config", "mcp", true, None).await;
    Ok(ResponseJson(serde_json::json!({"status": "updated"})))
}

async fn get_mcp_stats(
    State(_state): State<ServerState>,
) -> ResponseJson<serde_json::Value> {
    ResponseJson(serde_json::json!({
        "messages_monitored": 0,
        "tool_calls_validated": 0,
        "resources_validated": 0,
        "blocked_messages": 0
    }))
}

/// Start the HTTP server (with optional TLS when tls feature and tls_config.enabled)
pub async fn start_server(
    state: ServerState,
    port: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    let app = create_router(state.clone());
    let addr = format!("0.0.0.0:{}", port);

    if state.tls_config.enabled {
        return Err(format!(
            "TLS is enabled in config but native TLS is not built. Use a reverse proxy (nginx, Traefik, Caddy) for HTTPS in front of http://{}",
            addr
        ).into());
    }

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("Guardian Agent server starting on http://{}", addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    tracing::info!("Guardian Agent server stopped (graceful shutdown)");
    Ok(())
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("failed to install Ctrl+C handler");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GuardianConfig;
    use crate::rbac::{Role, User};
    use std::collections::HashMap;
    use tower::util::ServiceExt;

    /// Minimal authorization matrix for the route/permission mapping.
    #[test]
    fn test_required_permission_mapping() {
        // Administrative surfaces
        assert_eq!(required_permission("/rbac/users"), Some(Permission::ManageRBAC));
        assert_eq!(required_permission("/rbac/users/some-id"), Some(Permission::ManageRBAC));
        assert_eq!(required_permission("/rbac/access-log"), Some(Permission::ManageRBAC));
        assert_eq!(required_permission("/tenants"), Some(Permission::ManageRBAC));
        // Data lifecycle
        assert_eq!(required_permission("/retention/policies"), Some(Permission::ManageRetention));
        assert_eq!(required_permission("/legal-hold/holds"), Some(Permission::ManageRetention));
        assert_eq!(required_permission("/admin/backup"), Some(Permission::ManageRetention));
        assert_eq!(required_permission("/admin/backup/status"), Some(Permission::ManageRetention));
        // Keys and policy
        assert_eq!(required_permission("/encryption/rotate"), Some(Permission::ManageEncryption));
        assert_eq!(required_permission("/policies/reload"), Some(Permission::ManagePolicies));
        assert_eq!(required_permission("/mcp/config"), Some(Permission::ManagePolicies));
        // Reads of unredacted / privileged data
        assert_eq!(required_permission("/pii/test"), Some(Permission::ReadLogs));
        assert_eq!(required_permission("/admin/audit"), Some(Permission::ReadLogs));
        // Log-derived reads and reports
        assert_eq!(required_permission("/forensics/query"), Some(Permission::ReadLogsFiltered));
        assert_eq!(required_permission("/analytics/anomalies"), Some(Permission::ReadLogsFiltered));
        assert_eq!(required_permission("/compliance/reports"), Some(Permission::ExportLogs));
        // Open to any authenticated caller
        assert_eq!(required_permission("/validate"), None);
        assert_eq!(required_permission("/capability"), None);
        assert_eq!(required_permission("/metrics"), None);
        assert_eq!(required_permission("/mcp/stats"), None);
        assert_eq!(required_permission("/auth/mfa/setup"), None);
    }

    fn test_user(user_id: &str, role: Role) -> User {
        User {
            user_id: user_id.to_string(),
            roles: vec![role],
            permissions: Vec::new(),
            mfa_enabled: false,
            metadata: HashMap::new(),
        }
    }

    async fn test_state(config: GuardianConfig) -> (ServerState, std::sync::Arc<GuardianAgent>) {
        let agent = std::sync::Arc::new(GuardianAgent::new(config.clone()).await.unwrap());
        let state = ServerState {
            agent: agent.clone(),
            auth_config: config.auth.clone(),
            tls_config: config.tls.clone(),
            rate_limit_config: config.rate_limiting.clone(),
            rate_limit_store: std::sync::Arc::new(RateLimitStore::new(1000, 1000.0)),
            lockout_store: std::sync::Arc::new(LockoutStore::new(5, 15)),
            session_store: std::sync::Arc::new(SessionStore::new(60, 10)),
            cors_config: config.cors.clone(),
            #[cfg(feature = "mfa")]
            mfa_store: None,
            backup_manager: None,
            last_backup_result: std::sync::Arc::new(RwLock::new(None)),
        };
        (state, agent)
    }

    fn authenticated_config() -> GuardianConfig {
        use std::sync::atomic::{AtomicU32, Ordering};
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let unique = format!(
            "guardian-rbac-test-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let base = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&base).unwrap();
        let mut config = GuardianConfig::default();
        config.log_path = base.join("log.jsonl");
        config.auth.enabled = true;
        config.auth.api_keys.insert("admin-key".to_string(), "admin".to_string());
        config.auth.api_keys.insert("viewer-key".to_string(), "viewer".to_string());
        config.rbac.enabled = true;
        config.rbac
            .users
            .insert("admin".to_string(), test_user("admin", Role::Admin));
        config.rbac
            .users
            .insert("viewer".to_string(), test_user("viewer", Role::Viewer));
        config
    }

    fn request(method: &str, uri: &str, api_key: Option<&str>, body: Option<&str>) -> Request {
        let mut builder = axum::http::Request::builder().method(method).uri(uri);
        if let Some(key) = api_key {
            builder = builder.header("x-api-key", key);
        }
        let body = body
            .map(|b| axum::body::Body::from(b.to_string()))
            .unwrap_or_else(axum::body::Body::empty);
        builder
            .header("content-type", "application/json")
            .body(body)
            .unwrap()
    }

    const NEW_USER_BODY: &str = r#"{
        "user_id": "newuser",
        "roles": ["Auditor"],
        "permissions": [],
        "mfa_enabled": false,
        "metadata": {}
    }"#;

    #[tokio::test]
    async fn test_admin_route_requires_authentication() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request("POST", "/rbac/users", None, Some(NEW_USER_BODY)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_viewer_denied_on_admin_route() {
        let (state, agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request("POST", "/rbac/users", Some("viewer-key"), Some(NEW_USER_BODY)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        // The denial is recorded in the admin audit trail.
        let filter = crate::AuditFilter {
            operation: Some("rbac_denied".to_string()),
            ..Default::default()
        };
        let entries = agent.get_audit_entries(&filter).await;
        assert!(!entries.is_empty(), "rbac denial must be audited");
    }

    #[tokio::test]
    async fn test_admin_allowed_on_admin_route() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request("POST", "/rbac/users", Some("admin-key"), Some(NEW_USER_BODY)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_validation_open_to_authenticated_viewer() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        // The validation API is the product surface: any authenticated
        // caller may use it regardless of role (it still DENIES the action
        // without OPA/reasoner - fail-safe - but it is reachable).
        let response = app
            .oneshot(request(
                "POST",
                "/validate",
                Some("viewer-key"),
                Some(r#"{"action": {"type": "file_write", "resource": "/tmp/x.txt"}}"#),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_slice(axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().as_ref()).unwrap();
        assert_eq!(body["allowed"], serde_json::json!(false));
    }

    #[tokio::test]
    async fn test_public_health_neither_auth_nor_rbac() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request("GET", "/health", None, None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_rbac_disabled_degrades_to_authentication_only() {
        let mut config = authenticated_config();
        config.rbac.enabled = false;
        config.rbac.users.clear();
        let (state, _agent) = test_state(config).await;
        let app = create_router(state);
        // Auth on, RBAC off: the middleware must not deny (no 401/403). The
        // underlying handler reports its own error because the RBAC
        // subsystem is off ("RBAC not enabled" -> 500), which is honest
        // degradation: authorization is not the blocker. main.rs warns at
        // startup about this posture.
        let response = app
            .oneshot(request("POST", "/rbac/users", Some("viewer-key"), Some(NEW_USER_BODY)))
            .await
            .unwrap();
        let status = response.status();
        assert_ne!(status, StatusCode::UNAUTHORIZED);
        assert_ne!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_unknown_user_gets_validation_only_access() {
        // A service key mapping to a user with no RBAC entry: the validation
        // API works, admin routes are denied.
        let mut config = authenticated_config();
        config
            .auth
            .api_keys
            .insert("service-key".to_string(), "undeclared-service".to_string());
        let (state, _agent) = test_state(config).await;
        let app = create_router(state);
        let validate = app
            .clone()
            .oneshot(request(
                "POST",
                "/validate",
                Some("service-key"),
                Some(r#"{"action": {"type": "file_write", "resource": "/tmp/x.txt"}}"#),
            ))
            .await
            .unwrap();
        assert_eq!(validate.status(), StatusCode::OK);
        let admin = app
            .oneshot(request("POST", "/rbac/users", Some("service-key"), Some(NEW_USER_BODY)))
            .await
            .unwrap();
        assert_eq!(admin.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn test_validate_response_capability_token_shape() {
        let response = ValidateResponse {
            allowed: true,
            reason: "ok".to_string(),
            verdict_id: "v".to_string(),
            device_id: "d".to_string(),
            confidence: 1.0,
            latency_ms: 1.0,
            capability_token: None,
        };
        let json = serde_json::to_value(&response).unwrap();
        assert!(
            json.get("capability_token").is_none(),
            "token must be omitted from the response when none was issued"
        );
        let response = ValidateResponse {
            capability_token: Some("tok".to_string()),
            ..response
        };
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["capability_token"], serde_json::json!("tok"));
    }

    #[tokio::test]
    async fn test_pii_test_never_echoes_originals() {
        let mut config = authenticated_config();
        config.pii.enabled = true;
        let (state, _agent) = test_state(config).await;
        let app = create_router(state);
        // /pii/* requires ReadLogs under rbac; the admin key has it.
        let response = app
            .oneshot(request(
                "POST",
                "/pii/test",
                Some("admin-key"),
                Some(r#"{"note": "customer ssn 123-45-6789 on file"}"#),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(bytes.as_ref()).to_string();
        assert!(
            !text.contains("123-45-6789"),
            "the /pii/test response must not contain the raw PII value"
        );
        assert!(
            !text.contains("original"),
            "the /pii/test response must not include the original field"
        );
        let body: serde_json::Value = serde_json::from_str(&text).unwrap();
        let detections = body["detections"].as_array().unwrap();
        assert!(!detections.is_empty(), "a detection must still be reported");
        assert_eq!(detections[0]["redacted"].as_str().unwrap().contains("123-45-6789"), false);
    }

    #[tokio::test]
    async fn test_capability_invalid_token_is_unauthorized_not_server_error() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request(
                "POST",
                "/capability",
                Some("admin-key"),
                Some(r#"{"token": "not-a-jwt"}"#),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "an undecodable token is an invalid credential, not a 500"
        );
    }

    #[tokio::test]
    async fn test_batch_validation_sequential() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request(
                "POST",
                "/validate/batch",
                Some("viewer-key"),
                Some(
                    r#"{"actions": [
                        {"action": {"type": "file_write", "resource": "/tmp/a.txt"}},
                        {"action": {"type": "file_read", "resource": "/tmp/b.txt"}}
                    ], "parallel": false}"#,
                ),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(bytes.as_ref()).unwrap();
        assert_eq!(body["results"].as_array().unwrap().len(), 2);
        assert_eq!(body["denied_count"], serde_json::json!(2), "no OPA/reasoner: all denied for safety");
        assert_eq!(body["success_count"], serde_json::json!(0));
        assert!(body["total_latency_ms"].as_f64().unwrap() >= 0.0);
    }

    #[tokio::test]
    async fn test_batch_validation_parallel() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request(
                "POST",
                "/validate/batch",
                Some("viewer-key"),
                Some(
                    r#"{"actions": [
                        {"action": {"type": "file_write", "resource": "/tmp/1.txt"}},
                        {"action": {"type": "file_write", "resource": "/tmp/2.txt"}},
                        {"action": {"type": "file_write", "resource": "/tmp/3.txt"}}
                    ], "parallel": true}"#,
                ),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(bytes.as_ref()).unwrap();
        assert_eq!(body["results"].as_array().unwrap().len(), 3);
        assert_eq!(body["denied_count"], serde_json::json!(3));
    }

    #[tokio::test]
    async fn test_batch_validation_empty_is_bad_request() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        let response = app
            .oneshot(request(
                "POST",
                "/validate/batch",
                Some("viewer-key"),
                Some(r#"{"actions": []}"#),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_secure_default_rejects_unauthenticated_calls() {
        // Since 0.3.0 the code default authenticates: GuardianConfig::default()
        // has auth.enabled=true. With no credentials configured, every
        // non-public route must 401 until api_keys or a jwt_secret is set;
        // health endpoints stay public.
        let mut config = GuardianConfig::default();
        let dir = tempfile::TempDir::new().unwrap();
        config.log_path = dir.path().join("log.jsonl");
        assert!(config.auth.enabled, "the default must authenticate (0.3.0+)");
        assert!(config.auth.api_keys.is_empty());

        let (state, _agent) = test_state(config).await;
        let app = create_router(state);

        let unauth = app
            .clone()
            .oneshot(request(
                "POST",
                "/validate",
                None,
                Some(r#"{"action": {"type": "file_write", "resource": "/tmp/x.txt"}}"#),
            ))
            .await
            .unwrap();
        assert_eq!(
            unauth.status(),
            StatusCode::UNAUTHORIZED,
            "secure default: /validate must reject unauthenticated callers"
        );

        let health = app
            .oneshot(request("GET", "/health", None, None))
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK, "health stays public");
    }

    #[tokio::test]
    async fn test_metrics_endpoint_is_prometheus_text() {
        let (state, _agent) = test_state(authenticated_config()).await;
        let app = create_router(state);
        // Produce two validations first so counters and the latency
        // histogram are non-trivial.
        for uri in ["/validate", "/validate"] {
            let _ = uri;
            let response = app
                .clone()
                .oneshot(request(
                    "POST",
                    "/validate",
                    Some("viewer-key"),
                    Some(r#"{"action": {"type": "file_write", "resource": "/tmp/x.txt"}}"#),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
        let response = app
            .oneshot(request("GET", "/metrics", Some("viewer-key"), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let content_type = response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(
            content_type.starts_with("text/plain"),
            "/metrics must be Prometheus text, got content-type: {}",
            content_type
        );
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(bytes.as_ref()).to_string();
        assert!(text.contains("# HELP guardian_validations_total Total actions validated."));
        assert!(text.contains("# TYPE guardian_validations_total counter"));
        assert!(text.contains("guardian_validations_total 2"));
        assert!(text.contains("guardian_validations_denied 2"));
        assert!(text.contains("guardian_validation_latency_seconds_bucket{le=\"+Inf\"} 2"));
        assert!(text.contains("guardian_validation_latency_seconds_count 2"));
        assert!(text.contains("guardian_validation_latency_seconds_sum "));
    }
}

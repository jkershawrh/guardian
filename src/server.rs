//! HTTP server for Guardian Agent using Axum

use axum::{
    extract::{Json, State},
    http::StatusCode,
    response::Json as ResponseJson,
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tower_http::cors::CorsLayer;

use crate::GuardianAgent;

/// Server state
#[derive(Clone)]
pub struct ServerState {
    pub agent: Arc<GuardianAgent>,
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
}

/// Health check response
#[derive(Serialize)]
pub struct HealthResponse {
    pub status: String,
    pub device_id: String,
    pub uptime_seconds: f64,
    pub metrics: Option<serde_json::Value>,
}

/// Create the HTTP server router
pub fn create_router(state: ServerState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/validate", post(validate_action))
        .route("/capability", post(validate_capability))
        .route("/metrics", get(get_metrics))
        .route("/policies/reload", post(reload_policies))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

/// Health check endpoint
async fn health(State(state): State<ServerState>) -> ResponseJson<HealthResponse> {
    let metrics = state.agent.get_metrics();
    ResponseJson(HealthResponse {
        status: "healthy".to_string(),
        device_id: state.agent.device_id().to_string(),
        uptime_seconds: 0.0, // TODO: Track uptime
        metrics: Some(serde_json::json!(metrics)),
    })
}

/// Validate action endpoint
async fn validate_action(
    State(state): State<ServerState>,
    Json(request): Json<ValidateRequest>,
) -> Result<ResponseJson<ValidateResponse>, StatusCode> {
    let start = std::time::Instant::now();

    // Convert action to HashMap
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

    // Validate using agent
    let result = state.agent.validate_action(
        &action_map,
        Some(&input_map),
        context_map.as_ref(),
    ).await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let latency_ms = start.elapsed().as_secs_f64() * 1000.0;

    Ok(ResponseJson(ValidateResponse {
        allowed: result.allowed,
        reason: result.reason,
        verdict_id: result.verdict_id,
        device_id: result.device_id,
        confidence: result.confidence,
        latency_ms,
    }))
}

/// Validate capability endpoint
async fn validate_capability(
    State(state): State<ServerState>,
    Json(request): Json<serde_json::Value>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    let token = request.get("token")
        .and_then(|v| v.as_str())
        .ok_or(StatusCode::BAD_REQUEST)?;
    
    let expected_action = request.get("action")
        .and_then(|v| v.as_str());
    
    let expected_resource = request.get("resource")
        .and_then(|v| v.as_str());

    let result = state.agent.validate_capability(
        token,
        expected_action,
        expected_resource,
    ).await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(ResponseJson(serde_json::json!({
        "valid": result.valid,
        "reason": result.reason,
        "payload": result.payload,
    })))
}

/// Get metrics endpoint
async fn get_metrics(State(state): State<ServerState>) -> ResponseJson<serde_json::Value> {
    let metrics = state.agent.get_metrics();
    ResponseJson(serde_json::json!(metrics))
}

/// Reload policies endpoint
async fn reload_policies(
    State(state): State<ServerState>,
) -> Result<ResponseJson<serde_json::Value>, StatusCode> {
    state.agent.reload_policies().await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    
    Ok(ResponseJson(serde_json::json!({
        "status": "reloaded"
    })))
}

/// Start the HTTP server
pub async fn start_server(
    state: ServerState, 
    port: u16
) -> Result<(), Box<dyn std::error::Error>> {
    let app = create_router(state);
    let addr = format!("0.0.0.0:{}", port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    
    tracing::info!("Guardian Agent server starting on {}", addr);
    axum::serve(listener, app).await?;
    Ok(())
}


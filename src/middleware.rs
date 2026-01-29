//! HTTP middleware for Guardian Agent
//! Provides request ID tracking, input validation, authentication, and rate limiting

use axum::{
    extract::Request,
    http::{HeaderName, HeaderValue, StatusCode},
    middleware::Next,
    response::Response,
};
use std::collections::HashMap;
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};
use uuid::Uuid;
use serde::{Deserialize, Serialize};

/// Authenticated user context (set by auth middleware)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthUser {
    pub user_id: String,
    pub source: AuthSource,
}

/// How the user was authenticated
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthSource {
    Jwt,
    ApiKey,
}

/// Request ID header name
const REQUEST_ID_HEADER: &str = "x-request-id";
const CORRELATION_ID_HEADER: &str = "x-correlation-id";

/// Security headers: HSTS, CSP, X-Frame-Options, X-Content-Type-Options
pub async fn security_headers_middleware(
    request: Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        HeaderName::from_static("strict-transport-security"),
        HeaderValue::from_static("max-age=31536000; includeSubDomains; preload"),
    );
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'"),
    );
    headers.insert(
        HeaderName::from_static("x-xss-protection"),
        HeaderValue::from_static("1; mode=block"),
    );
    response
}

/// Maximum request body size (10MB)
const MAX_REQUEST_SIZE: usize = 10 * 1024 * 1024;

/// Request ID tracking middleware
pub async fn request_id_middleware(
    mut request: Request,
    next: Next,
) -> Response {
    // Generate or extract request ID
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    // Extract or generate correlation ID
    let correlation_id = request
        .headers()
        .get(CORRELATION_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    // Add request ID to request extensions for handlers to access
    request.extensions_mut().insert(request_id.clone());
    request.extensions_mut().insert(correlation_id.clone());

    // Process request
    let mut response = next.run(request).await;

    // Add request ID to response headers
    let header_name = HeaderName::from_static(REQUEST_ID_HEADER);
    if let Ok(header_value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert(header_name, header_value);
    }

    let correlation_header_name = HeaderName::from_static(CORRELATION_ID_HEADER);
    if let Ok(header_value) = HeaderValue::from_str(&correlation_id) {
        response.headers_mut().insert(correlation_header_name, header_value);
    }

    response
}

/// Request size validation middleware
pub async fn request_size_middleware(
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    // Check Content-Length header if present
    if let Some(content_length) = request.headers().get("content-length") {
        if let Ok(length_str) = content_length.to_str() {
            if let Ok(length) = length_str.parse::<usize>() {
                if length > MAX_REQUEST_SIZE {
                    return Err(StatusCode::PAYLOAD_TOO_LARGE);
                }
            }
        }
    }

    // For streaming requests, we'd need to check the body
    // For now, we rely on Content-Length header
    Ok(next.run(request).await)
}

/// Token bucket state for one key (e.g. IP)
#[derive(Clone)]
struct TokenBucketState {
    last_refill: Instant,
    tokens: f64,
}

/// Per-key rate limit store (token bucket). Key is typically client IP or user id.
pub struct RateLimitStore {
    buckets: Mutex<HashMap<String, TokenBucketState>>,
    capacity: f64,
    refill_rate: f64,
}

impl RateLimitStore {
    pub fn new(capacity: usize, refill_rate: f64) -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
            capacity: capacity as f64,
            refill_rate,
        }
    }

    /// Check whether the key is allowed and consume one token. Returns (allowed, remaining_tokens).
    pub fn check(&self, key: &str) -> (bool, u32) {
        let mut buckets = self.buckets.lock().unwrap();
        let now = Instant::now();
        let entry = buckets.entry(key.to_string()).or_insert_with(|| TokenBucketState {
            last_refill: now,
            tokens: self.capacity,
        });
        let elapsed = now.duration_since(entry.last_refill).as_secs_f64();
        entry.tokens = (entry.tokens + elapsed * self.refill_rate).min(self.capacity);
        entry.last_refill = now;
        if entry.tokens >= 1.0 {
            entry.tokens -= 1.0;
            let remaining = entry.tokens.floor().max(0.0) as u32;
            (true, remaining)
        } else {
            (false, 0)
        }
    }
}

/// Per-key lockout state (fail count and lock expiry)
struct LockoutEntry {
    fail_count: u32,
    lock_expires_at: Option<Instant>,
}

/// Account lockout store: after N failed auth attempts, lock key for M minutes. Key is typically client IP.
pub struct LockoutStore {
    entries: RwLock<HashMap<String, LockoutEntry>>,
    max_attempts: u32,
    lock_duration: Duration,
}

impl LockoutStore {
    pub fn new(max_attempts: u32, lock_duration_minutes: u64) -> Self {
        Self {
            entries: RwLock::new(HashMap::new()),
            max_attempts,
            lock_duration: Duration::from_secs(lock_duration_minutes.saturating_mul(60)),
        }
    }

    /// Returns true if the key is currently locked (within lockout window).
    pub fn is_locked(&self, key: &str) -> bool {
        let mut entries = self.entries.write().unwrap();
        let now = Instant::now();
        let entry = match entries.get_mut(key) {
            Some(e) => e,
            None => return false,
        };
        if let Some(expires) = entry.lock_expires_at {
            if now < expires {
                return true;
            }
            // Expired: clear lock so they can try again
            entry.lock_expires_at = None;
            entry.fail_count = 0;
        }
        false
    }

    /// Record a failed auth attempt; may set lock if threshold reached.
    pub fn record_failure(&self, key: &str) {
        let mut entries = self.entries.write().unwrap();
        let entry = entries.entry(key.to_string()).or_insert_with(|| LockoutEntry {
            fail_count: 0,
            lock_expires_at: None,
        });
        entry.fail_count = entry.fail_count.saturating_add(1);
        if entry.fail_count >= self.max_attempts {
            entry.lock_expires_at = Some(Instant::now() + self.lock_duration);
        }
    }

    /// Record successful auth; clear fail count and lock for this key.
    pub fn record_success(&self, key: &str) {
        let _ = self.entries.write().unwrap().remove(key);
    }
}

/// One session entry: client key (e.g. IP) and last activity time
struct SessionEntry {
    client_key: String,
    last_activity: Instant,
}

/// Session store: per-user sessions with TTL and max concurrent limit. Key = user_id, value = list of (client_key, last_activity).
pub struct SessionStore {
    per_user: RwLock<HashMap<String, Vec<SessionEntry>>>,
    ttl: Duration,
    max_per_user: usize,
}

impl SessionStore {
    pub fn new(session_ttl_minutes: u64, max_sessions_per_user: usize) -> Self {
        Self {
            per_user: RwLock::new(HashMap::new()),
            ttl: Duration::from_secs(session_ttl_minutes.saturating_mul(60)),
            max_per_user: if max_sessions_per_user == 0 {
                usize::MAX
            } else {
                max_sessions_per_user
            },
        }
    }

    /// Record or refresh a session for (user_id, client_key). Prunes expired and evicts oldest if over limit.
    pub fn record_session(&self, user_id: &str, client_key: &str) {
        let now = Instant::now();
        let mut per_user = self.per_user.write().unwrap();
        let entries = per_user.entry(user_id.to_string()).or_default();

        // Prune expired
        entries.retain(|e| now.duration_since(e.last_activity) < self.ttl);

        // Update or add this client
        if let Some(e) = entries.iter_mut().find(|e| e.client_key == client_key) {
            e.last_activity = now;
        } else {
            entries.push(SessionEntry {
                client_key: client_key.to_string(),
                last_activity: now,
            });
        }

        // Enforce max: keep newest, drop oldest
        entries.sort_by_key(|e| e.last_activity);
        if entries.len() > self.max_per_user {
            entries.drain(0..(entries.len() - self.max_per_user));
        }
    }

    /// Returns true if (user_id, client_key) has a non-expired session.
    pub fn has_valid_session(&self, user_id: &str, client_key: &str) -> bool {
        let now = Instant::now();
        let mut per_user = self.per_user.write().unwrap();
        let entries = per_user.entry(user_id.to_string()).or_default();
        entries.retain(|e| now.duration_since(e.last_activity) < self.ttl);
        entries.iter().any(|e| e.client_key == client_key)
    }
}

/// Extract client key for rate limiting (X-Forwarded-For, X-Real-IP, or "unknown")
pub fn client_key_from_request(request: &Request) -> String {
    request
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .or_else(|| {
            request
                .headers()
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "unknown".to_string())
}

/// Path sanitization helper
pub fn sanitize_path(path: &str) -> Result<String, StatusCode> {
    // Prevent path traversal attacks
    if path.contains("..") {
        return Err(StatusCode::BAD_REQUEST);
    }

    // Normalize: collapse multiple slashes, remove leading/trailing slashes
    let mut sanitized = path
        .replace("//", "/")
        .trim_matches('/')
        .to_string();
    while sanitized.contains("//") {
        sanitized = sanitized.replace("//", "/");
    }

    Ok(sanitized)
}

/// Max length for path param IDs (user, tenant, entry, etc.)
pub const MAX_ID_LEN: usize = 256;

/// Allowed characters for IDs: alphanumeric, hyphen, underscore
pub fn validate_id(id: &str, max_len: usize) -> Result<(), StatusCode> {
    if id.is_empty() || id.len() > max_len {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(())
}

/// Allowed framework names for compliance/regulatory endpoints
const VALID_FRAMEWORKS: &[&str] = &["SOC2Type2", "HIPAA", "GDPR", "PCIDSS", "ISO27001"];

pub fn validate_framework(framework: &str) -> Result<(), StatusCode> {
    if framework.is_empty() || framework.len() > 64 {
        return Err(StatusCode::BAD_REQUEST);
    }
    if VALID_FRAMEWORKS.contains(&framework) {
        Ok(())
    } else {
        Err(StatusCode::BAD_REQUEST)
    }
}

/// Sanitize string length for display/safe storage (truncate to max_len)
pub fn truncate_safe(s: &str, max_len: usize) -> String {
    if s.len() <= max_len {
        s.to_string()
    } else {
        s.chars().take(max_len).collect::<String>()
    }
}

/// Validate JSON request structure
pub fn validate_json_structure(
    json: &serde_json::Value,
    max_depth: usize,
) -> Result<(), StatusCode> {
    if max_depth == 0 {
        return Err(StatusCode::BAD_REQUEST);
    }

    match json {
        serde_json::Value::Object(map) => {
            if map.len() > 1000 {
                return Err(StatusCode::BAD_REQUEST);
            }
            for value in map.values() {
                validate_json_structure(value, max_depth - 1)?;
            }
        }
        serde_json::Value::Array(arr) => {
            if arr.len() > 10000 {
                return Err(StatusCode::BAD_REQUEST);
            }
            for value in arr {
                validate_json_structure(value, max_depth - 1)?;
            }
        }
        _ => {}
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_path() {
        assert!(sanitize_path("../etc/passwd").is_err());
        assert!(sanitize_path("//tmp//file").is_ok());
        assert_eq!(sanitize_path("/tmp/file").unwrap(), "tmp/file");
    }

    #[test]
    fn test_validate_json_structure() {
        let valid_json = serde_json::json!({"key": "value"});
        assert!(validate_json_structure(&valid_json, 10).is_ok());

        let deep_json = serde_json::json!({
            "level1": {
                "level2": {
                    "level3": {
                        "level4": {
                            "level5": "value"
                        }
                    }
                }
            }
        });
        assert!(validate_json_structure(&deep_json, 10).is_ok());
        assert!(validate_json_structure(&deep_json, 3).is_err());
    }
}


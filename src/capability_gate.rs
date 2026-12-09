//! Capability gate for issuing and validating JWT tokens

use crate::GuardianResult;
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;

/// Capability token claims
#[derive(Debug, Serialize, Deserialize)]
struct CapabilityClaims {
    action: String,
    resource: String,
    iat: i64,
    exp: i64,
    metadata: serde_json::Value,
}

/// Capability validation result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityValidationResult {
    pub valid: bool,
    pub reason: String,
    pub payload: Option<serde_json::Value>,
}

/// Capability gate for JWT tokens
pub struct CapabilityGate {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
    algorithm: jsonwebtoken::Algorithm,
    ttl_seconds: i64,
    #[allow(dead_code)]
    secret_key: Arc<RwLock<Vec<u8>>>,
}

impl CapabilityGate {
    /// Create a new capability gate
    pub fn new(secret_key: Option<Vec<u8>>, ttl_seconds: u64) -> Self {
        let secret = secret_key.unwrap_or_else(|| {
            use rand::RngCore;
            let mut key = vec![0u8; 32];
            rand::thread_rng().fill_bytes(&mut key);
            key
        });

        let encoding_key = EncodingKey::from_secret(&secret);
        let decoding_key = DecodingKey::from_secret(&secret);

        Self {
            encoding_key,
            decoding_key,
            algorithm: jsonwebtoken::Algorithm::HS256,
            ttl_seconds: ttl_seconds as i64,
            secret_key: Arc::new(RwLock::new(secret)),
        }
    }

    /// Issue a capability token
    pub fn issue_capability(
        &self,
        action: &str,
        resource: &str,
        metadata: &serde_json::Value,
    ) -> GuardianResult<String> {
        let now = Utc::now();
        let exp = now + Duration::seconds(self.ttl_seconds);

        let claims = CapabilityClaims {
            action: action.to_string(),
            resource: resource.to_string(),
            iat: now.timestamp(),
            exp: exp.timestamp(),
            metadata: metadata.clone(),
        };

        let token = encode(
            &Header::new(self.algorithm),
            &claims,
            &self.encoding_key,
        )?;

        Ok(token)
    }

    /// Validate a capability token
    pub fn validate_capability(
        &self,
        token: &str,
        expected_action: Option<&str>,
        expected_resource: Option<&str>,
    ) -> GuardianResult<CapabilityValidationResult> {
        let mut validation = Validation::new(self.algorithm);
        validation.validate_exp = true;

        let token_data = decode::<CapabilityClaims>(token, &self.decoding_key, &validation)?;

        let claims = token_data.claims;

        // Verify action if provided
        if let Some(expected) = expected_action {
            if claims.action != expected {
                return Ok(CapabilityValidationResult {
                    valid: false,
                    reason: format!(
                        "Token action '{}' does not match expected '{}'",
                        claims.action, expected
                    ),
                    payload: None,
                });
            }
        }

        // Verify resource if provided
        if let Some(expected) = expected_resource {
            if claims.resource != expected {
                return Ok(CapabilityValidationResult {
                    valid: false,
                    reason: format!(
                        "Token resource '{}' does not match expected '{}'",
                        claims.resource, expected
                    ),
                    payload: None,
                });
            }
        }

        let payload = serde_json::json!({
            "action": claims.action,
            "resource": claims.resource,
            "metadata": claims.metadata,
            "iat": claims.iat,
            "exp": claims.exp,
        });

        Ok(CapabilityValidationResult {
            valid: true,
            reason: "Token is valid".to_string(),
            payload: Some(payload),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_issue_and_validate() {
        let gate = CapabilityGate::new(None, 300);
        
        let metadata = serde_json::json!({});
        let token = gate.issue_capability("file_write", "/tmp/test.txt", &metadata)
            .unwrap();
        
        let result = gate.validate_capability(&token, Some("file_write"), Some("/tmp/test.txt"))
            .unwrap();
        
        assert!(result.valid);
    }

    #[test]
    fn test_wrong_action() {
        let gate = CapabilityGate::new(None, 300);
        
        let metadata = serde_json::json!({});
        let token = gate.issue_capability("file_write", "/tmp/test.txt", &metadata)
            .unwrap();
        
        let result = gate.validate_capability(&token, Some("file_read"), None)
            .unwrap();
        
        assert!(!result.valid);
    }

    /// The TTL given at construction must land in the token's exp claim
    /// (the agent passes config.capabilities.ttl_seconds here; it was
    /// previously hardcoded to 300 regardless of config).
    #[test]
    fn test_ttl_is_respected() {
        use base64::Engine;
        let gate = CapabilityGate::new(None, 7);
        let token = gate
            .issue_capability("file_write", "/tmp/test.txt", &serde_json::json!({}))
            .unwrap();

        // Decode without expiration validation to inspect the exp claim
        // (jsonwebtoken serializes claims as URL-safe base64, no padding).
        let token_part = token.split('.').nth(1).unwrap();
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(token_part)
            .unwrap();
        let claims: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        let exp = claims["exp"].as_i64().unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let delta = exp - now;
        assert!(
            (0..=8).contains(&delta),
            "exp must be ~7s from now (the config TTL), got {}s",
            delta
        );
    }
}


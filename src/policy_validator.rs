//! Policy validator using Open Policy Agent (OPA)

use crate::{GuardianError, GuardianResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Policy validation result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationResult {
    pub allowed: bool,
    pub reason: String,
    pub rule: String,
    pub needs_reasoning: bool,
}

/// Policy validator using OPA
pub struct PolicyValidator {
    #[allow(dead_code)]
    policy_paths: Vec<PathBuf>,
    #[allow(dead_code)]
    policies: Vec<String>,
    opa_url: Option<String>,
    #[allow(dead_code)]
    policy_bundle: Arc<RwLock<Option<Vec<u8>>>>,
}

impl PolicyValidator {
    /// Create a new policy validator
    pub fn new(
        policy_paths: Vec<PathBuf>,
        policies: Vec<String>,
        opa_url: Option<String>,
    ) -> Self {
        Self {
            policy_paths,
            policies,
            opa_url,
            policy_bundle: Arc::new(RwLock::new(None)),
        }
    }

    /// Validate an action against policies
    pub async fn validate(
        &self,
        action: &HashMap<String, serde_json::Value>,
        input_data: &HashMap<String, serde_json::Value>,
    ) -> GuardianResult<ValidationResult> {
        // Try OPA server mode first (faster)
        if let Some(opa_url) = &self.opa_url {
            return self.validate_with_opa_server(opa_url, action, input_data).await;
        }

        // Fallback to OPA CLI or embedded evaluation
        self.validate_fallback(action, input_data).await
    }

    /// Validate using OPA server (HTTP API)
    async fn validate_with_opa_server(
        &self,
        opa_url: &str,
        action: &HashMap<String, serde_json::Value>,
        input_data: &HashMap<String, serde_json::Value>,
    ) -> GuardianResult<ValidationResult> {
        let client = reqwest::Client::new();
        let url = format!("{}/v1/data/guardian/allow", opa_url);

        let input = serde_json::json!({
            "action": action,
            "input": input_data,
        });

        let response = client
            .post(&url)
            .json(&input)
            .send()
            .await?;

        if !response.status().is_success() {
            return Err(GuardianError::OpaError(format!(
                "OPA server returned status: {}",
                response.status()
            )));
        }

        let result: serde_json::Value = response.json().await?;
        let allowed = result
            .get("result")
            .and_then(|r| r.as_bool())
            .unwrap_or(false);

        Ok(ValidationResult {
            allowed,
            reason: "Policy evaluation completed".to_string(),
            rule: "guardian.allow".to_string(),
            needs_reasoning: false,
        })
    }

    /// Fallback validation (simple rule-based)
    async fn validate_fallback(
        &self,
        action: &HashMap<String, serde_json::Value>,
        _input_data: &HashMap<String, serde_json::Value>,
    ) -> GuardianResult<ValidationResult> {
        // Simple fallback: deny explicitly denied actions
        if let Some(action_type) = action.get("type") {
            if let Some(type_str) = action_type.as_str() {
                if type_str == "deny" || type_str == "block" {
                    return Ok(ValidationResult {
                        allowed: false,
                        reason: "Action type is explicitly denied".to_string(),
                        rule: "fallback".to_string(),
                        needs_reasoning: false,
                    });
                }
            }
        }

        // If unclear, flag for reasoning
        Ok(ValidationResult {
            allowed: false, // Deny by default
            reason: "Action requires LLM reasoning".to_string(),
            rule: "ambiguous".to_string(),
            needs_reasoning: true,
        })
    }

    /// Reload policies
    pub async fn reload(&mut self) -> GuardianResult<()> {
        // Reload policy bundle
        // This would rebuild the OPA bundle if needed
        *self.policy_bundle.write().await = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[tokio::test]
    async fn test_policy_validator_fallback() {
        let validator = PolicyValidator::new(Vec::new(), Vec::new(), None);
        
        let mut action = HashMap::new();
        action.insert("type".to_string(), serde_json::Value::String("deny".to_string()));
        
        let input_data = HashMap::new();
        
        let result = validator.validate(&action, &input_data).await.unwrap();
        assert!(!result.allowed);
        assert!(!result.needs_reasoning);
    }
}


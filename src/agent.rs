//! High-level Guardian Agent that orchestrates all components

use crate::{
    PolicyValidator, ImmutableLogger, CapabilityGate, MetricsCollector,
    GuardianConfig, GuardianResult,
};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use serde_json::Value;

/// Validation result
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ValidationResult {
    pub allowed: bool,
    pub reason: String,
    pub verdict_id: String,
    pub device_id: String,
    pub confidence: f64,
    pub from_cache: bool,
    pub capability_token: Option<String>,
}

/// Guardian Agent - main orchestrator
pub struct GuardianAgent {
    policy_validator: Arc<RwLock<PolicyValidator>>,
    logger: Arc<ImmutableLogger>,
    capability_gate: Arc<CapabilityGate>,
    metrics: Arc<MetricsCollector>,
    #[allow(dead_code)]
    config: GuardianConfig,
    device_id: String,
}

impl GuardianAgent {
    /// Create a new Guardian Agent
    pub async fn new(config: GuardianConfig) -> GuardianResult<Self> {
        // Initialize policy validator
        let policy_validator = Arc::new(RwLock::new(
            PolicyValidator::new(
                config.policy_paths.clone(),
                config.policies.clone(),
                config.opa_url.clone(),
            )
        ));

        // Initialize logger
        let logger = Arc::new(
            ImmutableLogger::new(
                &config.log_path,
                config.signing_key_path.as_ref(),
                100, // rotate_size_mb
            ).await?
        );

        let device_id = logger.get_device_id();

        // Initialize capability gate
        let capability_gate = Arc::new(CapabilityGate::new(None, 300));

        // Initialize metrics
        let metrics = Arc::new(MetricsCollector::new());

        Ok(Self {
            policy_validator,
            logger,
            capability_gate,
            metrics,
            config,
            device_id,
        })
    }

    /// Validate an action
    pub async fn validate_action(
        &self,
        action: &HashMap<String, Value>,
        input_data: Option<&HashMap<String, Value>>,
        context: Option<&HashMap<String, Value>>,
    ) -> GuardianResult<ValidationResult> {
        let start = std::time::Instant::now();
        let input_map = input_data.cloned().unwrap_or_default();

        // Validate with policy validator
        let validator = self.policy_validator.read().await;
        let policy_result = validator.validate(action, &input_map).await?;

        // Determine if LLM reasoning is needed
        let (allowed, reason, confidence) = if policy_result.needs_reasoning {
            // TODO: Integrate LLM reasoner
            // For now, deny by default
            (false, "Action requires LLM reasoning (not implemented)".to_string(), 0.5)
        } else {
            (
                policy_result.allowed,
                policy_result.reason,
                if policy_result.allowed { 1.0 } else { 0.0 },
            )
        };

        // Issue capability token if needed
        let capability_token = if allowed {
            // Check if capability is required from context
            let requires_capability = context
                .and_then(|c| c.get("requires_capability"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            if requires_capability {
                let action_type = action.get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let resource = action.get("resource")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                
                Some(self.capability_gate.issue_capability(
                    action_type,
                    resource,
                    &serde_json::json!({}),
                )?)
            } else {
                None
            }
        } else {
            None
        };

        // Generate verdict ID
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        let action_str = serde_json::to_string(action).unwrap_or_default();
        action_str.hash(&mut hasher);
        start.elapsed().as_nanos().hash(&mut hasher);
        let verdict_id = format!("{:x}", hasher.finish());

        // Create verdict
        let verdict = serde_json::json!({
            "allowed": allowed,
            "reason": reason.clone(),
            "timestamp": chrono::Utc::now().to_rfc3339(),
            "device_id": self.device_id.clone(),
            "policy_rule": policy_result.rule,
            "confidence": confidence,
        });

        // Log the event
        let action_json = serde_json::to_value(action).unwrap_or_default();
        let metadata = serde_json::json!({
            "input_data": input_map,
            "context": context,
            "latency_ms": start.elapsed().as_millis(),
        });

        self.logger.log(
            "action_validated",
            &action_json,
            &verdict,
            &metadata,
        ).await?;

        // Record metrics
        self.metrics.record_validation(allowed, false);

        Ok(ValidationResult {
            allowed,
            reason,
            verdict_id,
            device_id: self.device_id.clone(),
            confidence,
            from_cache: false,
            capability_token,
        })
    }

    /// Validate a capability token
    pub async fn validate_capability(
        &self,
        token: &str,
        expected_action: Option<&str>,
        expected_resource: Option<&str>,
    ) -> GuardianResult<crate::capability_gate::CapabilityValidationResult> {
        let result = self.capability_gate.validate_capability(
            token,
            expected_action,
            expected_resource,
        )?;

        // Log the validation
        let action_json = serde_json::json!({
            "type": expected_action.unwrap_or("unknown"),
            "resource": expected_resource.unwrap_or("unknown"),
        });
        let verdict_json = serde_json::json!({
            "valid": result.valid,
            "reason": result.reason.clone(),
        });

        self.logger.log(
            "capability_validated",
            &action_json,
            &verdict_json,
            &serde_json::json!({}),
        ).await?;

        Ok(result)
    }

    /// Reload policies
    pub async fn reload_policies(&self) -> GuardianResult<()> {
        let mut validator = self.policy_validator.write().await;
        validator.reload().await?;
        Ok(())
    }

    /// Get device ID
    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// Get metrics
    pub fn get_metrics(&self) -> crate::metrics::MetricsSnapshot {
        self.metrics.get_metrics()
    }
}


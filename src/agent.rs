//! High-level Guardian Agent that orchestrates all components

use crate::{
    PolicyValidator, ImmutableLogger, CapabilityGate, MetricsCollector,
    GuardianConfig, GuardianResult,
    RetentionManager, PIIDetector, EncryptionManager, AccessControl,
    ComplianceReporter, ForensicEngine, TenantManager, ChainOfCustodyManager,
    RegulatoryMapper, AnalyticsEngine, LLMReasoner, MCPMonitor,
    audit::AuditLog,
    secrets,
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
    // Phase 1: Critical compliance features
    retention_manager: Option<Arc<RetentionManager>>,
    pii_detector: Option<Arc<RwLock<PIIDetector>>>,
    encryption_manager: Option<Arc<RwLock<EncryptionManager>>>,
    rbac: Option<Arc<AccessControl>>,
    // Phase 2: Important compliance features
    compliance_reporter: Arc<ComplianceReporter>,
    forensic_engine: Option<Arc<ForensicEngine>>,
    tenant_manager: Option<Arc<RwLock<TenantManager>>>,
    // Phase 3: Advanced features
    chain_of_custody: Option<Arc<ChainOfCustodyManager>>,
    regulatory_mapper: Arc<RegulatoryMapper>,
    analytics_engine: Option<Arc<AnalyticsEngine>>,
    // LLM Reasoner
    reasoner: Option<Arc<LLMReasoner>>,
    // MCP Monitor
    mcp_monitor: Option<Arc<MCPMonitor>>,
    // Audit log for admin operations
    audit_log: Option<Arc<AuditLog>>,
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

        // Initialize logger: prefer signing key from env (secrets manager), else path/file
        let logger = if let Some(ref env_var) = config.signing_key_env {
            let key = secrets::load_key_from_env(env_var)?;
            Arc::new(
                ImmutableLogger::new_with_key(&config.log_path, key, 100).await?
            )
        } else {
            Arc::new(
                ImmutableLogger::new(
                    &config.log_path,
                    config.signing_key_path.as_ref(),
                    100, // rotate_size_mb
                ).await?
            )
        };

        let device_id = logger.get_device_id();

        // Initialize capability gate (TTL from config; only HS256 is implemented)
        let capability_gate = Arc::new(CapabilityGate::new(
            None,
            config.capabilities.ttl_seconds,
        ));
        if config.capabilities.algorithm != "HS256" {
            tracing::warn!(
                "capabilities.algorithm {:?} was requested but only HS256 is implemented; using HS256",
                config.capabilities.algorithm
            );
        }

        // Initialize metrics
        let metrics = Arc::new(MetricsCollector::new());

        // Phase 1: Initialize retention manager
        let state_dir = config.effective_state_dir();
        let retention_manager = if config.retention.enabled {
            let log_dir = config.log_path.parent()
                .unwrap_or(std::path::Path::new("/var/lib/guardian"))
                .to_path_buf();
            Some(Arc::new(RetentionManager::new(
                config.retention.clone(),
                log_dir,
                Some(state_dir.clone()),
            )))
        } else {
            None
        };

        // Phase 1: Initialize PII detector
        let pii_detector = if config.pii.enabled {
            match PIIDetector::new(config.pii.clone()) {
                Ok(detector) => Some(Arc::new(RwLock::new(detector))),
                Err(_) => None,
            }
        } else {
            None
        };

        // Phase 1: Initialize encryption manager. When the operator enabled
        // encryption, an initialization failure must be fatal: silently
        // continuing would write plaintext logs the operator believes are
        // encrypted at rest.
        let encryption_manager = if config.encryption.enabled {
            Some(Arc::new(RwLock::new(
                EncryptionManager::new(config.encryption.clone()).await?,
            )))
        } else {
            None
        };

        // Phase 1: Initialize RBAC
        let rbac = if config.rbac.enabled {
            Some(Arc::new(AccessControl::new(config.rbac.clone(), Some(state_dir.clone()))))
        } else {
            None
        };

        // Phase 2: Initialize compliance reporter
        let compliance_reporter = Arc::new(ComplianceReporter::new());

        // Phase 2: Initialize forensic engine
        let forensic_engine = {
            let log_dir = config.log_path.parent()
                .unwrap_or(std::path::Path::new("/var/lib/guardian"))
                .to_path_buf();
            Some(Arc::new(ForensicEngine::new(log_dir)))
        };

        // Phase 2: Initialize tenant manager
        let tenant_manager = Some(Arc::new(RwLock::new(TenantManager::new())));

        // Phase 3: Initialize chain of custody (optional)
        let chain_of_custody = None; // Requires external TSA

        // Phase 3: Initialize regulatory mapper
        let regulatory_mapper = Arc::new(RegulatoryMapper::new());

        // Phase 3: Initialize analytics engine (optional)
        let analytics_engine = None;

        // Initialize LLM reasoner (if configured)
        let reasoner = if !config.reasoner.base_url.is_empty() {
            Some(Arc::new(LLMReasoner::new(config.reasoner.clone())))
        } else {
            None
        };

        // Initialize MCP monitor (if enabled)
        let mcp_monitor = if config.mcp.enabled {
            Some(Arc::new(MCPMonitor::new(config.mcp.clone())))
        } else {
            None
        };

        // Audit log for admin operations
        let audit_log = if config.audit.enabled {
            Some(Arc::new(AuditLog::new(config.audit.max_entries, Some(state_dir.clone()))))
        } else {
            None
        };

        Ok(Self {
            policy_validator,
            logger,
            capability_gate,
            metrics,
            config,
            device_id,
            retention_manager,
            pii_detector,
            encryption_manager,
            rbac,
            compliance_reporter,
            forensic_engine,
            tenant_manager,
            chain_of_custody,
            regulatory_mapper,
            analytics_engine,
            reasoner,
            mcp_monitor,
            audit_log,
        })
    }

    /// Record an audit event (no-op if audit disabled)
    pub async fn record_audit(
        &self,
        actor_id: &str,
        operation: &str,
        target_type: &str,
        target_id: &str,
        success: bool,
        details: Option<serde_json::Value>,
    ) {
        if let Some(ref log) = self.audit_log {
            log.record(actor_id, operation, target_type, target_id, success, details).await;
        }
    }

    /// List audit entries with optional filter
    pub async fn get_audit_entries(&self, filter: &crate::AuditFilter) -> Vec<crate::AuditEntry> {
        if let Some(ref log) = self.audit_log {
            log.list(filter).await
        } else {
            Vec::new()
        }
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
        let policy_result = match validator.validate(action, &input_map).await {
            Ok(result) => result,
            Err(e) => {
                self.metrics.record_error_by_type("policy_validation").await;
                return Err(e);
            }
        };

        // Determine if LLM reasoning is needed
        let (allowed, reason, confidence) = if policy_result.needs_reasoning {
            // Use LLM reasoner if available
            if let Some(ref reasoner) = self.reasoner {
                self.metrics.record_llm_reasoning();
                match reasoner.reason(
                    action,
                    &self.config.policies,
                    context,
                ).await {
                    Ok(result) => {
                        (result.allowed, result.reason, result.confidence)
                    }
                    Err(e) => {
                        // If LLM fails, deny by default for safety
                        self.metrics.record_error_by_type("llm_reasoning").await;
                        tracing::warn!("LLM reasoning failed: {}, denying by default", e);
                        (false, format!("LLM reasoning failed: {} (denied for safety)", e), 0.3)
                    }
                }
            } else {
                // No reasoner configured, deny by default
                (false, "Action requires LLM reasoning but reasoner is not configured".to_string(), 0.5)
            }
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

        // Log the event (PII redaction applied when pii_detector is enabled)
        let action_json = serde_json::to_value(action).unwrap_or_default();
        let metadata = serde_json::json!({
            "input_data": input_map,
            "context": context,
            "latency_ms": start.elapsed().as_millis(),
        });

        self.log_event("action_validated", &action_json, &verdict, &metadata).await?;

        // Record metrics
        self.metrics.record_validation(allowed, false);
        self.metrics.record_latency_from_instant(start).await;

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
        let result = match self.capability_gate.validate_capability(
            token,
            expected_action,
            expected_resource,
        ) {
            Ok(result) => result,
            Err(e) => {
                self.metrics.record_error_by_type("capability_validation").await;
                return Err(e);
            }
        };

        // Log the validation (PII redaction applied when pii_detector is enabled)
        let action_json = serde_json::json!({
            "type": expected_action.unwrap_or("unknown"),
            "resource": expected_resource.unwrap_or("unknown"),
        });
        let verdict_json = serde_json::json!({
            "valid": result.valid,
            "reason": result.reason.clone(),
        });

        self.log_event("capability_validated", &action_json, &verdict_json, &serde_json::json!({})).await?;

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

    /// Get auth configuration (for API authentication)
    pub fn auth_config(&self) -> &crate::config::AuthConfig {
        &self.config.auth
    }

    /// Get TLS configuration (for HTTPS)
    pub fn tls_config(&self) -> &crate::config::TlsConfig {
        &self.config.tls
    }

    /// Get metrics
    pub async fn get_metrics(&self) -> crate::metrics::MetricsSnapshot {
        self.metrics.get_metrics().await
    }

    /// Log an event; when PII detection is enabled, redacts before writing; when encryption is enabled, encrypts at rest.
    async fn log_event(
        &self,
        event_type: &str,
        action: &serde_json::Value,
        verdict: &serde_json::Value,
        metadata: &serde_json::Value,
    ) -> GuardianResult<()> {
        let (action, verdict, metadata) = if let Some(ref pii) = self.pii_detector {
            let mut action = action.clone();
            let mut verdict = verdict.clone();
            let mut metadata = metadata.clone();
            let detector = pii.read().await;
            detector.redact_pii(&mut action);
            detector.redact_pii(&mut verdict);
            detector.redact_pii(&mut metadata);
            (action, verdict, metadata)
        } else {
            (action.clone(), verdict.clone(), metadata.clone())
        };

        if let Some(ref enc) = self.encryption_manager {
            let enc_guard = enc.read().await;
            if enc_guard.get_config().enabled {
                let mut entry = crate::logger::LogEntry {
                    timestamp: chrono::Utc::now().to_rfc3339(),
                    event_type: event_type.to_string(),
                    action,
                    verdict,
                    metadata,
                    signature: String::new(),
                };
                entry.signature = self.logger.sign_entry(&entry)?;
                let entry_json = serde_json::to_string(&entry)?;
                let encrypted = enc_guard.encrypt(entry_json.as_bytes())?;
                drop(enc_guard);
                let line = serde_json::to_string(&encrypted)?;
                return self.logger.log_encrypted_line(&line).await;
            }
        }

        self.logger.log(event_type, &action, &verdict, &metadata).await
    }

    // Phase 1: Retention methods
    pub async fn process_retention(&self) -> crate::GuardianResult<crate::retention::RetentionStats> {
        if let Some(ref retention) = self.retention_manager {
            retention.process_all_logs().await
        } else {
            Err(crate::GuardianError::InternalError("Retention not enabled".to_string()))
        }
    }

    pub async fn get_retention_config(&self) -> crate::GuardianResult<crate::retention::RetentionConfig> {
        if let Some(ref retention) = self.retention_manager {
            Ok(retention.get_config().await)
        } else {
            Err(crate::GuardianError::InternalError("Retention not enabled".to_string()))
        }
    }

    pub async fn add_legal_hold(&self, file_path: String) -> crate::GuardianResult<()> {
        if let Some(ref retention) = self.retention_manager {
            retention.add_legal_hold(file_path).await
        } else {
            Err(crate::GuardianError::InternalError("Retention not enabled".to_string()))
        }
    }

    pub async fn update_retention_config(&self, config: crate::retention::RetentionConfig) -> crate::GuardianResult<()> {
        if let Some(ref retention) = self.retention_manager {
            retention.update_config(config).await
        } else {
            Err(crate::GuardianError::InternalError("Retention not enabled".to_string()))
        }
    }

    pub async fn get_retention_stats(&self) -> crate::GuardianResult<crate::retention::RetentionStats> {
        if let Some(ref retention) = self.retention_manager {
            Ok(retention.get_last_stats().await)
        } else {
            Err(crate::GuardianError::InternalError("Retention not enabled".to_string()))
        }
    }

    pub async fn get_legal_holds(&self) -> crate::GuardianResult<Vec<String>> {
        if let Some(ref retention) = self.retention_manager {
            Ok(retention.list_legal_holds().await)
        } else {
            Err(crate::GuardianError::InternalError("Retention not enabled".to_string()))
        }
    }

    pub async fn remove_legal_hold(&self, file_path: &str) -> crate::GuardianResult<()> {
        if let Some(ref retention) = self.retention_manager {
            retention.remove_legal_hold(file_path).await
        } else {
            Err(crate::GuardianError::InternalError("Retention not enabled".to_string()))
        }
    }

    // Phase 1: PII methods
    pub async fn test_pii_detection(&self, data: &mut serde_json::Value) -> crate::GuardianResult<Vec<crate::pii::PIIDetection>> {
        if let Some(ref pii) = self.pii_detector {
            let detector = pii.read().await;
            Ok(detector.redact_pii(data))
        } else {
            Ok(Vec::new())
        }
    }

    // Phase 1: RBAC methods
    pub async fn check_permission(&self, user_id: &str, permission: crate::rbac::Permission) -> bool {
        if let Some(ref rbac) = self.rbac {
            rbac.has_permission(user_id, permission).await
        } else {
            true // RBAC disabled, allow all
        }
    }

    pub async fn get_users(&self) -> Vec<crate::rbac::User> {
        if let Some(ref rbac) = self.rbac {
            rbac.list_users().await
        } else {
            Vec::new()
        }
    }

    pub async fn get_user(&self, user_id: &str) -> Option<crate::rbac::User> {
        if let Some(ref rbac) = self.rbac {
            rbac.get_user(user_id).await
        } else {
            None
        }
    }

    pub async fn add_user(&self, user: crate::rbac::User) -> crate::GuardianResult<()> {
        if let Some(ref rbac) = self.rbac {
            rbac.add_user(user).await
        } else {
            Err(crate::GuardianError::InternalError("RBAC not enabled".to_string()))
        }
    }

    pub async fn update_user(&self, user: crate::rbac::User) -> crate::GuardianResult<()> {
        if let Some(ref rbac) = self.rbac {
            rbac.update_user(user).await
        } else {
            Err(crate::GuardianError::InternalError("RBAC not enabled".to_string()))
        }
    }

    pub async fn delete_user(&self, user_id: &str) -> crate::GuardianResult<()> {
        if let Some(ref rbac) = self.rbac {
            rbac.remove_user(user_id).await
        } else {
            Err(crate::GuardianError::InternalError("RBAC not enabled".to_string()))
        }
    }

    pub async fn get_access_log(&self) -> Vec<crate::rbac::AccessLogEntry> {
        if let Some(ref rbac) = self.rbac {
            rbac.get_access_log().to_vec()
        } else {
            Vec::new()
        }
    }

    pub async fn rotate_encryption_key(&self) -> crate::GuardianResult<()> {
        if let Some(ref enc) = self.encryption_manager {
            let mut enc_guard = enc.write().await;
            enc_guard.rotate_key().await
        } else {
            Err(crate::GuardianError::InternalError("Encryption not enabled".to_string()))
        }
    }

    // Phase 2: Compliance methods
    pub async fn generate_compliance_report(
        &self,
        framework: crate::ComplianceFramework,
        period: crate::ComplianceDateRange,
    ) -> crate::GuardianResult<crate::ComplianceReport> {
        self.compliance_reporter.generate_report(framework, period).await
    }

    pub fn get_compliance_requirements(&self, framework: crate::ComplianceFramework) -> Vec<crate::compliance::ComplianceRequirement> {
        self.compliance_reporter.get_requirements(framework)
    }

    // Phase 2: Forensic methods
    pub async fn query_logs(&self, query: &crate::LogQuery) -> crate::GuardianResult<crate::QueryResult> {
        if let Some(ref forensics) = self.forensic_engine {
            forensics.query(query).await
        } else {
            Err(crate::GuardianError::InternalError("Forensic engine not available".to_string()))
        }
    }

    pub async fn get_timeline(
        &self,
        filters: &[crate::forensics::Filter],
        date_range: &crate::forensics::DateRange,
    ) -> crate::GuardianResult<Vec<crate::forensics::TimelineEntry>> {
        if let Some(ref forensics) = self.forensic_engine {
            forensics.get_timeline(filters, date_range).await
        } else {
            Err(crate::GuardianError::InternalError("Forensic engine not available".to_string()))
        }
    }

    pub async fn correlate_events(&self, entry_id: &str) -> crate::GuardianResult<Vec<crate::logger::LogEntry>> {
        if let Some(ref forensics) = self.forensic_engine {
            forensics.correlate_events(entry_id).await
        } else {
            Err(crate::GuardianError::InternalError("Forensic engine not available".to_string()))
        }
    }

    // Phase 2: Tenant methods
    pub async fn list_tenants(&self) -> Vec<crate::Tenant> {
        if let Some(ref tenants) = self.tenant_manager {
            tenants.read().await.list_tenants().await
        } else {
            Vec::new()
        }
    }

    pub async fn create_tenant(&self, tenant: crate::Tenant) -> crate::GuardianResult<()> {
        if let Some(ref tenants) = self.tenant_manager {
            tenants.read().await.create_tenant(tenant).await
        } else {
            Err(crate::GuardianError::InternalError("Tenant manager not available".to_string()))
        }
    }

    pub async fn get_tenant(&self, tenant_id: &str) -> Option<crate::Tenant> {
        if let Some(ref tenants) = self.tenant_manager {
            tenants.read().await.get_tenant(tenant_id).await
        } else {
            None
        }
    }

    pub async fn update_tenant(&self, tenant: crate::Tenant) -> crate::GuardianResult<()> {
        if let Some(ref tenants) = self.tenant_manager {
            tenants.read().await.update_tenant(tenant).await
        } else {
            Err(crate::GuardianError::InternalError("Tenant manager not available".to_string()))
        }
    }

    pub async fn delete_tenant(&self, tenant_id: &str) -> crate::GuardianResult<()> {
        if let Some(ref tenants) = self.tenant_manager {
            tenants.read().await.delete_tenant(tenant_id).await
        } else {
            Err(crate::GuardianError::InternalError("Tenant manager not available".to_string()))
        }
    }

    // Phase 3: Chain of custody and regulatory
    pub async fn get_chain_of_custody(&self, entry_id: &str) -> crate::GuardianResult<crate::ChainOfCustody> {
        if let Some(ref coc) = self.chain_of_custody {
            Ok(coc.create_chain(entry_id.to_string()))
        } else {
            Err(crate::GuardianError::InternalError("Chain of custody not available".to_string()))
        }
    }

    pub fn get_regulatory_mappings(&self, framework: crate::ComplianceFramework) -> crate::GuardianResult<crate::regulatory_mapping::FrameworkMapping> {
        self.regulatory_mapper.map_to_framework(framework)
    }

    pub fn analyze_gaps(&self, framework: crate::ComplianceFramework) -> crate::GuardianResult<crate::GapAnalysis> {
        self.regulatory_mapper.analyze_gaps(framework)
    }

    pub async fn detect_anomalies(&self) -> crate::GuardianResult<Vec<crate::Anomaly>> {
        if let Some(ref analytics) = self.analytics_engine {
            analytics.detect_anomalies().await
        } else {
            Ok(Vec::new())
        }
    }

    // Phase 3: Analytics methods
    pub async fn get_risk_score(&self, framework: crate::ComplianceFramework) -> crate::GuardianResult<crate::ComplianceRiskScore> {
        if let Some(ref analytics) = self.analytics_engine {
            analytics.calculate_risk_score(framework).await
        } else {
            Err(crate::GuardianError::InternalError("Analytics engine not available".to_string()))
        }
    }

    // MCP Monitoring methods
    pub async fn monitor_mcp_message(
        &self,
        message: &str,
        direction: crate::MCPDirection,
    ) -> crate::GuardianResult<crate::MCPMonitorResult> {
        if let Some(ref monitor) = self.mcp_monitor {
            let parsed = monitor.parse_message(message, direction)?;
            
            // Monitor the message
            let result = monitor.monitor_message(&parsed).await?;
            
            // Log the MCP message for audit (PII redaction applied when pii_detector is enabled)
            let action_json = serde_json::json!({
                "type": "mcp_message",
                "direction": format!("{:?}", direction),
                "method": parsed.method.as_ref().map(|m| format!("{:?}", m)),
                "message_type": format!("{:?}", parsed.message_type),
            });
            let verdict_json = serde_json::json!({
                "allowed": result.allowed,
                "reason": result.reason.clone(),
                "should_block": result.should_block,
                "metadata": result.metadata.clone(),
            });
            let metadata_json = serde_json::json!({
                "message": message,
                "timestamp": parsed.timestamp.to_rfc3339(),
            });
            self.log_event("mcp_message_monitored", &action_json, &verdict_json, &metadata_json).await?;
            
            Ok(result)
        } else {
            Err(crate::GuardianError::InternalError("MCP monitoring not enabled".to_string()))
        }
    }

    pub fn get_mcp_config(&self) -> Option<&crate::MCPMonitorConfig> {
        self.mcp_monitor.as_ref().map(|m| m.get_config())
    }
}


//! Integration tests for Guardian Agent

use guardian::{GuardianAgent, GuardianConfig, LogQuery, SortOrder, Tenant, RetentionPolicy, PIIDetectorConfig, AccessControlConfig};
use std::collections::HashMap;
use chrono::Utc;
use tokio;
use tempfile::TempDir;

#[tokio::test]
async fn test_full_validation_workflow() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let config = GuardianConfig {
        policies: vec!["allow_all".to_string()],
        log_path: log_path.clone(),
        ..Default::default()
    };

    let agent = GuardianAgent::new(config).await.unwrap();

    // Test action validation
    let mut action = HashMap::new();
    action.insert("type".to_string(), serde_json::Value::String("test".to_string()));
    action.insert("resource".to_string(), serde_json::Value::String("/tmp/test.txt".to_string()));

    let result = agent.validate_action(&action, None, None).await.unwrap();
    
    // No OPA and no reachable reasoner: the fallback validator must DENY
    // (fail-closed), never allow by accident.
    assert!(!result.allowed, "without OPA/reasoner the verdict must be deny");
    assert!(!result.reason.is_empty(), "every verdict must carry a reason");
    assert!(!result.verdict_id.is_empty());
    assert!(!result.device_id.is_empty());
}

#[tokio::test]
async fn test_retention_integration() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let mut config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };
    config.retention.enabled = true;

    let agent = GuardianAgent::new(config).await.unwrap();

    // Process retention
    let stats = agent.process_retention().await;
    // Should succeed even with empty logs
    assert!(stats.is_ok());
}

#[tokio::test]
async fn test_pii_detection_integration() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let mut config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };
    config.pii.enabled = true;

    let agent = GuardianAgent::new(config).await.unwrap();

    // Test PII detection
    let mut data = serde_json::json!({
        "email": "test@example.com",
        "ssn": "123-45-6789"
    });

    let detections = agent.test_pii_detection(&mut data).await.unwrap();

    // PII is enabled: an email and an SSN in plain string fields must both
    // be detected.
    assert!(!detections.is_empty(), "PII must be detected when pii.enabled=true");
    let types: Vec<String> = detections.iter().map(|d| format!("{:?}", d.pii_type)).collect();
    assert!(
        types.iter().any(|t| t.contains("SSN")),
        "the SSN must be detected, got: {:?}",
        types
    );
    assert!(
        types.iter().any(|t| t.contains("Email")),
        "the email must be detected, got: {:?}",
        types
    );

    // And the payload itself must be redacted, not just inspected.
    let email = data.get("email").and_then(|v| v.as_str()).unwrap_or("");
    assert!(
        !email.contains('@'),
        "the email must be redacted in the payload, still readable: {:?}",
        email
    );
    let ssn = data.get("ssn").and_then(|v| v.as_str()).unwrap_or("");
    assert!(
        !ssn.contains("123-45-6789"),
        "the SSN must be redacted in the payload, still readable: {:?}",
        ssn
    );
}

#[tokio::test]
async fn test_rbac_integration() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let mut config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };
    config.rbac.enabled = true;

    let agent = GuardianAgent::new(config).await.unwrap();

    // RBAC is enabled and this user does not exist: permission must be
    // DENIED, not "some bool" - unknown users get nothing.
    let has_permission = agent.check_permission("test_user", guardian::Permission::ReadLogs).await;
    assert!(!has_permission, "an unknown user must be denied when rbac.enabled=true");

    // A user with the Viewer role gets exactly the Viewer permission set:
    // ReadLogsFiltered but not DeleteLogs.
    let viewer = guardian::rbac::User {
        user_id: "viewer".to_string(),
        roles: vec![guardian::rbac::Role::Viewer],
        permissions: Vec::new(),
        mfa_enabled: false,
        metadata: HashMap::new(),
    };
    agent.add_user(viewer).await.unwrap();
    assert!(
        agent.check_permission("viewer", guardian::Permission::ReadLogsFiltered).await,
        "the Viewer role must include ReadLogsFiltered"
    );
    assert!(
        !agent.check_permission("viewer", guardian::Permission::DeleteLogs).await,
        "the Viewer role must not include DeleteLogs"
    );
}

#[tokio::test]
async fn test_compliance_reporting() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };

    let agent = GuardianAgent::new(config).await.unwrap();

    // Generate compliance report
    use guardian::ComplianceFramework;
    use chrono::Utc;
    
    let period = guardian::ComplianceDateRange {
        start: Utc::now() - chrono::Duration::days(30),
        end: Utc::now(),
    };

    let report = agent.generate_compliance_report(ComplianceFramework::SOC2Type2, period).await;
    assert!(report.is_ok());
}

#[tokio::test]
async fn test_forensic_query() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };

    let agent = GuardianAgent::new(config).await.unwrap();

    let query = LogQuery {
        filters: vec![],
        date_range: None,
        sort: SortOrder::Ascending,
        limit: Some(10),
        offset: None,
    };

    let result = agent.query_logs(&query).await;

    // The forensic engine exists but has no implementation yet: a query
    // must succeed honestly with an empty result set, never fabricated
    // entries and never an opaque error.
    let query_result = result.expect("querying must be callable");
    assert!(
        query_result.entries.is_empty(),
        "a fresh agent has no log entries to query"
    );
    assert_eq!(query_result.total, 0);
}

#[tokio::test]
async fn test_mcp_monitoring_integration() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let mut config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };
    config.mcp.enabled = true;
    config.mcp.monitor_tool_calls = true;
    config.mcp.validate_tool_calls = true;

    let agent = GuardianAgent::new(config).await.unwrap();

    // Test MCP message monitoring
    let mcp_message = r#"{
        "jsonrpc": "2.0",
        "id": "1",
        "method": "tools/call",
        "params": {
            "name": "file_write",
            "arguments": {
                "path": "/tmp/test.txt",
                "content": "hello"
            }
        }
    }"#;

    let result = agent.monitor_mcp_message(mcp_message, guardian::MCPDirection::ClientToServer).await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn test_encryption_roundtrip() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let mut config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };
    config.encryption.enabled = true;
    // Explicit writable key source: the default (/var/lib/guardian/keys)
    // is not writable in a test environment - and since this session, an
    // explicitly enabled encryption that cannot initialize is a fatal
    // error rather than a silent downgrade to plaintext.
    config.encryption.key_source = guardian::encryption::KeySource::Local {
        path: temp_dir.path().join("keys/encryption_key"),
    };

    let agent = GuardianAgent::new(config).await.unwrap();

    // Run a validation so a signed-then-encrypted audit entry is written.
    let mut action = HashMap::new();
    action.insert(
        "type".to_string(),
        serde_json::Value::String("file_write".to_string()),
    );
    action.insert(
        "resource".to_string(),
        serde_json::Value::String("/tmp/encrypt-me.txt".to_string()),
    );
    let _ = agent.validate_action(&action, None, None).await.unwrap();

    // The log file must exist and must NOT contain the action in
    // plaintext: encryption-at-rest means the line is opaque ciphertext.
    let contents = std::fs::read_to_string(&log_path)
        .expect("the audit log line must have been written");
    assert!(!contents.is_empty());
    assert!(
        !contents.contains("/tmp/encrypt-me.txt"),
        "the action resource must not be recoverable from the encrypted log: {:?}",
        contents
    );
    assert!(
        !contents.contains("file_write"),
        "the event payload must be encrypted at rest: {:?}",
        contents
    );
}

#[tokio::test]
async fn test_multi_tenant_isolation() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };

    let agent = GuardianAgent::new(config).await.unwrap();

    // Test tenant isolation: create tenants via Tenant struct
    let tenant1 = Tenant {
        tenant_id: "tenant1".to_string(),
        tenant_name: "Tenant 1".to_string(),
        encryption_key_id: "key-1".to_string(),
        retention_policy: RetentionPolicy::default(),
        access_control: AccessControlConfig::default(),
        pii_config: PIIDetectorConfig::default(),
        created_at: Utc::now(),
        metadata: HashMap::new(),
    };
    let tenant2 = Tenant {
        tenant_id: "tenant2".to_string(),
        tenant_name: "Tenant 2".to_string(),
        encryption_key_id: "key-2".to_string(),
        retention_policy: RetentionPolicy::default(),
        access_control: AccessControlConfig::default(),
        pii_config: PIIDetectorConfig::default(),
        created_at: Utc::now(),
        metadata: HashMap::new(),
    };

    let result1 = agent.create_tenant(tenant1).await;
    let result2 = agent.create_tenant(tenant2).await;

    assert!(result1.is_ok());
    assert!(result2.is_ok());

    let tenants = agent.list_tenants().await;
    // A fresh agent: exactly the two tenants just created, with distinct ids.
    // (Note: tenant *definitions* are real; request-scoped isolation is not
    // yet enforced - see the Features section.)
    assert_eq!(tenants.len(), 2, "a fresh agent must list exactly the two created tenants");
    let ids: Vec<&str> = tenants.iter().map(|t| t.tenant_id.as_str()).collect();
    assert!(ids.contains(&"tenant1"));
    assert!(ids.contains(&"tenant2"));
    assert_ne!(
        tenants.iter().find(|t| t.tenant_id == "tenant1").unwrap().encryption_key_id,
        tenants.iter().find(|t| t.tenant_id == "tenant2").unwrap().encryption_key_id,
        "tenant definitions must keep distinct key ids"
    );
}

#[tokio::test]
async fn test_policy_hot_reload() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    let policy_dir = temp_dir.path().join("policies");
    std::fs::create_dir_all(&policy_dir).unwrap();
    
    let policy_path = policy_dir.join("test.rego");
    std::fs::write(&policy_path, "package guardian\ndefault allow = false\n").unwrap();
    
    let config = GuardianConfig {
        policies: vec![],
        policy_paths: vec![policy_path.clone()],
        log_path: log_path.clone(),
        ..Default::default()
    };

    let agent = GuardianAgent::new(config).await.unwrap();

    // Test hot reload
    let result = agent.reload_policies().await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn test_retention_policy_execution() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let mut config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };
    config.retention.enabled = true;
    config.retention.default_policy.retention_days = 7;
    config.retention.default_policy.deletion_enabled = true;

    let agent = GuardianAgent::new(config).await.unwrap();

    // Process retention
    let stats = agent.process_retention().await;
    assert!(stats.is_ok());
}

#[tokio::test]
async fn test_pii_detection_and_redaction() {
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let mut config = GuardianConfig {
        policies: vec![],
        log_path: log_path.clone(),
        ..Default::default()
    };
    config.pii.enabled = true;

    let agent = GuardianAgent::new(config).await.unwrap();

    // Test PII detection
    let mut data = serde_json::json!({
        "email": "test@example.com",
        "ssn": "123-45-6789",
        "credit_card": "4532-1234-5678-9010",
        "phone": "555-123-4567"
    });

    let detections = agent.test_pii_detection(&mut data).await.unwrap();
    assert!(!detections.is_empty());
    
    // The email must be redacted in the payload itself (hash by default).
    let email = data.get("email").and_then(|v| v.as_str()).unwrap_or("");
    assert!(
        !email.contains('@'),
        "the email must be redacted, still readable: {:?}",
        email
    );
}


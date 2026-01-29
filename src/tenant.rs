//! Multi-tenancy isolation support

use crate::GuardianResult;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use crate::retention::RetentionPolicy;
use crate::pii::PIIDetectorConfig;
use crate::rbac::AccessControlConfig;

/// Tenant definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tenant {
    /// Tenant ID
    pub tenant_id: String,
    /// Tenant name
    pub tenant_name: String,
    /// Encryption key ID (reference to encryption key)
    pub encryption_key_id: String,
    /// Tenant-specific retention policy
    pub retention_policy: RetentionPolicy,
    /// Tenant-specific access control
    pub access_control: AccessControlConfig,
    /// Tenant-specific PII configuration
    pub pii_config: PIIDetectorConfig,
    /// Creation timestamp
    pub created_at: DateTime<Utc>,
    /// Tenant metadata
    pub metadata: HashMap<String, String>,
}

/// Tenant manager
pub struct TenantManager {
    tenants: std::sync::Arc<tokio::sync::RwLock<HashMap<String, Tenant>>>,
    default_tenant: Option<String>,
}

impl TenantManager {
    /// Create a new tenant manager
    pub fn new() -> Self {
        Self {
            tenants: std::sync::Arc::new(tokio::sync::RwLock::new(HashMap::new())),
            default_tenant: None,
        }
    }

    /// Create a new tenant
    pub async fn create_tenant(&self, tenant: Tenant) -> GuardianResult<()> {
        let mut tenants = self.tenants.write().await;
        tenants.insert(tenant.tenant_id.clone(), tenant);
        Ok(())
    }

    /// Get tenant by ID
    pub async fn get_tenant(&self, tenant_id: &str) -> Option<Tenant> {
        let tenants = self.tenants.read().await;
        tenants.get(tenant_id).cloned()
    }

    /// Update tenant
    pub async fn update_tenant(&self, tenant: Tenant) -> GuardianResult<()> {
        let mut tenants = self.tenants.write().await;
        tenants.insert(tenant.tenant_id.clone(), tenant);
        Ok(())
    }

    /// Delete tenant
    pub async fn delete_tenant(&self, tenant_id: &str) -> GuardianResult<()> {
        let mut tenants = self.tenants.write().await;
        tenants.remove(tenant_id);
        Ok(())
    }

    /// List all tenants
    pub async fn list_tenants(&self) -> Vec<Tenant> {
        let tenants = self.tenants.read().await;
        tenants.values().cloned().collect()
    }

    /// Set default tenant
    pub fn set_default_tenant(&mut self, tenant_id: Option<String>) {
        self.default_tenant = tenant_id;
    }

    /// Get default tenant
    pub fn get_default_tenant(&self) -> Option<String> {
        self.default_tenant.clone()
    }
}

impl Default for TenantManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Tenant context for operations
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantContext {
    pub tenant_id: String,
    pub user_id: Option<String>,
}


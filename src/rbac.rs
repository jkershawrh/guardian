//! Role-based access control for log access

use crate::GuardianResult;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use chrono::{DateTime, Utc};

/// User roles
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    /// Full access (read, write, delete)
    Admin,
    /// Read-only access to logs
    Auditor,
    /// Read access, export reports
    Compliance,
    /// Read access, no export
    Operator,
    /// Read access, filtered logs only
    Viewer,
}

/// Permissions
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Permission {
    /// Read logs
    ReadLogs,
    /// Read logs with PII redaction
    ReadLogsFiltered,
    /// Write logs
    WriteLogs,
    /// Delete logs
    DeleteLogs,
    /// Export logs
    ExportLogs,
    /// Manage policies
    ManagePolicies,
    /// Manage retention
    ManageRetention,
    /// Manage encryption
    ManageEncryption,
    /// Manage RBAC
    ManageRBAC,
}

/// User definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    /// User ID
    pub user_id: String,
    /// User roles
    pub roles: Vec<Role>,
    /// Explicit permissions (in addition to role permissions)
    pub permissions: Vec<Permission>,
    /// Whether MFA is enabled
    pub mfa_enabled: bool,
    /// User metadata
    pub metadata: HashMap<String, String>,
}

/// Access control configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessControlConfig {
    /// Users
    pub users: HashMap<String, User>,
    /// Role to permissions mapping
    pub role_permissions: HashMap<Role, Vec<Permission>>,
    /// Whether to audit access
    pub audit_access: bool,
    /// Whether RBAC is enabled
    pub enabled: bool,
}

impl Default for AccessControlConfig {
    fn default() -> Self {
        let mut role_permissions = HashMap::new();
        
        role_permissions.insert(Role::Admin, vec![
            Permission::ReadLogs,
            Permission::ReadLogsFiltered,
            Permission::WriteLogs,
            Permission::DeleteLogs,
            Permission::ExportLogs,
            Permission::ManagePolicies,
            Permission::ManageRetention,
            Permission::ManageEncryption,
            Permission::ManageRBAC,
        ]);

        role_permissions.insert(Role::Auditor, vec![
            Permission::ReadLogs,
            Permission::ReadLogsFiltered,
            Permission::ExportLogs,
        ]);

        role_permissions.insert(Role::Compliance, vec![
            Permission::ReadLogsFiltered,
            Permission::ExportLogs,
        ]);

        role_permissions.insert(Role::Operator, vec![
            Permission::ReadLogsFiltered,
        ]);

        role_permissions.insert(Role::Viewer, vec![
            Permission::ReadLogsFiltered,
        ]);

        Self {
            users: HashMap::new(),
            role_permissions,
            audit_access: true,
            enabled: false,
        }
    }
}

/// Access control manager
pub struct AccessControl {
    config: std::sync::Arc<tokio::sync::RwLock<AccessControlConfig>>,
    access_log: Vec<AccessLogEntry>,
    /// Where the users map persists across restarts (state_dir). Runtime
    /// user CRUD previously vanished on restart; config remains the source
    /// of truth for the first boot, after which persisted users win.
    users_state_path: Option<std::path::PathBuf>,
}

impl AccessControl {
    /// Create a new access control manager. When `state_dir` is provided,
    /// previously persisted users are loaded (overriding same-id config
    /// users) and every user mutation is persisted.
    pub fn new(config: AccessControlConfig, state_dir: Option<std::path::PathBuf>) -> Self {
        let users_state_path = state_dir.map(|dir| dir.join("rbac_users.json"));
        let mut config = config;
        if let Some(users) = users_state_path
            .as_ref()
            .and_then(|path| crate::state_store::load_json::<HashMap<String, User>>(path))
        {
            for (id, user) in users {
                config.users.insert(id, user);
            }
        }
        Self {
            config: std::sync::Arc::new(tokio::sync::RwLock::new(config)),
            access_log: Vec::new(),
            users_state_path,
        }
    }

    /// Best-effort persistence of the users map; failures are logged and
    /// never block the in-memory mutation.
    async fn persist_users(&self) {
        if let Some(ref path) = self.users_state_path {
            let config = self.config.read().await;
            if let Err(e) = crate::state_store::save_json(path, &config.users) {
                tracing::warn!("rbac: cannot persist users to {}: {}", path.display(), e);
            }
        }
    }

    /// Check if user has permission
    pub async fn has_permission(&self, user_id: &str, permission: Permission) -> bool {
        let config = self.config.read().await;
        
        if !config.enabled {
            return true; // RBAC disabled, allow all
        }

        if let Some(user) = config.users.get(user_id) {
            // Check explicit permissions
            if user.permissions.contains(&permission) {
                return true;
            }

            // Check role permissions
            for role in &user.roles {
                if let Some(perms) = config.role_permissions.get(role) {
                    if perms.contains(&permission) {
                        return true;
                    }
                }
            }
        }

        false
    }

    /// Get user by ID
    pub async fn get_user(&self, user_id: &str) -> Option<User> {
        let config = self.config.read().await;
        config.users.get(user_id).cloned()
    }

    /// List all users
    pub async fn list_users(&self) -> Vec<User> {
        let config = self.config.read().await;
        config.users.values().cloned().collect()
    }

    /// Add user
    pub async fn add_user(&self, user: User) -> GuardianResult<()> {
        let mut config = self.config.write().await;
        config.users.insert(user.user_id.clone(), user);
        drop(config);
        self.persist_users().await;
        Ok(())
    }

    /// Remove user
    pub async fn remove_user(&self, user_id: &str) -> GuardianResult<()> {
        let mut config = self.config.write().await;
        config.users.remove(user_id);
        drop(config);
        self.persist_users().await;
        Ok(())
    }

    /// Update user
    pub async fn update_user(&self, user: User) -> GuardianResult<()> {
        let mut config = self.config.write().await;
        config.users.insert(user.user_id.clone(), user);
        drop(config);
        self.persist_users().await;
        Ok(())
    }

    /// Log access attempt
    pub async fn log_access(&mut self, user_id: &str, permission: Permission, allowed: bool) {
        let config = self.config.read().await;
        
        if config.audit_access {
            self.access_log.push(AccessLogEntry {
                timestamp: Utc::now(),
                user_id: user_id.to_string(),
                permission: format!("{:?}", permission),
                allowed,
            });
        }
    }

    /// Get access log
    pub fn get_access_log(&self) -> &[AccessLogEntry] {
        &self.access_log
    }

    /// Check if user should see filtered logs (PII redacted)
    pub async fn should_filter_pii(&self, user_id: &str) -> bool {
        let config = self.config.read().await;
        
        if let Some(user) = config.users.get(user_id) {
            // Admin and Auditor can see unfiltered logs
            !user.roles.contains(&Role::Admin) && !user.roles.contains(&Role::Auditor)
        } else {
            true // Default to filtered
        }
    }
}

/// Access log entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessLogEntry {
    pub timestamp: DateTime<Utc>,
    pub user_id: String,
    pub permission: String,
    pub allowed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_rbac_permission_check() {
        let mut config = AccessControlConfig::default();
        config.enabled = true;
        
        let user = User {
            user_id: "test_user".to_string(),
            roles: vec![Role::Admin],
            permissions: Vec::new(),
            mfa_enabled: false,
            metadata: HashMap::new(),
        };
        config.users.insert("test_user".to_string(), user);

        let rbac = AccessControl::new(config, None);
        
        assert!(rbac.has_permission("test_user", Permission::ReadLogs).await);
        assert!(rbac.has_permission("test_user", Permission::DeleteLogs).await);
    }

    #[tokio::test]
    async fn test_rbac_viewer_permissions() {
        let mut config = AccessControlConfig::default();
        config.enabled = true;
        
        let user = User {
            user_id: "viewer".to_string(),
            roles: vec![Role::Viewer],
            permissions: Vec::new(),
            mfa_enabled: false,
            metadata: HashMap::new(),
        };
        config.users.insert("viewer".to_string(), user);

        let rbac = AccessControl::new(config, None);
        
        assert!(rbac.has_permission("viewer", Permission::ReadLogsFiltered).await);
        assert!(!rbac.has_permission("viewer", Permission::DeleteLogs).await);
    }

    /// Users added at runtime must survive a restart; previously runtime
    /// user CRUD vanished (config was the only durable source).
    #[tokio::test]
    async fn test_rbac_users_survive_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        let state = dir.path().join("state");
        let mut config = AccessControlConfig::default();
        config.enabled = true;

        {
            let rbac = AccessControl::new(config.clone(), Some(state.clone()));
            rbac.add_user(User {
                user_id: "runtime-user".to_string(),
                roles: vec![Role::Admin],
                permissions: Vec::new(),
                mfa_enabled: false,
                metadata: HashMap::new(),
            })
            .await
            .unwrap();
        }

        let restarted = AccessControl::new(config, Some(state));
        assert!(
            restarted.has_permission("runtime-user", Permission::ManageRBAC).await,
            "runtime-added user must survive restart with its role"
        );

        // removal persists too
        restarted.remove_user("runtime-user").await.unwrap();
        let after = AccessControl::new(
            AccessControlConfig::default(),
            Some(dir.path().join("state")),
        );
        let users = after.list_users().await;
        assert!(!users.iter().any(|u| u.user_id == "runtime-user"));
    }
}


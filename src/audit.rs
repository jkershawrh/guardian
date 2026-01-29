//! Audit logging for admin and privileged operations

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

/// Single audit entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp: DateTime<Utc>,
    pub actor_id: String,
    pub operation: String,
    pub target_type: String,
    pub target_id: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

/// Filter for querying audit log
#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub actor_id: Option<String>,
    pub operation: Option<String>,
    pub target_type: Option<String>,
    pub since: Option<DateTime<Utc>>,
    pub limit: Option<usize>,
}

/// In-memory audit log (ring buffer by max_entries)
pub struct AuditLog {
    entries: RwLock<Vec<AuditEntry>>,
    max_entries: usize,
}

impl AuditLog {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: RwLock::new(Vec::new()),
            max_entries: max_entries.max(1),
        }
    }

    /// Record an audit event
    pub async fn record(
        &self,
        actor_id: &str,
        operation: &str,
        target_type: &str,
        target_id: &str,
        success: bool,
        details: Option<serde_json::Value>,
    ) {
        let entry = AuditEntry {
            timestamp: Utc::now(),
            actor_id: actor_id.to_string(),
            operation: operation.to_string(),
            target_type: target_type.to_string(),
            target_id: target_id.to_string(),
            success,
            details,
        };
        let mut entries = self.entries.write().await;
        entries.push(entry);
        let n = entries.len();
        if n > self.max_entries {
            entries.drain(0..(n - self.max_entries));
        }
    }

    /// List entries matching filter (newest first)
    pub async fn list(&self, filter: &AuditFilter) -> Vec<AuditEntry> {
        let entries = self.entries.read().await;
        let mut out: Vec<AuditEntry> = entries
            .iter()
            .rev()
            .filter(|e| {
                if let Some(ref a) = filter.actor_id {
                    if e.actor_id != *a {
                        return false;
                    }
                }
                if let Some(ref op) = filter.operation {
                    if e.operation != *op {
                        return false;
                    }
                }
                if let Some(ref tt) = filter.target_type {
                    if e.target_type != *tt {
                        return false;
                    }
                }
                if let Some(since) = filter.since {
                    if e.timestamp < since {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();
        if let Some(limit) = filter.limit {
            out.truncate(limit);
        }
        out
    }
}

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

/// In-memory audit log (ring buffer by max_entries), optionally persisted as
/// an append-only JSONL journal so the admin audit trail survives restarts.
pub struct AuditLog {
    entries: RwLock<Vec<AuditEntry>>,
    max_entries: usize,
    /// Append-only journal path (state_dir); each record is appended and the
    /// ring is rebuilt from its tail on startup.
    journal: Option<std::path::PathBuf>,
}

impl AuditLog {
    pub fn new(max_entries: usize, state_dir: Option<std::path::PathBuf>) -> Self {
        let journal = state_dir.map(|dir| dir.join("admin_audit.jsonl"));
        let mut entries: Vec<AuditEntry> = journal
            .as_ref()
            .map(|path| crate::state_store::load_jsonl_tail(path, max_entries.max(1)))
            .unwrap_or_default();
        if entries.len() > max_entries.max(1) {
            entries.drain(0..entries.len() - max_entries.max(1));
        }
        Self {
            entries: RwLock::new(entries),
            max_entries: max_entries.max(1),
            journal,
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
        // Best-effort journal append before the ring insert: a persistence
        // failure is logged, never blocks the audit record itself.
        if let Some(ref journal) = self.journal {
            if let Err(e) = crate::state_store::append_jsonl(journal, &entry) {
                tracing::warn!("audit: cannot append journal {}: {}", journal.display(), e);
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The admin audit trail must survive a restart via the JSONL journal;
    /// previously the ring buffer was wiped on every restart.
    #[tokio::test]
    async fn test_audit_journal_survives_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        let state = dir.path().join("state");

        {
            let log = super::AuditLog::new(1000, Some(state.clone()));
            log.record(
                "alice",
                "user.create",
                "user",
                "bob",
                true,
                None,
            )
            .await;
            log.record(
                "carol",
                "rbac_denied",
                "permission",
                "/rbac/users",
                false,
                None,
            )
            .await;
        }

        // "restart": a fresh log replays the journal tail
        let restarted = super::AuditLog::new(1000, Some(state));
        let entries = restarted.list(&AuditFilter::default()).await;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].operation, "rbac_denied");
        assert_eq!(entries[0].actor_id, "carol");
        assert_eq!(entries[1].operation, "user.create");
    }

    /// The ring-size cap still applies when replaying a longer journal.
    #[tokio::test]
    async fn test_audit_journal_respects_ring_cap() {
        let dir = tempfile::TempDir::new().unwrap();
        let state = dir.path().join("state");
        {
            let log = super::AuditLog::new(1000, Some(state.clone()));
            for i in 0..10 {
                log.record("actor", &format!("op-{}", i), "t", "id", true, None).await;
            }
        }
        let restarted = super::AuditLog::new(3, Some(state));
        let entries = restarted.list(&AuditFilter::default()).await;
        assert_eq!(entries.len(), 3, "only the last max_entries survive the ring");
        assert_eq!(entries[0].operation, "op-9");
    }

    #[tokio::test]
    async fn test_audit_without_state_dir_stays_volatile() {
        let log = super::AuditLog::new(10, None);
        log.record("a", "op", "t", "id", true, None).await;
        assert_eq!(log.list(&AuditFilter::default()).await.len(), 1);
    }
}

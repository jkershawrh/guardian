//! Small durable-state helper: atomic JSON persistence for components whose
//! state must survive restarts (legal holds, MFA secrets, the audit ring,
//! RBAC users).
//!
//! Design rules:
//! - Writes are atomic: serialize to a temp file in the same directory,
//!   fsync, then rename over the target. A crash mid-write can never
//!   truncate a previous good state.
//! - State files are owner-only (0600 on unix) because they carry TOTP
//!   secrets.
//! - Reads are fail-open-with-warning: a missing file means "no prior
//!   state"; a corrupt file logs a warning and is treated as absent so a
//!   damaged state file can never prevent the server from starting.

use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

/// Atomically persist `value` as JSON at `path` (chmod 0600 on unix).
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Keep the temp file in the same directory so the rename is atomic on
    // every filesystem; the pid+counter suffix keeps concurrent writers apart.
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "state.json".to_string());
    let temp = path
        .parent()
        .unwrap_or(Path::new("."))
        .join(format!(
            ".{}.tmp-{}-{}",
            file_name,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
    let data = serde_json::to_vec_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
        }
        file.write_all(&data)?;
        file.sync_all()?;
    }
    std::fs::rename(&temp, path)
}

/// Load JSON state from `path`. Returns `None` when the file is missing or
/// corrupt (a corruption warning is logged; startup never fails on state).
pub fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!("state: cannot read {}: {}", path.display(), e);
            return None;
        }
    };
    match serde_json::from_slice(&data) {
        Ok(value) => Some(value),
        Err(e) => {
            tracing::warn!(
                "state: corrupt state file {} ({}); starting without it",
                path.display(),
                e
            );
            None
        }
    }
}

/// Append one JSON line to a journal file (used by the audit log).
pub fn append_jsonl<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut line = serde_json::to_vec(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    line.push(b'\n');
    let exists = path.exists();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    if !exists {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    file.write_all(&line)
}

/// Read the last `max` entries of a JSONL journal (oldest-first order).
pub fn load_jsonl_tail<T: DeserializeOwned>(path: &Path, max: usize) -> Vec<T> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(_) => return Vec::new(),
    };
    let mut entries: Vec<T> = Vec::new();
    for line in data.split(|b| *b == b'\n') {
        if line.is_empty() {
            continue;
        }
        match serde_json::from_slice(line) {
            Ok(entry) => entries.push(entry),
            Err(e) => {
                tracing::warn!("state: skipping corrupt journal line in {}: {}", path.display(), e);
            }
        }
    }
    if entries.len() > max {
        entries.drain(0..entries.len() - max);
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Sample {
        name: String,
        values: Vec<u32>,
    }

    #[test]
    fn test_save_load_roundtrip() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("state/sample.json");
        let sample = Sample {
            name: "holds".to_string(),
            values: vec![1, 2, 3],
        };
        save_json(&path, &sample).unwrap();
        let loaded: Option<Sample> = load_json(&path);
        assert_eq!(loaded, Some(sample));
    }

    #[test]
    fn test_load_missing_file_is_none() {
        let dir = tempfile::TempDir::new().unwrap();
        let loaded: Option<Sample> = load_json(&dir.path().join("nope.json"));
        assert!(loaded.is_none());
    }

    #[test]
    fn test_load_corrupt_file_is_none() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("state/corrupt.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        let loaded: Option<Sample> = load_json(&path);
        assert!(loaded.is_none());
    }

    #[test]
    fn test_jsonl_append_and_tail() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("state/journal.jsonl");
        for i in 0..5u32 {
            append_jsonl(&path, &Sample {
                name: format!("entry-{}", i),
                values: vec![i],
            })
            .unwrap();
        }
        let tail: Vec<Sample> = load_jsonl_tail(&path, 3);
        assert_eq!(tail.len(), 3);
        assert_eq!(tail[0].name, "entry-2");
        assert_eq!(tail[2].name, "entry-4");
    }
}

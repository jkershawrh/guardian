//! Config contract tests.
//!
//! The shipped `guardian.yaml` must deserialize into `GuardianConfig`.
//! Before this test existed, the shipped config used keys that did not
//! match the serde schema (`cache.enable`, `enable_rate_limiting`,
//! `logging.log_path`, a null `policy_paths`, a missing required
//! `rate_limiting`, and an incomplete `retention` block), and the binary
//! silently fell back to built-in defaults on parse failure — quietly
//! disabling every configured compliance feature.

use guardian::GuardianConfig;
use std::path::PathBuf;

#[test]
fn shipped_guardian_yaml_parses_against_schema() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("guardian.yaml");
    let config = GuardianConfig::from_file(&path)
        .expect("shipped guardian.yaml must deserialize into GuardianConfig");

    // Spot-check a few values from the shipped file so a schema/key drift
    // that *parses* but silently changes meaning is also caught.
    assert_eq!(
        config.log_path,
        PathBuf::from("/var/lib/guardian/log.jsonl"),
        "top-level log_path must parse"
    );
    assert!(config.cache.enabled, "cache.enabled must parse (was cache.enable)");
    assert!(!config.rate_limiting.enabled, "rate_limiting.enabled must parse");
    assert_eq!(config.rate_limiting.default_capacity, 100);
    assert!(!config.retention.enabled);
    assert!(config.mcp.enabled);
    assert!(!config.auth.enabled);
    assert!(config.reasoner.base_url.contains("localhost:11434"));
}

#[test]
fn malformed_config_is_reported_as_an_error() {
    // The library must surface parse failures; the binary must fail fast
    // on them (see main.rs) instead of silently running with defaults.
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("bad.yaml");
    std::fs::write(&path, "log_path: 123\npolicies: not-a-list\n").unwrap();
    let result = GuardianConfig::from_file(&path);
    assert!(
        result.is_err(),
        "a config that violates the schema must not deserialize"
    );
}

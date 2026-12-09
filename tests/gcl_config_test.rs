//! Verifies the GCL deploy config parses against the current Guardian
//! schema. Run from the guardian repo against the file copied to
//! GCL_GUARDIAN_YAML env; intended for manual verification, not CI:
//!
//!   GCL_GUARDIAN_YAML=/path/to/gcl/deploy/guardian/guardian.yaml \
//!     cargo test --test gcl_config_test -- --nocapture --ignored

use guardian::GuardianConfig;
use std::path::PathBuf;

#[test]
#[ignore = "set GCL_GUARDIAN_YAML to run against the GCL deployment config"]
fn gcl_guardian_yaml_parses() {
    let path = PathBuf::from(
        std::env::var("GCL_GUARDIAN_YAML")
            .expect("GCL_GUARDIAN_YAML must point at the GCL deploy/guardian/guardian.yaml"),
    );
    let config = GuardianConfig::from_file(&path)
        .expect("the GCL guardian.yaml must deserialize into GuardianConfig");
    assert_eq!(config.log_path, PathBuf::from("/var/lib/guardian/log.jsonl"));
    assert_eq!(
        config.policy_paths,
        vec![PathBuf::from("/app/policies/honesty-boundary.rego")]
    );
    assert!(!config.auth.enabled, "GCL's loopback sidecar explicitly opts out");
    assert!(config.mcp.enabled);
    assert!(config.mcp.block_unauthorized_tools);
    assert!(config.policies.is_empty(), "the honesty boundary is pure rego");
}

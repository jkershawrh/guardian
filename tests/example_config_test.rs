//! The example manifests embed Guardian configs inside ConfigMaps. Since
//! the server fails fast on schema violations (0.2.1+), a drifted example
//! is a pod that cannot start - so the examples are pinned to the schema
//! the same way the shipped guardian.yaml is.

use guardian::GuardianConfig;
use std::path::PathBuf;

/// Extract the `guardian.yaml: |` block from a k8s manifest: everything
/// indented deeper than the block scalar marker, dedented by four spaces,
/// until the first non-empty line that is not part of the block.
fn extract_embedded_config(manifest: &PathBuf) -> String {
    let content = std::fs::read_to_string(manifest).expect("manifest must be readable");
    let mut in_block = false;
    let mut out: Vec<String> = Vec::new();
    for line in content.lines() {
        if !in_block {
            if line.trim_end().ends_with("guardian.yaml: |") {
                in_block = true;
            }
            continue;
        }
        if line.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        if !line.starts_with("    ") {
            break; // first non-indented line ends the block
        }
        out.push(line[4..].to_string());
    }
    assert!(
        !out.is_empty(),
        "no guardian.yaml block found in {}",
        manifest.display()
    );
    out.join("\n")
}

fn parse_embedded_config(example: &str, assertions: impl Fn(&GuardianConfig)) {
    let manifest =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples").join(example);
    let config_text = extract_embedded_config(&manifest);

    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("guardian.yaml");
    std::fs::write(&path, config_text).unwrap();

    let config = GuardianConfig::from_file(&path)
        .unwrap_or_else(|e| panic!("{example} must embed a schema-valid config: {e}"));
    assertions(&config);
}

#[test]
fn test_example_kubernetes_sidecar_config_parses() {
    parse_embedded_config("kubernetes-sidecar.yaml", |config| {
        assert!(config.auth.enabled, "the k8s example demonstrates the authenticated posture");
        assert_eq!(
            config.auth.api_keys.values().collect::<Vec<_>>(),
            vec!["admin".to_string()].iter().collect::<Vec<_>>(),
            "its API key maps to the admin user"
        );
        assert!(
            config.rbac.users.contains_key("admin"),
            "the mapped user must exist under rbac.users to carry a role"
        );
        assert!(config.retention.enabled);
        assert!(config.encryption.enabled);
        assert_eq!(config.log_path, PathBuf::from("/var/lib/guardian/log.jsonl"));
    });
}

#[test]
fn test_example_mcp_sidecar_config_parses() {
    parse_embedded_config("mcp-sidecar.yaml", |config| {
        assert!(!config.auth.enabled, "the monitoring example explicitly opts out");
        assert!(config.mcp.enabled);
        assert!(config.mcp.block_unauthorized_tools);
        assert!(config.pii.enabled);
        assert!(!config.retention.enabled);
        assert!(config.encryption.enabled == false, "encryption omitted -> disabled default");
    });
}

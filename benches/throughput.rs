//! Throughput benchmark for Guardian Agent

use criterion::{criterion_group, criterion_main, Criterion};
use guardian::{GuardianAgent, GuardianConfig};
use std::collections::HashMap;
use std::path::PathBuf;
use tempfile::TempDir;

async fn validate_action_benchmark(
    agent: &GuardianAgent,
    action: &HashMap<String, serde_json::Value>,
) {
    let _ = agent.validate_action(action, None, None).await;
}

fn throughput_benchmark(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();

    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");

    let config = GuardianConfig {
        policies: vec!["allow_all".to_string()],
        log_path: log_path.clone(),
        ..Default::default()
    };

    let agent = rt.block_on(GuardianAgent::new(config)).unwrap();

    // validate_action takes &HashMap<String, Value> (the same parse the
    // HTTP /validate handler performs), not a raw serde_json::Value.
    let action = serde_json::from_value(serde_json::json!({
        "type": "file_write",
        "resource": "/tmp/test.txt"
    }))
    .unwrap();

    c.bench_function("validate_action_throughput", |b| {
        b.to_async(&rt).iter(|| {
            validate_action_benchmark(&agent, &action)
        });
    });
}

criterion_group!(benches, throughput_benchmark);
criterion_main!(benches);

//! Throughput benchmark for Guardian Agent

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use guardian::{GuardianAgent, GuardianConfig};
use serde_json::json;
use std::path::PathBuf;
use tempfile::TempDir;

async fn validate_action_benchmark(agent: &GuardianAgent, action: &serde_json::Value) {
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
    
    let action = json!({
        "type": "file_write",
        "resource": "/tmp/test.txt"
    });
    
    c.bench_function("validate_action_throughput", |b| {
        b.to_async(&rt).iter(|| {
            validate_action_benchmark(&agent, &action)
        });
    });
}

criterion_group!(benches, throughput_benchmark);
criterion_main!(benches);


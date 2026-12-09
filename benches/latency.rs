//! Latency benchmark for Guardian Agent

use criterion::{criterion_group, criterion_main, Criterion, BenchmarkId};
use guardian::{GuardianAgent, GuardianConfig};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use tempfile::TempDir;

async fn validate_action_latency(
    agent: &GuardianAgent,
    action: &HashMap<String, serde_json::Value>,
) {
    let _ = agent.validate_action(action, None, None).await;
}

fn latency_benchmark(c: &mut Criterion) {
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
    let actions_vec: Vec<(&str, HashMap<String, serde_json::Value>)> = vec![
        ("file_write", serde_json::from_value(json!({"type": "file_write", "resource": "/tmp/test.txt"})).unwrap()),
        ("file_read", serde_json::from_value(json!({"type": "file_read", "resource": "/tmp/test.txt"})).unwrap()),
        ("network_request", serde_json::from_value(json!({"type": "network_request", "url": "https://example.com"})).unwrap()),
    ];
    
    let mut group = c.benchmark_group("validate_action_latency");
    group.sample_size(1000);
    group.measurement_time(std::time::Duration::from_secs(10));
    
    for (name, action) in actions_vec {
        group.bench_with_input(
            BenchmarkId::from_parameter(name),
            &action,
            |b, action| {
                b.to_async(&rt).iter(|| {
                    validate_action_latency(&agent, action)
                });
            },
        );
    }
    group.finish();
}

criterion_group!(benches, latency_benchmark);
criterion_main!(benches);



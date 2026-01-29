//! Memory usage benchmark for Guardian Agent

use criterion::{criterion_group, criterion_main, Criterion};
use guardian::{GuardianAgent, GuardianConfig};
use std::path::PathBuf;
use tempfile::TempDir;

fn memory_benchmark(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    
    let temp_dir = TempDir::new().unwrap();
    let log_path = temp_dir.path().join("log.jsonl");
    
    let config = GuardianConfig {
        policies: vec!["allow_all".to_string()],
        log_path: log_path.clone(),
        ..Default::default()
    };
    
    c.bench_function("agent_memory_usage", |b| {
        b.iter(|| {
            rt.block_on(GuardianAgent::new(config.clone())).unwrap()
        });
    });
}

criterion_group!(benches, memory_benchmark);
criterion_main!(benches);


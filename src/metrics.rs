//! Metrics collection for Guardian Agent

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::collections::HashMap;
use std::time::Instant;

/// Metrics collector
pub struct MetricsCollector {
    validations_total: Arc<AtomicU64>,
    validations_allowed: Arc<AtomicU64>,
    validations_denied: Arc<AtomicU64>,
    cache_hits: Arc<AtomicU64>,
    cache_misses: Arc<AtomicU64>,
    errors_total: Arc<AtomicU64>,
    llm_reasoning_total: Arc<AtomicU64>,
    // Error counters by type
    error_by_type: Arc<tokio::sync::RwLock<HashMap<String, AtomicU64>>>,
    // Latency tracking (sum and count for average)
    // Using two AtomicU64 for high/low bits since AtomicU128 is unstable
    latency_sum_high: Arc<AtomicU64>,
    latency_sum_low: Arc<AtomicU64>,
    latency_count: Arc<AtomicU64>,
    // Latency buckets for histogram (in nanoseconds)
    latency_buckets: Arc<tokio::sync::RwLock<Vec<(u64, AtomicU64)>>>,
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsCollector {
    /// Create a new metrics collector
    pub fn new() -> Self {
        // Pre-defined latency buckets: 1ms, 5ms, 10ms, 50ms, 100ms, 500ms, 1s, 5s
        let buckets = vec![
            (1_000_000, AtomicU64::new(0)),      // 1ms
            (5_000_000, AtomicU64::new(0)),     // 5ms
            (10_000_000, AtomicU64::new(0)),    // 10ms
            (50_000_000, AtomicU64::new(0)),    // 50ms
            (100_000_000, AtomicU64::new(0)),   // 100ms
            (500_000_000, AtomicU64::new(0)),   // 500ms
            (1_000_000_000, AtomicU64::new(0)), // 1s
            (5_000_000_000, AtomicU64::new(0)), // 5s
        ];
        
        Self {
            validations_total: Arc::new(AtomicU64::new(0)),
            validations_allowed: Arc::new(AtomicU64::new(0)),
            validations_denied: Arc::new(AtomicU64::new(0)),
            cache_hits: Arc::new(AtomicU64::new(0)),
            cache_misses: Arc::new(AtomicU64::new(0)),
            errors_total: Arc::new(AtomicU64::new(0)),
            llm_reasoning_total: Arc::new(AtomicU64::new(0)),
            error_by_type: Arc::new(tokio::sync::RwLock::new(HashMap::new())),
            latency_sum_high: Arc::new(AtomicU64::new(0)),
            latency_sum_low: Arc::new(AtomicU64::new(0)),
            latency_count: Arc::new(AtomicU64::new(0)),
            latency_buckets: Arc::new(tokio::sync::RwLock::new(buckets)),
        }
    }

    /// Record a validation
    pub fn record_validation(&self, allowed: bool, from_cache: bool) {
        self.validations_total.fetch_add(1, Ordering::Relaxed);
        if allowed {
            self.validations_allowed.fetch_add(1, Ordering::Relaxed);
        } else {
            self.validations_denied.fetch_add(1, Ordering::Relaxed);
        }
        if from_cache {
            self.cache_hits.fetch_add(1, Ordering::Relaxed);
        } else {
            self.cache_misses.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Record an error
    pub fn record_error(&self) {
        self.errors_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Record an error by type
    pub async fn record_error_by_type(&self, error_type: &str) {
        self.errors_total.fetch_add(1, Ordering::Relaxed);
        let mut errors = self.error_by_type.write().await;
        let counter = errors
            .entry(error_type.to_string())
            .or_insert_with(|| AtomicU64::new(0));
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// Record latency (in nanoseconds)
    pub async fn record_latency(&self, latency_ns: u64) {
        self.latency_count.fetch_add(1, Ordering::Relaxed);
        
        // Add to sum (using two u64s to approximate u128)
        // For simplicity, we'll just use the low 64 bits
        self.latency_sum_low.fetch_add(latency_ns, Ordering::Relaxed);
        // If overflow, increment high bits (simplified - in production, use proper 128-bit arithmetic)
        if latency_ns > u64::MAX - self.latency_sum_low.load(Ordering::Relaxed) {
            self.latency_sum_high.fetch_add(1, Ordering::Relaxed);
        }
        
        // Update histogram buckets
        let buckets = self.latency_buckets.read().await;
        for (threshold, counter) in buckets.iter() {
            if latency_ns <= *threshold {
                counter.fetch_add(1, Ordering::Relaxed);
                break;
            }
        }
    }

    /// Record latency from Instant
    pub async fn record_latency_from_instant(&self, start: Instant) {
        let latency_ns = start.elapsed().as_nanos() as u64;
        self.record_latency(latency_ns).await;
    }

    /// Record LLM reasoning
    pub fn record_llm_reasoning(&self) {
        self.llm_reasoning_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Get metrics snapshot
    pub async fn get_metrics(&self) -> MetricsSnapshot {
        let count = self.latency_count.load(Ordering::Relaxed);
        let sum_low = self.latency_sum_low.load(Ordering::Relaxed);
        let avg_latency_ms = if count > 0 {
            (sum_low as f64 / count as f64) / 1_000_000.0
        } else {
            0.0
        };

        // Get error counts by type
        let errors = self.error_by_type.read().await;
        let error_by_type: HashMap<String, u64> = errors
            .iter()
            .map(|(k, v)| (k.clone(), v.load(Ordering::Relaxed)))
            .collect();

        // Get latency histogram
        let buckets = self.latency_buckets.read().await;
        let latency_histogram: Vec<(u64, u64)> = buckets
            .iter()
            .map(|(threshold, counter)| (*threshold, counter.load(Ordering::Relaxed)))
            .collect();

        MetricsSnapshot {
            validations_total: self.validations_total.load(Ordering::Relaxed),
            validations_allowed: self.validations_allowed.load(Ordering::Relaxed),
            validations_denied: self.validations_denied.load(Ordering::Relaxed),
            cache_hits: self.cache_hits.load(Ordering::Relaxed),
            cache_misses: self.cache_misses.load(Ordering::Relaxed),
            errors_total: self.errors_total.load(Ordering::Relaxed),
            llm_reasoning_total: self.llm_reasoning_total.load(Ordering::Relaxed),
            avg_latency_ms,
            latency_count: count,
            error_by_type,
            latency_histogram,
        }
    }
}

/// Metrics snapshot
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MetricsSnapshot {
    pub validations_total: u64,
    pub validations_allowed: u64,
    pub validations_denied: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub errors_total: u64,
    pub llm_reasoning_total: u64,
    pub avg_latency_ms: f64,
    pub latency_count: u64,
    pub error_by_type: HashMap<String, u64>,
    pub latency_histogram: Vec<(u64, u64)>,
}


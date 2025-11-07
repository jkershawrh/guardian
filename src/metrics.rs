//! Metrics collection for Guardian Agent

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Metrics collector
pub struct MetricsCollector {
    validations_total: Arc<AtomicU64>,
    validations_allowed: Arc<AtomicU64>,
    validations_denied: Arc<AtomicU64>,
    cache_hits: Arc<AtomicU64>,
    cache_misses: Arc<AtomicU64>,
    errors_total: Arc<AtomicU64>,
    llm_reasoning_total: Arc<AtomicU64>,
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsCollector {
    /// Create a new metrics collector
    pub fn new() -> Self {
        Self {
            validations_total: Arc::new(AtomicU64::new(0)),
            validations_allowed: Arc::new(AtomicU64::new(0)),
            validations_denied: Arc::new(AtomicU64::new(0)),
            cache_hits: Arc::new(AtomicU64::new(0)),
            cache_misses: Arc::new(AtomicU64::new(0)),
            errors_total: Arc::new(AtomicU64::new(0)),
            llm_reasoning_total: Arc::new(AtomicU64::new(0)),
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

    /// Record LLM reasoning
    pub fn record_llm_reasoning(&self) {
        self.llm_reasoning_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Get metrics snapshot
    pub fn get_metrics(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            validations_total: self.validations_total.load(Ordering::Relaxed),
            validations_allowed: self.validations_allowed.load(Ordering::Relaxed),
            validations_denied: self.validations_denied.load(Ordering::Relaxed),
            cache_hits: self.cache_hits.load(Ordering::Relaxed),
            cache_misses: self.cache_misses.load(Ordering::Relaxed),
            errors_total: self.errors_total.load(Ordering::Relaxed),
            llm_reasoning_total: self.llm_reasoning_total.load(Ordering::Relaxed),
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
}


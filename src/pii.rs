//! PII detection and redaction for compliance

use crate::GuardianResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// PII types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PIIType {
    SSN,
    Email,
    CreditCard,
    PhoneNumber,
    IPAddress,
    Custom,
}

/// Redaction methods
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RedactionMethod {
    /// Mask with asterisks (e.g., "***-**-1234")
    Mask,
    /// Hash with SHA256
    Hash,
    /// Remove field entirely
    Remove,
    /// Replace with fixed value
    Replace { value: String },
}

/// PII pattern configuration
#[derive(Debug, Clone)]
pub struct PIIPattern {
    pub pii_type: PIIType,
    pub regex: Regex,
    pub name: String,
    pub redaction_method: RedactionMethod,
}

/// PII detector configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PIIDetectorConfig {
    /// Whether PII detection is enabled
    pub enabled: bool,
    /// Default redaction method
    pub default_method: RedactionMethod,
    /// Per-type redaction methods
    pub per_type_methods: HashMap<String, RedactionMethod>,
    /// Fields to never redact (whitelist)
    pub whitelist: Vec<String>,
    /// Fields to always redact (blacklist)
    pub blacklist: Vec<String>,
}

impl Default for PIIDetectorConfig {
    fn default() -> Self {
        let mut per_type = HashMap::new();
        per_type.insert("SSN".to_string(), RedactionMethod::Mask);
        per_type.insert("Email".to_string(), RedactionMethod::Hash);
        per_type.insert("CreditCard".to_string(), RedactionMethod::Mask);
        per_type.insert("PhoneNumber".to_string(), RedactionMethod::Mask);
        per_type.insert("IPAddress".to_string(), RedactionMethod::Hash);

        Self {
            enabled: false,
            default_method: RedactionMethod::Hash,
            per_type_methods: per_type,
            whitelist: Vec::new(),
            blacklist: Vec::new(),
        }
    }
}

/// PII detector
pub struct PIIDetector {
    config: PIIDetectorConfig,
    patterns: Vec<PIIPattern>,
}

impl PIIDetector {
    /// Create a new PII detector
    pub fn new(config: PIIDetectorConfig) -> GuardianResult<Self> {
        let mut patterns = Vec::new();

        // Add built-in patterns
        patterns.push(PIIPattern {
            pii_type: PIIType::SSN,
            regex: Regex::new(r"\b\d{3}-\d{2}-\d{4}\b").map_err(|e| {
                crate::GuardianError::InternalError(format!("Invalid SSN regex: {}", e))
            })?,
            name: "SSN".to_string(),
            redaction_method: config.per_type_methods
                .get("SSN")
                .cloned()
                .unwrap_or(config.default_method.clone()),
        });

        patterns.push(PIIPattern {
            pii_type: PIIType::Email,
            regex: Regex::new(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Z|a-z]{2,}\b")
                .map_err(|e| {
                    crate::GuardianError::InternalError(format!("Invalid email regex: {}", e))
                })?,
            name: "Email".to_string(),
            redaction_method: config.per_type_methods
                .get("Email")
                .cloned()
                .unwrap_or(config.default_method.clone()),
        });

        patterns.push(PIIPattern {
            pii_type: PIIType::CreditCard,
            regex: Regex::new(r"\b\d{4}[\s-]?\d{4}[\s-]?\d{4}[\s-]?\d{4}\b")
                .map_err(|e| {
                    crate::GuardianError::InternalError(format!("Invalid credit card regex: {}", e))
                })?,
            name: "CreditCard".to_string(),
            redaction_method: config.per_type_methods
                .get("CreditCard")
                .cloned()
                .unwrap_or(config.default_method.clone()),
        });

        patterns.push(PIIPattern {
            pii_type: PIIType::PhoneNumber,
            regex: Regex::new(r"\b(\+?1[-.\s]?)?\(?\d{3}\)?[-.\s]?\d{3}[-.\s]?\d{4}\b")
                .map_err(|e| {
                    crate::GuardianError::InternalError(format!("Invalid phone regex: {}", e))
                })?,
            name: "PhoneNumber".to_string(),
            redaction_method: config.per_type_methods
                .get("PhoneNumber")
                .cloned()
                .unwrap_or(config.default_method.clone()),
        });

        patterns.push(PIIPattern {
            pii_type: PIIType::IPAddress,
            regex: Regex::new(r"\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b")
                .map_err(|e| {
                    crate::GuardianError::InternalError(format!("Invalid IP regex: {}", e))
                })?,
            name: "IPAddress".to_string(),
            redaction_method: config.per_type_methods
                .get("IPAddress")
                .cloned()
                .unwrap_or(config.default_method.clone()),
        });

        Ok(Self { config, patterns })
    }

    /// Detect and redact PII from a JSON value
    pub fn redact_pii(&self, value: &mut Value) -> Vec<PIIDetection> {
        if !self.config.enabled {
            return Vec::new();
        }

        let mut detections = Vec::new();
        self.redact_value(value, &mut detections, "");
        detections
    }

    /// Recursively redact PII from a JSON value
    fn redact_value(&self, value: &mut Value, detections: &mut Vec<PIIDetection>, path: &str) {
        match value {
            Value::String(s) => {
                if self.should_redact_field(path) {
                    for pattern in &self.patterns {
                        if pattern.regex.is_match(s) {
                            let original = s.clone();
                            *s = self.apply_redaction(s, &pattern.redaction_method);
                            detections.push(PIIDetection {
                                pii_type: pattern.pii_type,
                                field: path.to_string(),
                                original: Some(original.clone()),
                                redacted: s.clone(),
                            });
                        }
                    }
                }
            }
            Value::Object(obj) => {
                for (key, val) in obj.iter_mut() {
                    let new_path = if path.is_empty() {
                        key.clone()
                    } else {
                        format!("{}.{}", path, key)
                    };
                    self.redact_value(val, detections, &new_path);
                }
            }
            Value::Array(arr) => {
                for (idx, val) in arr.iter_mut().enumerate() {
                    let new_path = format!("{}[{}]", path, idx);
                    self.redact_value(val, detections, &new_path);
                }
            }
            _ => {}
        }
    }

    /// Check if a field should be redacted
    fn should_redact_field(&self, path: &str) -> bool {
        // Check whitelist
        if self.config.whitelist.iter().any(|w| path.contains(w)) {
            return false;
        }

        // Check blacklist
        if self.config.blacklist.iter().any(|b| path.contains(b)) {
            return true;
        }

        true
    }

    /// Apply redaction method to a string
    fn apply_redaction(&self, value: &str, method: &RedactionMethod) -> String {
        match method {
            RedactionMethod::Mask => {
                // Mask last 4 characters
                if value.len() > 4 {
                    format!("{}****", &value[..value.len().min(4)])
                } else {
                    "****".to_string()
                }
            }
            RedactionMethod::Hash => {
                use sha2::{Digest, Sha256};
                let mut hasher = Sha256::new();
                hasher.update(value.as_bytes());
                format!("sha256:{}", hex::encode(hasher.finalize())[..16].to_string())
            }
            RedactionMethod::Remove => {
                "[REDACTED]".to_string()
            }
            RedactionMethod::Replace { value: replacement } => {
                replacement.clone()
            }
        }
    }

    /// Update configuration
    pub fn update_config(&mut self, config: PIIDetectorConfig) -> GuardianResult<()> {
        self.config = config;
        // Rebuild patterns with new config
        *self = Self::new(self.config.clone())?;
        Ok(())
    }
}

/// PII detection result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PIIDetection {
    pub pii_type: PIIType,
    pub field: String,
    pub original: Option<String>,
    pub redacted: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ssn_detection() {
        let config = PIIDetectorConfig {
            enabled: true,
            ..PIIDetectorConfig::default()
        };
        let detector = PIIDetector::new(config).unwrap();

        let mut value = serde_json::json!({
            "user": {
                "ssn": "123-45-6789"
            }
        });

        let detections = detector.redact_pii(&mut value);
        assert!(!detections.is_empty());
    }

    #[test]
    fn test_email_detection() {
        let config = PIIDetectorConfig {
            enabled: true,
            ..PIIDetectorConfig::default()
        };
        let detector = PIIDetector::new(config).unwrap();

        let mut value = serde_json::json!({
            "email": "test@example.com"
        });

        let detections = detector.redact_pii(&mut value);
        assert!(!detections.is_empty());
    }
}


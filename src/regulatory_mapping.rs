//! Regulatory framework mappings and gap analysis

use crate::GuardianResult;
use crate::compliance::{ComplianceFramework, ComplianceRequirement};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Evidence type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvidenceType {
    LogEntry,
    Policy,
    Configuration,
    TestResult,
    Report,
}

/// Framework mapping
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameworkMapping {
    /// Framework
    pub framework: ComplianceFramework,
    /// Requirements
    pub requirements: Vec<ComplianceRequirement>,
    /// Mappings (Guardian feature -> requirements)
    pub mappings: HashMap<String, Vec<Mapping>>,
}

/// Mapping from feature to requirement
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mapping {
    /// Requirement ID
    pub requirement_id: String,
    /// Guardian feature
    pub feature: String,
    /// Evidence type
    pub evidence_type: EvidenceType,
    /// Evidence query (optional)
    pub evidence_query: Option<String>,
}

/// Gap severity
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GapSeverity {
    Critical,
    High,
    Medium,
    Low,
}

/// Gap in compliance
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gap {
    /// Requirement ID
    pub requirement_id: String,
    /// Description
    pub description: String,
    /// Severity
    pub severity: GapSeverity,
    /// Mitigation suggestion
    pub mitigation: Option<String>,
}

/// Gap analysis result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GapAnalysis {
    /// Framework
    pub framework: ComplianceFramework,
    /// Requirements
    pub requirements: Vec<ComplianceRequirement>,
    /// Identified gaps
    pub gaps: Vec<Gap>,
    /// Recommendations
    pub recommendations: Vec<String>,
}

/// Regulatory mapper
pub struct RegulatoryMapper {
    mappings: HashMap<ComplianceFramework, FrameworkMapping>,
}

impl RegulatoryMapper {
    /// Create a new regulatory mapper
    pub fn new() -> Self {
        let mut mappings = HashMap::new();
        
        // TODO: Initialize mappings for all frameworks
        // For now, return empty mappings
        
        Self { mappings }
    }

    /// Map features to requirements
    pub fn map_to_framework(&self, framework: ComplianceFramework) -> GuardianResult<FrameworkMapping> {
        // TODO: Generate actual mappings based on Guardian configuration
        Ok(FrameworkMapping {
            framework,
            requirements: Vec::new(),
            mappings: HashMap::new(),
        })
    }

    /// Perform gap analysis
    pub fn analyze_gaps(&self, framework: ComplianceFramework) -> GuardianResult<GapAnalysis> {
        // TODO: Analyze gaps based on actual configuration
        Ok(GapAnalysis {
            framework,
            requirements: Vec::new(),
            gaps: Vec::new(),
            recommendations: Vec::new(),
        })
    }
}

impl Default for RegulatoryMapper {
    fn default() -> Self {
        Self::new()
    }
}


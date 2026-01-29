//! Model Context Protocol (MCP) monitoring and governance
//!
//! Guardian Agent acts as a sidecar to monitor, validate, and audit
//! MCP communications between AI agents, ensuring governance and compliance.

use crate::{GuardianError, GuardianResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use chrono::{DateTime, Utc};

/// MCP protocol message types
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MCPMessageType {
    /// Request message
    Request,
    /// Response message
    Response,
    /// Notification message
    Notification,
}

/// MCP protocol method types
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MCPMethod {
    /// Initialize connection
    Initialize,
    /// Tools list
    ToolsList,
    /// Call a tool
    ToolsCall,
    /// Resources list
    ResourcesList,
    /// Read a resource
    ResourcesRead,
    /// Prompts list
    PromptsList,
    /// Get a prompt
    PromptsGet,
    /// Sampling update
    SamplingUpdate,
    /// Progress notification
    Progress,
    /// Unknown method
    Unknown(String),
}

impl From<&str> for MCPMethod {
    fn from(value: &str) -> Self {
        match value {
            "initialize" => MCPMethod::Initialize,
            "tools/list" => MCPMethod::ToolsList,
            "tools/call" => MCPMethod::ToolsCall,
            "resources/list" => MCPMethod::ResourcesList,
            "resources/read" => MCPMethod::ResourcesRead,
            "prompts/list" => MCPMethod::PromptsList,
            "prompts/get" => MCPMethod::PromptsGet,
            "sampling/update" => MCPMethod::SamplingUpdate,
            "progress" => MCPMethod::Progress,
            _ => MCPMethod::Unknown(value.to_string()),
        }
    }
}

/// MCP protocol message (JSON-RPC 2.0 based)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MCPMessage {
    /// JSON-RPC version
    #[serde(default = "default_jsonrpc")]
    pub jsonrpc: String,
    
    /// Method name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    
    /// Request ID (for requests/responses)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<serde_json::Value>,
    
    /// Parameters (for requests)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
    
    /// Result (for successful responses)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    
    /// Error (for error responses)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<MCPError>,
    
    /// Additional metadata
    #[serde(flatten)]
    pub metadata: HashMap<String, serde_json::Value>,
}

fn default_jsonrpc() -> String {
    "2.0".to_string()
}

/// MCP error object
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MCPError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// Parsed MCP message with extracted information
#[derive(Debug, Clone)]
pub struct ParsedMCPMessage {
    pub message: MCPMessage,
    pub message_type: MCPMessageType,
    pub method: Option<MCPMethod>,
    pub timestamp: DateTime<Utc>,
    pub direction: MCPDirection,
}

/// Message direction
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MCPDirection {
    /// Client to server
    ClientToServer,
    /// Server to client
    ServerToClient,
}

/// Tool call information extracted from MCP message
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallInfo {
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub tool_call_id: Option<String>,
}

/// Resource access information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceAccessInfo {
    pub uri: String,
    pub resource_type: Option<String>,
}

/// MCP monitoring configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MCPMonitorConfig {
    /// Enable MCP monitoring
    pub enabled: bool,
    
    /// Monitor tool calls
    pub monitor_tool_calls: bool,
    
    /// Monitor resource access
    pub monitor_resources: bool,
    
    /// Monitor prompts
    pub monitor_prompts: bool,
    
    /// Require policy validation for tool calls
    pub validate_tool_calls: bool,
    
    /// Require policy validation for resource access
    pub validate_resources: bool,
    
    /// Block unauthorized tool calls
    pub block_unauthorized_tools: bool,
    
    /// Block unauthorized resources
    pub block_unauthorized_resources: bool,
    
    /// Allowed tool patterns (regex)
    pub allowed_tool_patterns: Vec<String>,
    
    /// Blocked tool patterns (regex)
    pub blocked_tool_patterns: Vec<String>,
    
    /// Allowed resource patterns (regex)
    pub allowed_resource_patterns: Vec<String>,
    
    /// Blocked resource patterns (regex)
    pub blocked_resource_patterns: Vec<String>,
}

impl Default for MCPMonitorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            monitor_tool_calls: true,
            monitor_resources: true,
            monitor_prompts: true,
            validate_tool_calls: true,
            validate_resources: true,
            block_unauthorized_tools: false, // Log but don't block by default
            block_unauthorized_resources: false,
            allowed_tool_patterns: Vec::new(),
            blocked_tool_patterns: Vec::new(),
            allowed_resource_patterns: Vec::new(),
            blocked_resource_patterns: Vec::new(),
        }
    }
}

/// MCP monitor result
#[derive(Debug, Clone)]
pub struct MCPMonitorResult {
    pub allowed: bool,
    pub reason: String,
    pub should_block: bool,
    pub metadata: HashMap<String, serde_json::Value>,
}

/// MCP monitor for governance and compliance
pub struct MCPMonitor {
    config: MCPMonitorConfig,
}

impl MCPMonitor {
    /// Create a new MCP monitor
    pub fn new(config: MCPMonitorConfig) -> Self {
        Self { config }
    }

    /// Get the configuration
    pub fn get_config(&self) -> &MCPMonitorConfig {
        &self.config
    }

    /// Parse an MCP message from JSON
    pub fn parse_message(&self, json: &str, direction: MCPDirection) -> GuardianResult<ParsedMCPMessage> {
        let message: MCPMessage = serde_json::from_str(json)
            .map_err(|e| GuardianError::InternalError(format!("Failed to parse MCP message: {}", e)))?;

        let message_type = if message.id.is_some() {
            if message.method.is_some() {
                MCPMessageType::Request
            } else {
                MCPMessageType::Response
            }
        } else {
            MCPMessageType::Notification
        };

        let method = message.method.as_ref().map(|m| MCPMethod::from(m.as_str()));

        Ok(ParsedMCPMessage {
            message,
            message_type,
            method,
            timestamp: Utc::now(),
            direction,
        })
    }

    /// Monitor and validate an MCP message
    pub async fn monitor_message(
        &self,
        parsed: &ParsedMCPMessage,
    ) -> GuardianResult<MCPMonitorResult> {
        if !self.config.enabled {
            return Ok(MCPMonitorResult {
                allowed: true,
                reason: "MCP monitoring disabled".to_string(),
                should_block: false,
                metadata: HashMap::new(),
            });
        }

        match &parsed.method {
            Some(MCPMethod::ToolsCall) => {
                self.validate_tool_call(parsed).await
            }
            Some(MCPMethod::ResourcesRead) => {
                self.validate_resource_access(parsed).await
            }
            Some(MCPMethod::PromptsGet) => {
                self.validate_prompt_access(parsed).await
            }
            _ => {
                // Other methods are allowed by default
                Ok(MCPMonitorResult {
                    allowed: true,
                    reason: "Method does not require validation".to_string(),
                    should_block: false,
                    metadata: HashMap::new(),
                })
            }
        }
    }

    /// Validate a tool call
    async fn validate_tool_call(&self, parsed: &ParsedMCPMessage) -> GuardianResult<MCPMonitorResult> {
        if !self.config.monitor_tool_calls {
            return Ok(MCPMonitorResult {
                allowed: true,
                reason: "Tool call monitoring disabled".to_string(),
                should_block: false,
                metadata: HashMap::new(),
            });
        }

        // Extract tool information from params
        let tool_info = self.extract_tool_call_info(parsed)?;
        
        let mut metadata = HashMap::new();
        metadata.insert("tool_name".to_string(), serde_json::json!(tool_info.tool_name));
        metadata.insert("tool_arguments".to_string(), tool_info.arguments.clone());

        // Check blocked patterns
        for pattern in &self.config.blocked_tool_patterns {
            if let Ok(re) = regex::Regex::new(pattern) {
                if re.is_match(&tool_info.tool_name) {
                    return Ok(MCPMonitorResult {
                        allowed: false,
                        reason: format!("Tool '{}' matches blocked pattern '{}'", tool_info.tool_name, pattern),
                        should_block: self.config.block_unauthorized_tools,
                        metadata,
                    });
                }
            }
        }

        // Check allowed patterns (if any are defined)
        if !self.config.allowed_tool_patterns.is_empty() {
            let mut matched = false;
            for pattern in &self.config.allowed_tool_patterns {
                if let Ok(re) = regex::Regex::new(pattern) {
                    if re.is_match(&tool_info.tool_name) {
                        matched = true;
                        break;
                    }
                }
            }
            if !matched {
                return Ok(MCPMonitorResult {
                    allowed: false,
                    reason: format!("Tool '{}' does not match any allowed pattern", tool_info.tool_name),
                    should_block: self.config.block_unauthorized_tools,
                    metadata,
                });
            }
        }

        // If validation is enabled, this would call policy validator
        // For now, if no patterns block it, allow it
        Ok(MCPMonitorResult {
            allowed: true,
            reason: format!("Tool '{}' is allowed", tool_info.tool_name),
            should_block: false,
            metadata,
        })
    }

    /// Validate resource access
    async fn validate_resource_access(&self, parsed: &ParsedMCPMessage) -> GuardianResult<MCPMonitorResult> {
        if !self.config.monitor_resources {
            return Ok(MCPMonitorResult {
                allowed: true,
                reason: "Resource monitoring disabled".to_string(),
                should_block: false,
                metadata: HashMap::new(),
            });
        }

        let resource_info = self.extract_resource_access_info(parsed)?;
        
        let mut metadata = HashMap::new();
        metadata.insert("resource_uri".to_string(), serde_json::json!(resource_info.uri));
        if let Some(ref resource_type) = resource_info.resource_type {
            metadata.insert("resource_type".to_string(), serde_json::json!(resource_type));
        }

        // Check blocked patterns
        for pattern in &self.config.blocked_resource_patterns {
            if let Ok(re) = regex::Regex::new(pattern) {
                if re.is_match(&resource_info.uri) {
                    return Ok(MCPMonitorResult {
                        allowed: false,
                        reason: format!("Resource '{}' matches blocked pattern '{}'", resource_info.uri, pattern),
                        should_block: self.config.block_unauthorized_resources,
                        metadata,
                    });
                }
            }
        }

        // Check allowed patterns
        if !self.config.allowed_resource_patterns.is_empty() {
            let mut matched = false;
            for pattern in &self.config.allowed_resource_patterns {
                if let Ok(re) = regex::Regex::new(pattern) {
                    if re.is_match(&resource_info.uri) {
                        matched = true;
                        break;
                    }
                }
            }
            if !matched {
                return Ok(MCPMonitorResult {
                    allowed: false,
                    reason: format!("Resource '{}' does not match any allowed pattern", resource_info.uri),
                    should_block: self.config.block_unauthorized_resources,
                    metadata,
                });
            }
        }

        Ok(MCPMonitorResult {
            allowed: true,
            reason: format!("Resource '{}' is allowed", resource_info.uri),
            should_block: false,
            metadata,
        })
    }

    /// Validate prompt access
    async fn validate_prompt_access(&self, parsed: &ParsedMCPMessage) -> GuardianResult<MCPMonitorResult> {
        if !self.config.monitor_prompts {
            return Ok(MCPMonitorResult {
                allowed: true,
                reason: "Prompt monitoring disabled".to_string(),
                should_block: false,
                metadata: HashMap::new(),
            });
        }

        // Extract prompt name from params
        let prompt_name = parsed.message.params
            .as_ref()
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("unknown")
            .to_string();

        let mut metadata = HashMap::new();
        metadata.insert("prompt_name".to_string(), serde_json::json!(prompt_name));

        // For now, allow all prompts (can add policy validation later)
        Ok(MCPMonitorResult {
            allowed: true,
            reason: format!("Prompt '{}' access allowed", prompt_name),
            should_block: false,
            metadata,
        })
    }

    /// Extract tool call information from MCP message
    fn extract_tool_call_info(&self, parsed: &ParsedMCPMessage) -> GuardianResult<ToolCallInfo> {
        let params = parsed.message.params.as_ref()
            .ok_or_else(|| GuardianError::InternalError("Missing params in tool call".to_string()))?;

        let name = params.get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| GuardianError::InternalError("Missing 'name' in tool call params".to_string()))?
            .to_string();

        let arguments = params.get("arguments")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));

        let tool_call_id = parsed.message.id.clone();

        Ok(ToolCallInfo {
            tool_name: name,
            arguments,
            tool_call_id: tool_call_id.map(|id| format!("{}", id)),
        })
    }

    /// Extract resource access information from MCP message
    fn extract_resource_access_info(&self, parsed: &ParsedMCPMessage) -> GuardianResult<ResourceAccessInfo> {
        let params = parsed.message.params.as_ref()
            .ok_or_else(|| GuardianError::InternalError("Missing params in resource access".to_string()))?;

        let uri = params.get("uri")
            .and_then(|u| u.as_str())
            .ok_or_else(|| GuardianError::InternalError("Missing 'uri' in resource access params".to_string()))?
            .to_string();

        let resource_type = params.get("mimeType")
            .or_else(|| params.get("mime_type"))
            .and_then(|t| t.as_str())
            .map(|s| s.to_string());

        Ok(ResourceAccessInfo {
            uri,
            resource_type,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mcp_request() {
        let config = MCPMonitorConfig::default();
        let monitor = MCPMonitor::new(config);

        let json = r#"{
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "read_file",
                "arguments": {"path": "/tmp/test.txt"}
            }
        }"#;

        let parsed = monitor.parse_message(json, MCPDirection::ClientToServer).unwrap();
        assert_eq!(parsed.message_type, MCPMessageType::Request);
        assert_eq!(parsed.method, Some(MCPMethod::ToolsCall));
    }

    #[tokio::test]
    async fn test_validate_tool_call_blocked() {
        let mut config = MCPMonitorConfig::default();
        config.blocked_tool_patterns.push(r"^read_file$".to_string());
        config.block_unauthorized_tools = true;

        let monitor = MCPMonitor::new(config);

        let json = r#"{
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "read_file",
                "arguments": {}
            }
        }"#;

        let parsed = monitor.parse_message(json, MCPDirection::ClientToServer).unwrap();
        let result = monitor.monitor_message(&parsed).await.unwrap();

        assert!(!result.allowed);
        assert!(result.should_block);
    }
}


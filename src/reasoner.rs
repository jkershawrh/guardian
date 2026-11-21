//! LLM Reasoner for gray-area policy decisions using Ollama

use crate::{GuardianError, GuardianResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// LLM Reasoner configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasonerConfig {
    pub model: String,
    pub temperature: f64,
    pub max_tokens: u32,
    pub base_url: String,
}

impl Default for ReasonerConfig {
    fn default() -> Self {
        Self {
            model: "local:mistral-7b".to_string(),
            temperature: 0.0,
            max_tokens: 512,
            base_url: "http://localhost:11434".to_string(),
        }
    }
}

/// Reasoner result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningResult {
    pub allowed: bool,
    pub reason: String,
    pub confidence: f64,
}

/// LLM Reasoner using Ollama API
pub struct LLMReasoner {
    config: ReasonerConfig,
    client: reqwest::Client,
}

impl LLMReasoner {
    /// Create a new LLM reasoner
    pub fn new(config: ReasonerConfig) -> Self {
        Self {
            config,
            client: reqwest::Client::new(),
        }
    }

    /// Reason about an action given policies and context
    pub async fn reason(
        &self,
        action: &HashMap<String, serde_json::Value>,
        policies: &[String],
        context: Option<&HashMap<String, serde_json::Value>>,
    ) -> GuardianResult<ReasoningResult> {
        // Build the prompt
        let prompt = self.build_prompt(action, policies, context);

        // Call Ollama API
        let response = self.call_ollama(&prompt).await?;

        // Parse the response
        self.parse_response(&response)
    }

    /// Build the reasoning prompt
    fn build_prompt(
        &self,
        action: &HashMap<String, serde_json::Value>,
        policies: &[String],
        context: Option<&HashMap<String, serde_json::Value>>,
    ) -> String {
        let action_json = serde_json::to_string_pretty(action)
            .unwrap_or_else(|_| "{}".to_string());

        let policies_text = policies
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{}. {}", i + 1, p))
            .collect::<Vec<_>>()
            .join("\n");

        let context_text = if let Some(ctx) = context {
            format!("\nContext:\n{}", serde_json::to_string_pretty(ctx).unwrap_or_default())
        } else {
            String::new()
        };

        format!(
            r#"You are a security policy reasoner. Analyze the following action against the given policies and determine if it should be allowed.

Policies:
{}

Action to evaluate:
{}{}

Consider:
1. Does this action violate any policy?
2. Is this action safe in the given context?
3. Are there any security or compliance concerns?

Respond ONLY with a JSON object in this exact format:
{{
  "allowed": true/false,
  "reason": "brief explanation",
  "confidence": 0.0-1.0
}}

Be strict. When in doubt, deny. Only allow if the action clearly complies with all policies."#,
            policies_text, action_json, context_text
        )
    }

    /// Call Ollama API
    async fn call_ollama(&self, prompt: &str) -> GuardianResult<String> {
        let model_name = self.config.model.trim_start_matches("local:");
        
        let url = format!("{}/api/generate", self.config.base_url);
        
        let request_body = serde_json::json!({
            "model": model_name,
            "prompt": prompt,
            "stream": false,
            "options": {
                "temperature": self.config.temperature,
                "num_predict": self.config.max_tokens as i32,
            }
        });

        let response = self.client
            .post(&url)
            .json(&request_body)
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await
            .map_err(|e| GuardianError::InternalError(format!("Ollama API error: {}", e)))?;

        if !response.status().is_success() {
            return Err(GuardianError::InternalError(format!(
                "Ollama API returned status: {}",
                response.status()
            )));
        }

        let result: serde_json::Value = response.json().await
            .map_err(|e| GuardianError::InternalError(format!("Failed to parse Ollama response: {}", e)))?;

        // Extract the response text
        let response_text = result
            .get("response")
            .and_then(|v| v.as_str())
            .ok_or_else(|| GuardianError::InternalError("Ollama response missing 'response' field".to_string()))?;

        Ok(response_text.to_string())
    }

    /// Parse the LLM response into a structured result
    fn parse_response(&self, response: &str) -> GuardianResult<ReasoningResult> {
        // Try to extract JSON from the response
        // The LLM might wrap JSON in markdown code blocks or add extra text
        
        // First, try to find JSON in code blocks
        // Fallback: the outermost object in the text, when the fence is
        // unterminated or absent. Never slices backwards.
        fn object_slice(text: &str) -> &str {
            match (text.find('{'), text.rfind('}')) {
                (Some(start), Some(end)) if start <= end => &text[start..=end],
                _ => text,
            }
        }

        let json_str = if let Some(start) = response.find("```json") {
            // Search for the closing fence after the opening one. Searching
            // from `start` finds the opening fence itself at offset 0, which
            // makes the slice end before it begins.
            let body = &response[start + 7..];
            match body.find("```") {
                Some(end_pos) => &body[..end_pos],
                None => object_slice(body),
            }
        } else if let Some(start) = response.find("```") {
            let body = &response[start + 3..];
            match body.find("```") {
                Some(end_pos) => &body[..end_pos],
                None => object_slice(body),
            }
        } else {
            // Try to find JSON object directly
            object_slice(response)
        };

        // Try to parse as JSON
        let parsed: serde_json::Value = serde_json::from_str(json_str.trim())
            .map_err(|e| GuardianError::InternalError(format!("Failed to parse LLM JSON response: {} (raw: {})", e, json_str.trim())))?;

        let allowed = parsed
            .get("allowed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let reason = parsed
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("LLM reasoning completed")
            .to_string();

        let confidence = parsed
            .get("confidence")
            .and_then(|v| v.as_f64())
            .unwrap_or(if allowed { 0.7 } else { 0.9 }) // Default confidence based on decision
            .max(0.0)
            .min(1.0);

        Ok(ReasoningResult {
            allowed,
            reason,
            confidence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_response_json() {
        let reasoner = LLMReasoner::new(ReasonerConfig::default());
        let response = r#"{
            "allowed": false,
            "reason": "This action violates policy #1",
            "confidence": 0.95
        }"#;
        
        let result = reasoner.parse_response(response).unwrap();
        assert!(!result.allowed);
        assert_eq!(result.reason, "This action violates policy #1");
        assert_eq!(result.confidence, 0.95);
    }

    #[test]
    fn test_parse_response_markdown() {
        let reasoner = LLMReasoner::new(ReasonerConfig::default());
        let response = r#"Here's my analysis:

```json
{
    "allowed": true,
    "reason": "Action is compliant",
    "confidence": 0.8
}
```"#;
        
        let result = reasoner.parse_response(response).unwrap();
        assert!(result.allowed);
        assert_eq!(result.reason, "Action is compliant");
        assert_eq!(result.confidence, 0.8);
    }

    /// The fence at offset zero is the shape that panicked: searching for the
    /// closing fence from the opening one finds the opening one again.
    #[test]
    fn test_parse_response_fence_at_start_of_response() {
        let reasoner = LLMReasoner::new(ReasonerConfig::default());
        let response = "```json\n{\"allowed\": true, \"reason\": \"ok\", \"confidence\": 0.5}\n```";

        let result = reasoner.parse_response(response).unwrap();
        assert!(result.allowed);
        assert_eq!(result.reason, "ok");
    }

    /// An unterminated fence must fall back to the raw response, not panic.
    #[test]
    fn test_parse_response_unterminated_fence_does_not_panic() {
        let reasoner = LLMReasoner::new(ReasonerConfig::default());
        let response = "Here is the verdict:\n```json\n{\"allowed\": true, \"reason\": \"ok\", \"confidence\": 0.5}";

        let result = reasoner.parse_response(response).unwrap();
        assert!(result.allowed);
    }
}


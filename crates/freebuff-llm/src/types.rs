use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCallPayload {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub call_type: String,
    pub function: OpenAiFunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiFunctionCall {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessage {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<OpenAiToolCall>>,
}

impl LlmMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: Some(content.into()),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: Some(content.into()),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    pub fn assistant_text(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: Some(content.into()),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    pub fn assistant_with_calls(content: Option<String>, calls: Vec<ToolCallPayload>) -> Self {
        let tool_calls = calls
            .into_iter()
            .map(|c| OpenAiToolCall {
                id: c.id,
                call_type: "function".to_string(),
                function: OpenAiFunctionCall {
                    name: c.name,
                    arguments: serde_json::to_string(&c.input).unwrap_or_else(|_| "{}".to_string()),
                },
            })
            .collect();
        Self {
            role: "assistant".to_string(),
            content,
            tool_call_id: None,
            tool_calls: Some(tool_calls),
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(content.into()),
            tool_call_id: Some(tool_call_id.into()),
            tool_calls: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

pub type BodySigner =
    std::sync::Arc<dyn Fn(&[u8]) -> Vec<(String, String)> + Send + Sync>;

#[derive(Clone)]
pub struct LlmRequest {
    pub endpoint_url: String,
    pub api_key: String,
    pub model: String,
    pub messages: Vec<LlmMessage>,
    pub tools: Vec<LlmToolDef>,
    pub reasoning_effort: Option<String>,
    pub max_tokens: Option<u32>,
    pub compress_gzip: bool,
    pub extra_headers: Vec<(String, String)>,
    pub extra_body_fields: Vec<(String, Value)>,
    pub body_signer: Option<BodySigner>,
}

impl std::fmt::Debug for LlmRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmRequest")
            .field("endpoint_url", &self.endpoint_url)
            .field("model", &self.model)
            .field("messages_len", &self.messages.len())
            .field("tools_len", &self.tools.len())
            .field("compress_gzip", &self.compress_gzip)
            .field("has_body_signer", &self.body_signer.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LlmStreamEvent {
    TextDelta(String),
    ReasoningDelta(String),
    ToolCall(ToolCallPayload),
    Usage {
        prompt_tokens: Option<u64>,
        completion_tokens: Option<u64>,
        cost: Option<f64>,
    },
    Done,
    Error(String),
}

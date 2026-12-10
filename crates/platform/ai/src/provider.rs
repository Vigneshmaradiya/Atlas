use crate::settings::Row;
use atlas_errors::ApiError;
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema of the arguments object.
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The model's arguments as JSON text; untrusted until parsed and validated.
    pub arguments: String,
}

#[derive(Debug, Clone, Default)]
pub struct Assistant {
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Clone)]
pub enum Message {
    System(String),
    User(String),
    Assistant(Assistant),
    Tool { call_id: String, content: String },
}

/// A provider failure. The text is logged, never shown to the user (it may echo request details).
#[derive(Debug)]
pub struct ProviderError(pub String);

/// One chat turn with tools. Implemented by the HTTP client below and by fakes in tests.
pub trait Provider: Sync {
    fn chat(
        &self,
        messages: &[Message],
        tools: &[ToolSpec],
    ) -> impl Future<Output = Result<Assistant, ProviderError>> + Send;
}

/// A server speaking the OpenAI chat-completions format (OpenAI, vLLM, Ollama, llama.cpp, ...).
pub struct OpenAiCompatible {
    base_url: String,
    model: String,
    key: Option<String>,
    allow_private: bool,
}

impl OpenAiCompatible {
    /// Reads the key from the environment variable the settings name. `anthropic` has no client yet.
    pub fn from_settings(r: &Row) -> Result<Self, ApiError> {
        if r.provider == "anthropic" {
            return Err(ApiError::Unavailable(
                "the anthropic provider is not implemented yet; use an OpenAI-compatible endpoint"
                    .into(),
            ));
        }
        let (Some(base_url), Some(model)) = (r.base_url.clone(), r.model.clone()) else {
            return Err(ApiError::Unavailable(
                "AI endpoint or model is not configured".into(),
            ));
        };
        let key = r
            .api_key_env
            .as_deref()
            .and_then(|n| std::env::var(n).ok())
            .filter(|k| !k.is_empty());
        if key.is_none() && r.provider != "local" {
            return Err(ApiError::Unavailable(
                "the AI key is not available on the server".into(),
            ));
        }
        Ok(Self {
            base_url,
            model,
            key,
            allow_private: r.allow_private_endpoint,
        })
    }
}

impl OpenAiCompatible {
    /// A keyless client for a loopback test server.
    #[doc(hidden)]
    pub fn for_test(base_url: String, model: &str) -> Self {
        Self {
            base_url,
            model: model.into(),
            key: None,
            allow_private: true,
        }
    }
}

fn message_json(m: &Message) -> Value {
    match m {
        Message::System(t) => json!({"role": "system", "content": t}),
        Message::User(t) => json!({"role": "user", "content": t}),
        Message::Tool { call_id, content } => {
            json!({"role": "tool", "tool_call_id": call_id, "content": content})
        }
        Message::Assistant(a) => json!({
            "role": "assistant",
            "content": a.content,
            "tool_calls": a.tool_calls.iter().map(|c| json!({
                "id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.arguments}
            })).collect::<Vec<_>>(),
        }),
    }
}

fn parse_reply(v: &Value) -> Result<Assistant, ProviderError> {
    let m = v
        .pointer("/choices/0/message")
        .ok_or_else(|| ProviderError("no message in reply".into()))?;
    let tool_calls = m["tool_calls"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| ToolCall {
                    id: c["id"].as_str().unwrap_or_default().into(),
                    name: c
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    arguments: c
                        .pointer("/function/arguments")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Assistant {
        content: m["content"].as_str().map(str::to_string),
        tool_calls,
    })
}

impl Provider for OpenAiCompatible {
    async fn chat(
        &self,
        messages: &[Message],
        tools: &[ToolSpec],
    ) -> Result<Assistant, ProviderError> {
        let fail = |m: String| ProviderError(m);
        let url = reqwest::Url::parse(&format!(
            "{}/chat/completions",
            self.base_url.trim_end_matches('/')
        ))
        .map_err(|_| fail("endpoint is not a valid address".into()))?;
        if !(url.scheme() == "https" || (url.scheme() == "http" && self.allow_private)) {
            return Err(fail("endpoint scheme is not allowed".into()));
        }
        let host = url
            .host_str()
            .ok_or_else(|| fail("endpoint has no host".into()))?
            .to_string();
        let port = url.port_or_known_default().unwrap_or(443);
        // Connect to exactly the addresses checked here (same rule as webhooks, ADR 0019).
        let addrs: Vec<_> =
            tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host.as_str(), port)))
                .await
                .map_err(|_| fail("name lookup timed out".into()))?
                .map_err(|e| fail(format!("name lookup failed: {e}")))?
                .collect();
        if addrs.is_empty() {
            return Err(fail("host has no address".into()));
        }
        if !self.allow_private && addrs.iter().any(|a| !atlas_webhooks::is_public(a.ip())) {
            return Err(fail("host resolves to a non-public address".into()));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT)
            .resolve_to_addrs(&host, &addrs)
            .build()
            .map_err(|e| fail(e.to_string()))?;
        let mut body = json!({
            "model": self.model,
            "messages": messages.iter().map(message_json).collect::<Vec<_>>(),
        });
        if !tools.is_empty() {
            body["tools"] = tools
                .iter()
                .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.parameters}}))
                .collect();
        }
        let mut req = client.post(url).json(&body);
        if let Some(k) = &self.key {
            req = req.bearer_auth(k);
        }
        let res = req
            .send()
            .await
            .map_err(|e| fail(format!("request failed: {}", e.without_url())))?;
        if !res.status().is_success() {
            return Err(fail(format!("provider answered {}", res.status())));
        }
        let v: Value = res
            .json()
            .await
            .map_err(|e| fail(format!("bad reply: {}", e.without_url())))?;
        parse_reply(&v)
    }
}

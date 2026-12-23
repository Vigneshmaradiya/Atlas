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
    /// Tokens the provider says this call used: (input, output). (0, 0) when it does not say.
    pub usage: (i64, i64),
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
    /// Name of a second header that also carries the key (custom endpoints only).
    extra_header: Option<String>,
    allow_private: bool,
    max_tokens: i32,
}

impl OpenAiCompatible {
    /// A preset provider uses its fixed address and never a private one; a custom endpoint uses the stored address.
    /// The key is the stored encrypted one, else the named environment variable; a custom endpoint may have none.
    pub fn from_settings(r: &Row) -> Result<Self, ApiError> {
        let preset = crate::presets::preset(&r.provider);
        let (Some(base_url), Some(model)) = (
            preset
                .map(|p| p.base_url.to_string())
                .or(r.base_url.clone()),
            r.model.clone(),
        ) else {
            return Err(ApiError::Unavailable(
                "AI endpoint or model is not configured".into(),
            ));
        };
        let key = key_of(r)?;
        if key.is_none() && preset.is_some() {
            return Err(key_missing(r));
        }
        Ok(Self {
            base_url,
            model,
            key,
            extra_header: r.extra_header_name.clone(),
            allow_private: preset.is_none() && r.allow_private_endpoint,
            max_tokens: r.max_tokens,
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
            extra_header: None,
            allow_private: true,
            max_tokens: 256,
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

fn tokens(v: &Value, input: &str, output: &str) -> (i64, i64) {
    let n = |p: &str| v.pointer(p).and_then(Value::as_i64).unwrap_or(0).max(0);
    (n(input), n(output))
}

pub(crate) fn parse_reply(v: &Value) -> Result<Assistant, ProviderError> {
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
        usage: tokens(v, "/usage/prompt_tokens", "/usage/completion_tokens"),
    })
}

/// The key to use: the encrypted one stored in the database, else the one in the server environment variable the
/// settings name. A stored key that cannot be decrypted is an error, never a silent fallback to another key.
pub(crate) fn key_of(r: &Row) -> Result<Option<String>, ApiError> {
    if let Some(sealed) = &r.api_key_cipher {
        let plain = crate::secret::Vault::from_env()
            .and_then(|v| v.open(r.tenant_id, sealed))
            .map_err(|e| {
                ApiError::Unavailable(format!("{}: enter the key again in the AI settings", e.0))
            })?;
        return Ok(Some(plain));
    }
    Ok(r.api_key_env
        .as_deref()
        .and_then(|n| std::env::var(n).ok())
        .filter(|k| !k.is_empty()))
}

/// Names the variable so an administrator can see what to set on the server (the value is never shown).
fn key_missing(r: &Row) -> ApiError {
    ApiError::Unavailable(match r.api_key_env.as_deref() {
        Some(n) => format!(
            "the AI key is not set on the server: set the environment variable {n} and restart the API"
        ),
        None => "no AI key is set: paste one in the AI settings".into(),
    })
}

/// Sends one request to `{base_url}{path}` under the webhook SSRF rule (ADR 0011): https unless a private endpoint is
/// allowed, and the connection goes to exactly the addresses checked here. Returns the JSON reply. A refusal by the
/// provider becomes a plain sentence; with `quote_provider` (the admin's connect and test) it adds the provider's own message,
/// minus any header value we sent. Chat calls never quote it: that text is logged, not shown (see `ProviderError`).
#[allow(clippy::too_many_arguments)] // two call sites per caller kind; a struct would only rename the arguments
pub(crate) async fn send_json(
    method: reqwest::Method,
    base_url: &str,
    path: &str,
    query: &[(&str, &str)],
    allow_private: bool,
    headers: &[(&str, &str)],
    body: Option<&Value>,
    quote_provider: bool,
) -> Result<Value, ProviderError> {
    send_raw(
        method,
        base_url,
        path,
        query,
        allow_private,
        headers,
        body,
        quote_provider,
    )
    .await
    .map_err(|f| f.err)
}

/// A failed request: the sentence for the user, plus the status and body so a caller can adapt and retry.
pub(crate) struct Failure {
    err: ProviderError,
    status: u16,
    body: Vec<u8>,
}

#[allow(clippy::too_many_arguments)] // same arguments as send_json, which wraps it
async fn send_raw(
    method: reqwest::Method,
    base_url: &str,
    path: &str,
    query: &[(&str, &str)],
    allow_private: bool,
    headers: &[(&str, &str)],
    body: Option<&Value>,
    quote_provider: bool,
) -> Result<Value, Failure> {
    let fail = |m: String| Failure {
        err: ProviderError(m),
        status: 0,
        body: Vec::new(),
    };
    let mut url = reqwest::Url::parse(&format!("{}{path}", base_url.trim_end_matches('/')))
        .map_err(|_| fail("endpoint is not a valid address".into()))?;
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(fail("endpoint must not carry credentials".into()));
    }
    if !(url.scheme() == "https" || (url.scheme() == "http" && allow_private)) {
        return Err(fail("endpoint scheme is not allowed".into()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| fail("endpoint has no host".into()))?
        .to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<_> =
        tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host.as_str(), port)))
            .await
            .map_err(|_| fail("name lookup timed out".into()))?
            .map_err(|e| fail(format!("name lookup failed: {e}")))?
            .collect();
    if addrs.is_empty() {
        return Err(fail("host has no address".into()));
    }
    if !allow_private && addrs.iter().any(|a| !atlas_webhooks::is_public(a.ip())) {
        return Err(fail("host resolves to a non-public address".into()));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .resolve_to_addrs(&host, &addrs)
        .build()
        .map_err(|e| fail(e.to_string()))?;
    let mut req = client.request(method, url);
    if let Some(b) = body {
        req = req.json(b);
    }
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut res = req
        .send()
        .await
        .map_err(|e| fail(format!("request failed: {}", e.without_url())))?;
    let status = res.status();
    // At most 4 MiB, so a hostile or broken server cannot make the API buffer without bound.
    let mut bytes = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|e| fail(format!("bad reply: {}", e.without_url())))?
    {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > 4 << 20 {
            return Err(fail("the reply is too large".into()));
        }
    }
    if !status.is_success() {
        if !quote_provider {
            // Chat errors stay out of the screen, but the operator needs the provider's reason (keys already stripped).
            tracing::warn!(detail = %refusal(status.as_u16(), &bytes, headers, true), "the AI provider refused a chat request");
        }
        return Err(Failure {
            err: ProviderError(refusal(status.as_u16(), &bytes, headers, quote_provider)),
            status: status.as_u16(),
            body: bytes,
        });
    }
    serde_json::from_slice(&bytes).map_err(|_| fail("the reply is not JSON".into()))
}

/// `POST /chat/completions` that copes with providers and model generations disagreeing on the name of the token limit:
/// OpenAI's current models want `max_completion_tokens` and refuse `max_tokens`, most other servers want `max_tokens`.
/// OpenAI itself starts with the new name; a 400 that names the other one is retried once with it, in either direction.
pub(crate) async fn send_chat(
    base_url: &str,
    allow_private: bool,
    headers: &[(&str, &str)],
    mut body: Value,
    quote_provider: bool,
) -> Result<Value, ProviderError> {
    let host_is_openai = reqwest::Url::parse(base_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h == "api.openai.com"))
        .unwrap_or(false);
    if host_is_openai {
        swap_token_limit(&mut body, "max_completion_tokens");
    }
    // At most one adaptation per parameter that a 400 complains about (token limit, then the reasoning ladder).
    for _ in 0..5 {
        match send_raw(
            reqwest::Method::POST,
            base_url,
            "/chat/completions",
            &[],
            allow_private,
            headers,
            Some(&body),
            quote_provider,
        )
        .await
        {
            Ok(v) => return Ok(v),
            Err(f) => {
                let said = String::from_utf8_lossy(&f.body).to_lowercase();
                if !(f.status == 400 && adapt(&said, &mut body)) {
                    return Err(f.err);
                }
            }
        }
    }
    Err(ProviderError(
        "the provider kept refusing the request parameters".into(),
    ))
}

/// Change the request the way a 400 message asks for: the other token-limit name, or a lower `reasoning_effort`
/// (models that reason refuse function tools at their default effort; `none`, then `minimal`, then `low`).
/// Returns false when there is nothing left to try, so a real refusal is not retried.
fn adapt(said: &str, body: &mut Value) -> bool {
    let using_new = body.get("max_completion_tokens").is_some();
    if !using_new && said.contains("max_completion_tokens") {
        swap_token_limit(body, "max_completion_tokens");
        return true;
    }
    if using_new && said.contains("max_tokens") && !said.contains("use 'max_completion_tokens'") {
        swap_token_limit(body, "max_tokens");
        return true;
    }
    if said.contains("reasoning_effort") {
        let next = match body.get("reasoning_effort").and_then(Value::as_str) {
            None => "none",
            Some("none") => "minimal",
            Some("minimal") => "low",
            _ => return false,
        };
        body["reasoning_effort"] = next.into();
        return true;
    }
    false
}

fn swap_token_limit(body: &mut Value, name: &str) {
    let n = body
        .get("max_tokens")
        .or_else(|| body.get("max_completion_tokens"))
        .cloned();
    if let (Some(n), Some(o)) = (n, body.as_object_mut()) {
        o.remove("max_tokens");
        o.remove("max_completion_tokens");
        o.insert(name.into(), n);
    }
}

/// A sentence for a non-success status, with the provider's own message when it has one.
fn refusal(status: u16, body: &[u8], headers: &[(&str, &str)], quote: bool) -> String {
    let lead = match status {
        401 | 403 => "the provider rejected the key",
        404 => "the provider has no such address or model",
        429 => "the provider is limiting requests (rate limit or no credit)",
        500..=599 => "the provider had an error",
        _ => "the provider refused the request",
    };
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let mut msg = v
        .pointer("/error/message")
        .or_else(|| v.get("message"))
        .or_else(|| v.get("error"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    for (_, h) in headers {
        let secret = h.strip_prefix("Bearer ").unwrap_or(h);
        if secret.len() >= 8 {
            msg = msg.replace(secret, "***");
        }
    }
    let msg: String = if quote {
        msg.chars().filter(|c| !c.is_control()).take(200).collect()
    } else {
        String::new()
    };
    if msg.is_empty() {
        format!("{lead} (HTTP {status})")
    } else {
        format!("{lead} (HTTP {status}): {msg}")
    }
}

/// The request headers that carry a key: `Authorization: Bearer` (OpenAI style) or `x-api-key` (Anthropic), plus the
/// optional extra header of a custom endpoint.
pub(crate) fn auth_headers(
    anthropic: bool,
    key: Option<&str>,
    extra: Option<&str>,
) -> Vec<(String, String)> {
    let mut h = Vec::new();
    if let Some(k) = key {
        if anthropic {
            h.push(("x-api-key".to_string(), k.to_string()));
            h.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
        } else {
            h.push(("authorization".to_string(), format!("Bearer {k}")));
        }
        if let Some(n) = extra {
            h.push((n.to_string(), k.to_string()));
        }
    }
    h
}

pub(crate) fn as_refs(h: &[(String, String)]) -> Vec<(&str, &str)> {
    h.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
}

impl Provider for OpenAiCompatible {
    async fn chat(
        &self,
        messages: &[Message],
        tools: &[ToolSpec],
    ) -> Result<Assistant, ProviderError> {
        let mut body = json!({
            "model": self.model,
            "max_tokens": self.max_tokens,
            "messages": messages.iter().map(message_json).collect::<Vec<_>>(),
        });
        if !tools.is_empty() {
            body["tools"] = tools
                .iter()
                .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.parameters}}))
                .collect();
        }
        let owned = auth_headers(false, self.key.as_deref(), self.extra_header.as_deref());
        let v = send_chat(
            &self.base_url,
            self.allow_private,
            &as_refs(&owned),
            body,
            false,
        )
        .await?;
        parse_reply(&v)
    }
}

/// Anthropic Messages API (`POST /v1/messages`, tool use). The system prompt is a top-level field, tool results are
/// `tool_result` blocks in a user turn, and the reply is a list of `text` and `tool_use` blocks.
pub struct Anthropic {
    base_url: String,
    model: String,
    key: String,
    allow_private: bool,
    max_tokens: i32,
}

pub const ANTHROPIC_URL: &str = "https://api.anthropic.com";

impl Anthropic {
    pub fn from_settings(r: &Row) -> Result<Self, ApiError> {
        let model = r
            .model
            .clone()
            .ok_or_else(|| ApiError::Unavailable("AI model is not configured".into()))?;
        Ok(Self {
            base_url: r.base_url.clone().unwrap_or_else(|| ANTHROPIC_URL.into()),
            model,
            key: key_of(r)?.ok_or_else(|| key_missing(r))?,
            allow_private: r.allow_private_endpoint,
            max_tokens: r.max_tokens,
        })
    }

    /// A client for a loopback test server.
    #[doc(hidden)]
    pub fn for_test(base_url: String, model: &str) -> Self {
        Self {
            base_url,
            model: model.into(),
            key: "test-key".into(),
            allow_private: true,
            max_tokens: 256,
        }
    }
}

/// Anthropic wants alternating roles: consecutive tool results share one user turn.
fn anthropic_messages(messages: &[Message]) -> (String, Vec<Value>) {
    let mut system = String::new();
    let mut out: Vec<Value> = Vec::new();
    for m in messages {
        match m {
            Message::System(t) => system.push_str(t),
            Message::User(t) => out.push(json!({"role": "user", "content": t})),
            Message::Assistant(a) => {
                let mut blocks = Vec::new();
                if let Some(t) = a.content.as_deref().filter(|t| !t.is_empty()) {
                    blocks.push(json!({"type": "text", "text": t}));
                }
                for c in &a.tool_calls {
                    let input = serde_json::from_str(&c.arguments).unwrap_or_else(|_| json!({}));
                    blocks.push(
                        json!({"type": "tool_use", "id": c.id, "name": c.name, "input": input}),
                    );
                }
                out.push(json!({"role": "assistant", "content": blocks}));
            }
            Message::Tool { call_id, content } => {
                let block =
                    json!({"type": "tool_result", "tool_use_id": call_id, "content": content});
                let prev = out.last_mut().filter(|l| l["role"] == "user");
                match prev.and_then(|l| l["content"].as_array_mut()) {
                    Some(b) if b.iter().all(|x| x["type"] == "tool_result") => b.push(block),
                    _ => out.push(json!({"role": "user", "content": [block]})),
                }
            }
        }
    }
    (system, out)
}

pub(crate) fn parse_anthropic(v: &Value) -> Result<Assistant, ProviderError> {
    let blocks = v["content"]
        .as_array()
        .ok_or_else(|| ProviderError("no content in reply".into()))?;
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for b in blocks {
        match b["type"].as_str() {
            Some("text") => text.push_str(b["text"].as_str().unwrap_or_default()),
            Some("tool_use") => tool_calls.push(ToolCall {
                id: b["id"].as_str().unwrap_or_default().into(),
                name: b["name"].as_str().unwrap_or_default().into(),
                arguments: b["input"].to_string(),
            }),
            _ => {}
        }
    }
    Ok(Assistant {
        content: (!text.is_empty()).then_some(text),
        tool_calls,
        usage: tokens(v, "/usage/input_tokens", "/usage/output_tokens"),
    })
}

impl Provider for Anthropic {
    async fn chat(
        &self,
        messages: &[Message],
        tools: &[ToolSpec],
    ) -> Result<Assistant, ProviderError> {
        let (system, msgs) = anthropic_messages(messages);
        let mut body = json!({
            "model": self.model,
            "max_tokens": self.max_tokens,
            "system": system,
            "messages": msgs,
        });
        if !tools.is_empty() {
            body["tools"] = tools
                .iter()
                .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.parameters}))
                .collect();
        }
        let owned = auth_headers(true, Some(&self.key), None);
        let v = send_json(
            reqwest::Method::POST,
            &self.base_url,
            "/v1/messages",
            &[],
            self.allow_private,
            &as_refs(&owned),
            Some(&body),
            false,
        )
        .await?;
        parse_anthropic(&v)
    }
}

/// A deterministic stand-in for a model, for tests and development only: it turns a few keywords in the question into one
/// `run_report` call and then a fixed sentence. Selected by the server environment variable `ATLAS_AI_FAKE=1`, never by
/// an organisation setting, so a tenant administrator cannot switch it on.
pub struct Fake;

impl Fake {
    /// The report the fake asks for, by keyword: (dataset, dimension, measure).
    fn pick(question: &str) -> Option<(&'static str, &'static str, &'static str)> {
        let q = question.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|x| q.contains(x));
        if has(&["supplier", "purchas", "spend"]) {
            Some(("purchase_orders", "supplier", "spend"))
        } else if has(&["customer", "sales"]) {
            Some(("sales_orders", "customer", "amount"))
        } else if has(&["stock", "warehouse"]) {
            Some(("stock_movements", "warehouse", "net_quantity"))
        } else if has(&["journal", "account", "finance", "ledger"]) {
            Some(("journal_lines", "account", "net"))
        } else {
            None
        }
    }
}

impl Provider for Fake {
    async fn chat(&self, m: &[Message], t: &[ToolSpec]) -> Result<Assistant, ProviderError> {
        let say = |s: &str| Assistant {
            content: Some(s.into()),
            tool_calls: vec![],
            ..Default::default()
        };
        if let Some(Message::Tool { content, .. }) = m.last() {
            return Ok(say(if content.contains("error:") {
                "Test provider: the report could not be run for you (see the steps)."
            } else {
                "Test provider: here is the report I ran. This answer comes from a fixed test script, not a model."
            }));
        }
        let question = m
            .iter()
            .rev()
            .find_map(|x| {
                if let Message::User(q) = x {
                    Some(q.as_str())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        match Fake::pick(question) {
            Some((dataset, dim, measure)) if t.iter().any(|x| x.name == "run_report") => {
                Ok(Assistant {
                    content: None,
                    tool_calls: vec![ToolCall {
                        id: "fake-1".into(),
                        name: "run_report".into(),
                        arguments: json!({"dataset": dataset, "dimensions": [dim], "measures": [measure], "sort": [{"key": measure, "desc": true}], "limit": 10}).to_string(),
                    }], ..Default::default() })
            }
            _ => Ok(say("Test provider: ask about suppliers, customers, stock or accounts.")),
        }
    }
}

/// The provider chosen by the organisation's settings.
pub enum ProviderKind {
    OpenAi(OpenAiCompatible),
    Anthropic(Anthropic),
    Fake(Fake),
}

impl ProviderKind {
    pub fn from_settings(r: &Row) -> Result<Self, ApiError> {
        if std::env::var("ATLAS_AI_FAKE").is_ok_and(|v| v == "1") {
            return Ok(Self::Fake(Fake));
        }
        if r.provider == "anthropic" {
            Anthropic::from_settings(r).map(Self::Anthropic)
        } else {
            // Custom endpoints and every OpenAI-compatible preset.
            OpenAiCompatible::from_settings(r).map(Self::OpenAi)
        }
    }
}

impl Provider for ProviderKind {
    async fn chat(&self, m: &[Message], t: &[ToolSpec]) -> Result<Assistant, ProviderError> {
        match self {
            Self::OpenAi(p) => p.chat(m, t).await,
            Self::Anthropic(p) => p.chat(m, t).await,
            Self::Fake(p) => p.chat(m, t).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn token_usage_is_read_from_both_wire_formats_and_defaults_to_zero() {
        let o = json!({"choices":[{"message":{"content":"x"}}],"usage":{"prompt_tokens":12,"completion_tokens":3}});
        assert_eq!(parse_reply(&o).unwrap().usage, (12, 3));
        let a = json!({"content":[{"type":"text","text":"x"}],"usage":{"input_tokens":7,"output_tokens":2}});
        assert_eq!(parse_anthropic(&a).unwrap().usage, (7, 2));
        let none = json!({"choices":[{"message":{"content":"x"}}]});
        assert_eq!(parse_reply(&none).unwrap().usage, (0, 0));
    }

    fn row(provider: &str, env: Option<&str>) -> Row {
        Row {
            tenant_id: Uuid::nil(),
            api_key_cipher: None,
            extra_header_name: None,
            enabled: true,
            provider: provider.into(),
            base_url: None,
            model: Some("m".into()),
            api_key_env: env.map(Into::into),
            monthly_request_cap: 10,
            allow_private_endpoint: false,
            max_tokens: 128,
            user_hourly_limit: 5,
            price_input_per_m: None,
            price_output_per_m: None,
            connection_name: None,
        }
    }

    #[test]
    fn missing_key_names_the_variable() {
        let Err(ApiError::Unavailable(m)) =
            ProviderKind::from_settings(&row("anthropic", Some("ATLAS_AI_KEY_UNSET_FOR_TEST")))
        else {
            panic!("expected Unavailable");
        };
        assert!(m.contains("ATLAS_AI_KEY_UNSET_FOR_TEST"));
        assert!(ProviderKind::from_settings(&row("anthropic", None)).is_err());
    }
}

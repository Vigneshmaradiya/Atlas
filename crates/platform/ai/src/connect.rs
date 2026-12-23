//! "Connect" and "Test connection" (ADR 0040): ask a provider for its model list with a key, or send one tiny real request.
//! Outbound calls only ever go to a preset's fixed address, or to the custom endpoint the administrator typed, under the
//! same public-address rule as webhooks (a private address or plain http needs the explicit option).
use crate::presets::{preset, Wire};
use crate::provider::{as_refs, auth_headers, parse_anthropic, parse_reply, send_chat, send_json};
use crate::secret::Vault;
use crate::settings::{check_base_url, Row};
use atlas_errors::ApiError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::ToSchema;

const MAX_MODELS: usize = 2000;

/// A secret from a request body. `Debug` and `Serialize` never show it, so it cannot reach a log or a response.
#[derive(Deserialize, Default, Clone)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl utoipa::PartialSchema for Secret {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        <String as utoipa::PartialSchema>::schema()
    }
}
impl utoipa::ToSchema for Secret {}

#[derive(Debug, Serialize, ToSchema, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProbeInput {
    pub provider: String,
    /// Custom endpoints only; a preset always uses its own address.
    pub base_url: Option<String>,
    /// The key to try. Empty or missing uses the key already saved, if the provider and address are unchanged.
    #[serde(default)]
    pub api_key: Option<Secret>,
    #[serde(default)]
    pub allow_private_endpoint: bool,
    pub extra_header_name: Option<String>,
    /// For the connection test: the model to send the request to.
    pub model: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProbeResult {
    pub ok: bool,
    /// What went wrong, in a sentence. Never contains the key.
    pub error: Option<String>,
    pub models: Vec<ModelInfo>,
    /// The start of the model's answer to the test request.
    pub reply: Option<String>,
}

/// Everything needed to call one provider, resolved on the server.
pub struct Target {
    wire: Wire,
    base_url: String,
    models_path: String,
    key: Option<String>,
    extra_header: Option<String>,
    allow_private: bool,
    model: Option<String>,
}

fn bad(m: &str) -> ApiError {
    ApiError::Validation(m.into())
}

/// A header name for the extra key header: letters, digits and hyphens, and not one that would break the request.
pub fn check_header_name(n: &str) -> Result<(), ApiError> {
    const FORBIDDEN: &[&str] = &[
        "host",
        "content-length",
        "content-type",
        "connection",
        "transfer-encoding",
        "te",
        "upgrade",
        "cookie",
        "proxy-authorization",
        "authorization",
        "accept",
        "accept-encoding",
        "user-agent",
    ];
    let ok = (1..=64).contains(&n.len())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !FORBIDDEN.contains(&n.to_ascii_lowercase().as_str());
    if ok {
        Ok(())
    } else {
        Err(bad("extra header name: letters, digits and hyphens only, and not a standard header such as Authorization"))
    }
}

/// A pasted key: one token, no spaces or control characters (it becomes a header value).
pub fn check_key(k: &str) -> Result<&str, ApiError> {
    let k = k.trim();
    if k.len() < 8
        || k.len() > 512
        || k.chars()
            .any(|c| c.is_whitespace() || c.is_control() || !c.is_ascii())
    {
        return Err(bad(
            "the key looks wrong: it must be 8 to 512 characters with no spaces",
        ));
    }
    Ok(k)
}

/// Builds the call from the form and the saved row (`saved`, read by the caller). The saved key is reused only when the
/// provider, address and extra header are unchanged, so a stored key can never be sent to an address typed later.
///
/// Connect and Test return provider content to the administrator, so a private-network or plain-http address is only
/// reachable when the operator allows it (`private_ok`, from `ATLAS_AI_ALLOW_PRIVATE=1`); chat is not affected.
pub fn target(
    i: &ProbeInput,
    saved: Option<&Row>,
    need_model: bool,
    private_ok: bool,
) -> Result<Target, ApiError> {
    let custom = crate::presets::is_custom(&i.provider);
    if custom && i.allow_private_endpoint && !private_ok {
        return Err(bad("Connect and Test cannot reach a private-network or plain http address unless the server sets ATLAS_AI_ALLOW_PRIVATE=1. You can still type the model id and save."));
    }
    let p = preset(&i.provider);
    if p.is_none() && !custom {
        return Err(bad("unknown provider"));
    }
    let blank = |s: &Option<String>| {
        s.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let url = if custom { blank(&i.base_url) } else { None };
    let extra = if custom {
        blank(&i.extra_header_name)
    } else {
        None
    };
    if let Some(n) = &extra {
        check_header_name(n)?;
    }
    if custom {
        let u = url
            .as_deref()
            .ok_or_else(|| bad("enter the endpoint first"))?;
        check_base_url(u, i.allow_private_endpoint)?;
    }
    let same = saved.is_some_and(|r| {
        r.provider == i.provider
            && (!custom
                || (r.base_url.as_deref().map(|u| u.trim_end_matches('/'))
                    == url.as_deref().map(|u| u.trim_end_matches('/'))
                    && r.extra_header_name == extra))
    });
    let typed = i
        .api_key
        .as_ref()
        .map(|k| k.0.trim())
        .filter(|k| !k.is_empty());
    let key = match (typed, saved.filter(|_| same)) {
        (Some(k), _) => Some(check_key(k)?.to_string()),
        (None, Some(r)) => crate::provider::key_of(r)?,
        (None, None) => None,
    };
    if key.is_none() && !custom {
        return Err(bad("paste the API key first"));
    }
    let model = blank(&i.model);
    if need_model && model.is_none() {
        return Err(bad("choose or type a model first"));
    }
    Ok(match p {
        Some(p) => Target {
            wire: p.wire,
            base_url: p.base_url.into(),
            models_path: p.models_path.into(),
            key,
            extra_header: None,
            allow_private: false,
            model,
        },
        None => Target {
            wire: Wire::OpenAi,
            base_url: url.unwrap_or_default(),
            models_path: "/models".into(),
            key,
            extra_header: extra,
            allow_private: i.allow_private_endpoint,
            model,
        },
    })
}

/// Model ids from a list reply. Accepts `{"data": [...]}` (OpenAI, Anthropic, Mistral, Groq, OpenRouter, Ollama, vLLM),
/// `{"models": [...]}` and a bare array (Together, Mistral's own example); items are objects with `id` or plain strings.
pub fn parse_models(v: &Value) -> Vec<ModelInfo> {
    let items = v
        .get("data")
        .or_else(|| v.get("models"))
        .unwrap_or(v)
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut out: Vec<ModelInfo> = Vec::new();
    for it in items {
        let id = it.as_str().or_else(|| it.get("id").and_then(Value::as_str));
        let Some(id) = id
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control))
        else {
            continue;
        };
        if out.iter().any(|m| m.id == id) {
            continue;
        }
        let name = ["display_name", "name"]
            .iter()
            .find_map(|k| it.get(k).and_then(Value::as_str))
            .filter(|n| *n != id && n.len() <= 200)
            .map(String::from);
        out.push(ModelInfo {
            id: id.into(),
            name,
        });
        if out.len() >= MAX_MODELS {
            break;
        }
    }
    out
}

impl Target {
    fn headers(&self) -> Vec<(String, String)> {
        auth_headers(
            self.wire == Wire::Anthropic,
            self.key.as_deref(),
            self.extra_header.as_deref(),
        )
    }

    /// The model list. Anthropic's is paged (`has_more`, `last_id`): up to 5 pages of 1000.
    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, String> {
        let owned = self.headers();
        let mut all: Vec<ModelInfo> = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..5 {
            let mut q: Vec<(&str, &str)> = Vec::new();
            if self.wire == Wire::Anthropic {
                q.push(("limit", "1000"));
            }
            if let Some(a) = &after {
                q.push(("after_id", a));
            }
            let v = send_json(
                reqwest::Method::GET,
                &self.base_url,
                &self.models_path,
                &q,
                self.allow_private,
                &as_refs(&owned),
                None,
                true,
            )
            .await
            .map_err(|e| e.0)?;
            for m in parse_models(&v) {
                if !all.iter().any(|x| x.id == m.id) {
                    all.push(m);
                }
            }
            let more = self.wire == Wire::Anthropic && v["has_more"].as_bool() == Some(true);
            after = v["last_id"].as_str().map(String::from);
            if !more || after.is_none() || all.len() >= MAX_MODELS {
                break;
            }
        }
        Ok(all)
    }

    /// One tiny real chat request. Returns the start of the answer.
    pub async fn test_chat(&self) -> Result<String, String> {
        let model = self.model.as_deref().unwrap_or_default();
        let owned = self.headers();
        let msg = json!([{"role": "user", "content": "Reply with the single word OK."}]);
        let path = match self.wire {
            Wire::Anthropic => "/v1/messages",
            Wire::OpenAi => "/chat/completions",
        };
        // Room for a model that thinks before it answers: a 16-token limit leaves a reasoning model with no visible reply.
        let body = json!({"model": model, "max_tokens": 256, "messages": msg});
        let v = match self.wire {
            Wire::OpenAi => {
                send_chat(
                    &self.base_url,
                    self.allow_private,
                    &as_refs(&owned),
                    body,
                    true,
                )
                .await
            }
            Wire::Anthropic => {
                send_json(
                    reqwest::Method::POST,
                    &self.base_url,
                    path,
                    &[],
                    self.allow_private,
                    &as_refs(&owned),
                    Some(&body),
                    true,
                )
                .await
            }
        }
        .map_err(|e| e.0)?;
        let a = match self.wire {
            Wire::Anthropic => parse_anthropic(&v),
            Wire::OpenAi => parse_reply(&v),
        }
        .map_err(|e| e.0)?;
        Ok(a.content.unwrap_or_default().chars().take(80).collect())
    }
}

/// Decrypts nothing and returns nothing secret: whether a stored key can be opened with the server secret.
pub fn stored_key_opens(r: &Row) -> bool {
    r.api_key_cipher.as_deref().is_some_and(|c| {
        Vault::from_env()
            .and_then(|v| v.open(r.tenant_id, c))
            .is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A loopback server: `reply(request text)` gives (status, body); every raw request is recorded.
    async fn serve(
        reply: impl Fn(&str) -> (u16, String) + Send + Sync + 'static,
    ) -> (u16, Arc<Mutex<Vec<String>>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let mut buf = vec![0u8; 65536];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, body) = reply(&req);
                log.lock().unwrap().push(req);
                let _ = s.write_all(format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        (port, seen)
    }

    fn local(wire: Wire, port: u16, key: Option<&str>) -> Target {
        Target {
            wire,
            base_url: format!("http://127.0.0.1:{port}"),
            models_path: if wire == Wire::Anthropic {
                "/v1/models"
            } else {
                "/models"
            }
            .into(),
            key: key.map(Into::into),
            extra_header: None,
            allow_private: true,
            model: Some("m1".into()),
        }
    }

    #[test]
    fn every_provider_shape_of_a_model_list_parses() {
        let ids = |v: Value| {
            parse_models(&v)
                .into_iter()
                .map(|m| m.id)
                .collect::<Vec<_>>()
        };
        // OpenAI, Mistral, Groq, OpenRouter, Ollama, vLLM: {"data": [{"id": ..}]}.
        assert_eq!(
            ids(
                json!({"object": "list", "data": [{"id": "gpt-x"}, {"id": "gpt-y", "object": "model"}]})
            ),
            ["gpt-x", "gpt-y"]
        );
        // Together and Mistral's own example: a bare array.
        assert_eq!(ids(json!([{"id": "a/b"}, {"id": "c/d"}])), ["a/b", "c/d"]);
        // Plain strings and a "models" wrapper; duplicates, blanks, control characters and over-long ids are dropped.
        assert_eq!(
            ids(json!({"models": ["x", "x", " ", "y\nz", "ok"]})),
            ["x", "ok"]
        );
        assert!(ids(json!({"id": "not-a-list"})).is_empty());
        assert!(ids(json!(null)).is_empty());
        assert!(ids(json!([{"id": "a".repeat(201)}])).is_empty());
        // Anthropic: display_name is the label.
        let m = parse_models(
            &json!({"data": [{"type": "model", "id": "claude-x", "display_name": "Claude X"}], "has_more": false}),
        );
        assert_eq!(
            m,
            [ModelInfo {
                id: "claude-x".into(),
                name: Some("Claude X".into())
            }]
        );
    }

    #[tokio::test]
    async fn anthropic_list_follows_pages_and_sends_its_headers() {
        let (port, seen) = serve(|req| {
            if req.contains("after_id=m2") {
                (200, r#"{"data":[{"id":"m3","display_name":"Three"}],"has_more":false,"last_id":"m3"}"#.into())
            } else {
                (200, r#"{"data":[{"id":"m1"},{"id":"m2"}],"has_more":true,"last_id":"m2"}"#.into())
            }
        })
        .await;
        let ms = local(Wire::Anthropic, port, Some("sk-ant-test-key"))
            .list_models()
            .await
            .unwrap();
        assert_eq!(
            ms.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["m1", "m2", "m3"]
        );
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        let first = reqs[0].to_lowercase();
        assert!(first.starts_with("get /v1/models?limit=1000"));
        assert!(
            first.contains("x-api-key: sk-ant-test-key")
                && first.contains("anthropic-version: 2023-06-01")
        );
        assert!(!first.contains("authorization"));
    }

    #[tokio::test]
    async fn a_rejected_key_is_reported_without_echoing_the_key() {
        let (port, _) = serve(|_| {
            (
                401,
                r#"{"error":{"message":"Incorrect API key provided: bad-key-123456"}}"#.into(),
            )
        })
        .await;
        let e = local(Wire::OpenAi, port, Some("bad-key-123456"))
            .list_models()
            .await
            .unwrap_err();
        assert!(e.contains("rejected the key") && e.contains("401"), "{e}");
        assert!(!e.contains("bad-key-123456"), "{e}");
        // No list endpoint: a hint, not a crash. A non-JSON reply: an error, not a panic.
        let (port, _) = serve(|_| (404, "not here".into())).await;
        let e = local(Wire::OpenAi, port, None)
            .list_models()
            .await
            .unwrap_err();
        assert!(e.contains("404"), "{e}");
        let (port, _) = serve(|_| (200, "<html>".into())).await;
        assert!(local(Wire::OpenAi, port, None).list_models().await.is_err());
    }

    #[tokio::test]
    async fn the_connection_test_sends_a_tiny_real_request_and_reads_the_answer() {
        let (port, seen) = serve(|req| {
            if req.contains("\"model\":\"m1\"") {
                (200, r#"{"choices":[{"message":{"content":"OK"}}]}"#.into())
            } else {
                (404, r#"{"error":{"message":"model not found"}}"#.into())
            }
        })
        .await;
        let mut t = local(Wire::OpenAi, port, Some("good-key-123"));
        t.base_url.push_str("/v1");
        t.extra_header = Some("api-key".into());
        assert_eq!(t.test_chat().await.unwrap(), "OK");
        let req = seen.lock().unwrap()[0].to_lowercase();
        assert!(req.starts_with("post /v1/chat/completions") && req.contains("\"max_tokens\":256"));
        assert!(
            req.contains("authorization: bearer good-key-123")
                && req.contains("api-key: good-key-123")
        );
        t.model = Some("nope".into());
        let e = t.test_chat().await.unwrap_err();
        assert!(e.contains("model not found") && e.contains("404"), "{e}");
    }

    #[tokio::test]
    async fn the_token_limit_name_adapts_to_what_the_model_accepts() {
        // A model that wants the new name: the first try is refused, the retry carries `max_completion_tokens`.
        let (port, seen) = serve(|req| {
            if req.contains("\"max_tokens\"") {
                (400, r#"{"error":{"message":"Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead."}}"#.into())
            } else {
                (200, r#"{"choices":[{"message":{"content":"OK"}}]}"#.into())
            }
        })
        .await;
        let mut t = local(Wire::OpenAi, port, Some("k-123456"));
        t.base_url.push_str("/v1");
        assert_eq!(t.test_chat().await.unwrap(), "OK");
        let reqs = seen.lock().unwrap().clone();
        assert_eq!(reqs.len(), 2);
        assert!(
            reqs[1].contains("\"max_completion_tokens\":256")
                && !reqs[1].contains("\"max_tokens\"")
        );

        // A server that only knows the old name is never sent the new one (and a real refusal is not retried forever).
        let (port, seen) = serve(|req| {
            if req.contains("max_completion_tokens") {
                (
                    400,
                    r#"{"error":{"message":"unknown field max_completion_tokens"}}"#.into(),
                )
            } else {
                (200, r#"{"choices":[{"message":{"content":"OK"}}]}"#.into())
            }
        })
        .await;
        let mut t = local(Wire::OpenAi, port, None);
        t.base_url.push_str("/v1");
        assert_eq!(t.test_chat().await.unwrap(), "OK");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (port, seen) = serve(|_| (400, r#"{"error":{"message":"bad request"}}"#.into())).await;
        let mut t = local(Wire::OpenAi, port, None);
        t.base_url.push_str("/v1");
        assert!(t.test_chat().await.is_err());
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_reasoning_model_that_refuses_tools_at_its_default_effort_is_asked_for_less() {
        // First "none" is unsupported by this model, then "minimal" works: the ladder is walked, once each.
        let (port, seen) = serve(|req| {
            if req.contains("\"reasoning_effort\":\"minimal\"") {
                (200, r#"{"choices":[{"message":{"content":"OK"}}]}"#.into())
            } else {
                (400, r#"{"error":{"message":"On this model, function tools conflict with the default 'reasoning_effort' in Chat Completions."}}"#.into())
            }
        })
        .await;
        let t = local(Wire::OpenAi, port, None);
        let body = json!({"model": "m", "max_tokens": 64, "messages": [], "tools": []});
        let v = send_chat(&format!("{}/v1", t.base_url), true, &[], body, false)
            .await
            .unwrap();
        assert_eq!(v["choices"][0]["message"]["content"], "OK");
        let reqs = seen.lock().unwrap().clone();
        assert_eq!(reqs.len(), 3);
        assert!(
            reqs[1].contains("\"reasoning_effort\":\"none\"")
                && reqs[2].contains("\"reasoning_effort\":\"minimal\"")
        );
    }

    fn probe(provider: &str, url: Option<&str>, key: Option<&str>, private: bool) -> ProbeInput {
        ProbeInput {
            provider: provider.into(),
            base_url: url.map(Into::into),
            api_key: key.map(|k| Secret(k.into())),
            allow_private_endpoint: private,
            extra_header_name: None,
            model: None,
        }
    }

    #[test]
    fn a_preset_ignores_any_address_in_the_request_and_needs_a_key() {
        let t = target(
            &probe(
                "openai",
                Some("http://127.0.0.1:9/evil"),
                Some("sk-test-12345"),
                true,
            ),
            None,
            false,
            true,
        )
        .unwrap();
        assert_eq!(t.base_url, "https://api.openai.com/v1");
        assert!(!t.allow_private);
        assert!(target(&probe("openai", None, None, false), None, false, true).is_err());
        assert!(target(
            &probe("nope", None, Some("sk-test-12345"), false),
            None,
            false,
            true
        )
        .is_err());
        // Every preset has an https address.
        for p in crate::presets::PRESETS {
            assert!(
                p.base_url.starts_with("https://") && !p.base_url.ends_with('/'),
                "{}",
                p.id
            );
        }
    }

    #[test]
    fn a_custom_endpoint_follows_the_webhook_address_rule() {
        let ok = |url: &str, private: bool| {
            target(
                &probe("openai_compatible", Some(url), None, private),
                None,
                false,
                true,
            )
            .is_ok()
        };
        assert!(ok("https://models.example.com/v1", false));
        assert!(
            !ok("http://127.0.0.1:11434/v1", false),
            "plain http needs the private option"
        );
        assert!(ok("http://127.0.0.1:11434/v1", true));
        assert!(
            !ok("https://user:pw@models.example.com/v1", false),
            "no credentials in the address"
        );
        assert!(!ok("ftp://models.example.com", true));
        assert!(
            !target(&probe("local", None, None, true), None, false, true).is_ok(),
            "an endpoint is required"
        );
        // A key with a space or a newline would split the header.
        assert!(target(
            &probe("local", Some("http://x"), Some("abc def ghi"), true),
            None,
            false,
            true
        )
        .is_err());
        assert!(target(
            &probe("local", Some("http://x"), Some("abcdefgh\nX: y"), true),
            None,
            false,
            true
        )
        .is_err());
        for h in ["Authorization", "Host", "x y", "a:b", ""] {
            assert!(check_header_name(h).is_err(), "{h}");
        }
        assert!(check_header_name("api-key").is_ok());
    }

    #[tokio::test]
    async fn a_public_name_that_resolves_to_a_private_address_is_refused_at_connection_time() {
        // https passes the form check, the address check at connection time refuses 127.0.0.1 unless allowed.
        let t = target(
            &probe(
                "openai_compatible",
                Some("https://localhost:9/v1"),
                None,
                false,
            ),
            None,
            false,
            true,
        )
        .unwrap();
        let e = t.list_models().await.unwrap_err();
        assert!(e.contains("non-public"), "{e}");
    }

    #[test]
    fn a_private_or_plain_http_address_needs_the_operator_for_connect_and_test() {
        let p = probe("local", Some("http://127.0.0.1:11434/v1"), None, true);
        // The organisation's own box is not enough: connect and test show provider content to the administrator.
        let ApiError::Validation(m) = target(&p, None, false, false).err().unwrap() else {
            panic!("expected a validation error")
        };
        assert!(m.contains("ATLAS_AI_ALLOW_PRIVATE"), "{m}");
        assert!(target(&p, None, false, true).is_ok());
        // A public https endpoint needs neither.
        assert!(target(
            &probe("local", Some("https://models.example.com/v1"), None, false),
            None,
            false,
            false
        )
        .is_ok());
    }

    #[test]
    fn the_secret_type_never_prints_itself() {
        let p = probe("openai", None, Some("sk-test-12345"), false);
        assert!(!format!("{p:?}").contains("sk-test"));
    }
}

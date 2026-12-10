//! HTTP layer for AI stage 0 (ADR 0030). AI is off per organisation until an administrator (`ai.settings`) switches it on.
//! The tools are read-only calls to the same domain functions the list and get endpoints use, run with the caller's own
//! permissions inside the caller's tenant transaction. Nothing here writes business data.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::ApiJson;
use crate::system::ErrorBody;
use atlas_ai::{Answer, OpenAiCompatible, Settings, SettingsInput, ToolRunner, ToolSpec};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use axum::{extract::State, Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

/// The read tools: (tool name, OpenAPI operation id it is generated from, permission the endpoint needs).
/// New operations are not exposed to AI until added here, in a reviewed change.
const READ_TOOLS: &[(&str, &str, &str)] = &[
    ("list_products", "list_products", "product.read"),
    ("get_product", "get_product", "product.read"),
    ("list_customers", "list_customers", "customer.read"),
    ("list_suppliers", "list_suppliers", "supplier.read"),
    ("stock_balances", "balances", "stock.read"),
];

/// Write operations that must never become AI tools, even as proposals (ADR 0030 section 3).
const NEVER: &[&str] = &[
    "approve",
    "post",
    "pay",
    "reverse",
    "role",
    "polic",
    "permission",
    "user",
    "ai_",
    "module",
];

#[derive(Serialize, ToSchema)]
pub struct AiStatus {
    /// AI is switched on for the organisation and the caller holds `ai.use`.
    pub available: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ToolInfo {
    pub name: String,
    /// `read` runs under the caller's permissions; `write` is never run directly.
    pub kind: String,
    /// `available`, or `proposal only, not implemented`.
    pub status: String,
    pub operation_id: String,
    pub description: String,
    pub permission: Option<String>,
    /// JSON Schema of the arguments, generated from the OpenAPI operation.
    pub input_schema: Value,
}

#[derive(Deserialize, ToSchema)]
pub struct AskInput {
    /// The question, 1 to 2000 characters.
    pub question: String,
}

/// Arguments object schema from an operation's parameters.
fn schema_of(op: &Value) -> Value {
    let (mut props, mut required) = (serde_json::Map::new(), Vec::new());
    for p in op["parameters"].as_array().into_iter().flatten() {
        let Some(name) = p["name"].as_str() else {
            continue;
        };
        let mut s = p["schema"].clone();
        if let (Some(o), Some(d)) = (s.as_object_mut(), p["description"].as_str()) {
            o.insert("description".into(), d.into());
        }
        props.insert(name.into(), s);
        if p["required"].as_bool() == Some(true) {
            required.push(name.to_string());
        }
    }
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

/// The catalogue, generated from the OpenAPI contract.
fn catalogue() -> Vec<ToolInfo> {
    let doc = serde_json::to_value(crate::ApiDoc::openapi()).unwrap_or_default();
    let (mut reads, mut writes) = (Vec::new(), Vec::new());
    for (_, item) in doc["paths"].as_object().into_iter().flatten() {
        for (method, op) in item.as_object().into_iter().flatten() {
            let id = op["operationId"].as_str().unwrap_or_default();
            if let Some((name, _, perm)) = READ_TOOLS.iter().find(|t| t.1 == id && method == "get")
            {
                reads.push(ToolInfo {
                    name: name.to_string(),
                    kind: "read".into(),
                    status: "available".into(),
                    operation_id: id.into(),
                    description: op["description"]
                        .as_str()
                        .or(op["summary"].as_str())
                        .unwrap_or_default()
                        .into(),
                    permission: Some(perm.to_string()),
                    input_schema: schema_of(op),
                });
            } else if method != "get"
                && id.starts_with("create_")
                && !NEVER.iter().any(|n| id.contains(n))
            {
                writes.push(ToolInfo {
                    name: id.into(),
                    kind: "write".into(),
                    status: "proposal only, not implemented".into(),
                    operation_id: id.into(),
                    description: op["description"]
                        .as_str()
                        .or(op["summary"].as_str())
                        .unwrap_or_default()
                        .into(),
                    permission: None,
                    input_schema: Value::Null,
                });
            }
        }
    }
    reads.sort_by(|a, b| a.name.cmp(&b.name));
    writes.sort_by(|a, b| a.name.cmp(&b.name));
    reads.extend(writes);
    reads
}

/// Runs the read tools as one signed-in user.
pub struct UserTools<'a> {
    pub pool: &'a PgPool,
    pub user: &'a AuthUser,
}

#[derive(Deserialize)]
struct IdArg {
    id: Uuid,
}

fn args<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, ApiError> {
    serde_json::from_value(v).map_err(|e| ApiError::Validation(format!("invalid arguments: {e}")))
}

impl ToolRunner for UserTools<'_> {
    fn specs(&self) -> Vec<ToolSpec> {
        catalogue()
            .into_iter()
            .filter(|t| {
                t.kind == "read"
                    && t.permission
                        .as_deref()
                        .is_some_and(|p| self.user.require(p, Scope::Tenant).is_ok())
            })
            .map(|t| ToolSpec {
                name: t.name,
                description: t.description,
                parameters: t.input_schema,
            })
            .collect()
    }

    async fn run(&self, name: &str, a: Value) -> Result<Value, ApiError> {
        // Only the allowlist, and only what this user's permissions allow: the same check the endpoint makes.
        let (_, _, perm) = READ_TOOLS
            .iter()
            .find(|t| t.0 == name)
            .ok_or(ApiError::Forbidden)?;
        self.user.require(perm, Scope::Tenant)?;
        let mut tx = atlas_database::begin_tenant(self.pool, self.user.tenant_id).await?;
        let c = &mut *tx;
        let out = match name {
            "list_products" => {
                serde_json::to_value(atlas_master_data::list_products(c, &args(a)?).await?)
            }
            "get_product" => {
                serde_json::to_value(atlas_master_data::get_product(c, args::<IdArg>(a)?.id).await?)
            }
            "list_customers" => {
                serde_json::to_value(atlas_master_data::customers::list(c, &args(a)?).await?)
            }
            "list_suppliers" => {
                serde_json::to_value(atlas_master_data::list_suppliers(c, &args(a)?).await?)
            }
            "stock_balances" => {
                serde_json::to_value(atlas_inventory::list_balances(c, &args(a)?).await?)
            }
            _ => return Err(ApiError::Forbidden),
        };
        out.map_err(ApiError::internal)
    }
}

/// The organisation's AI settings. The key itself is never stored or returned. Needs `ai.settings`.
#[utoipa::path(get, path = "/ai/settings", operation_id = "get_ai_settings", security(("bearer" = [])), responses(
    (status = 200, body = Settings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_settings(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Settings>, ApiError> {
    user.require("ai.settings", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_ai::get_settings(&mut tx).await?))
}

/// Switches AI on or off and sets the provider. Off by default. Needs `ai.settings`.
#[utoipa::path(put, path = "/ai/settings", operation_id = "put_ai_settings", security(("bearer" = [])), request_body = SettingsInput, responses(
    (status = 200, body = Settings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<SettingsInput>,
) -> Result<Json<Settings>, ApiError> {
    user.authorize(&s, &rid.0, "ai.settings", Scope::Tenant, "ai.settings")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let out = atlas_ai::put_settings(&mut tx, &actor, body).await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// Whether the shell should offer the assistant: AI is on for the organisation and the caller holds `ai.use`.
#[utoipa::path(get, path = "/ai/status", operation_id = "get_ai_status", security(("bearer" = [])), responses(
    (status = 200, body = AiStatus), (status = 401, body = ErrorBody)))]
pub async fn status(State(s): State<AppState>, user: AuthUser) -> Result<Json<AiStatus>, ApiError> {
    if user.require("ai.use", Scope::Tenant).is_err() {
        return Ok(Json(AiStatus { available: false }));
    }
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(AiStatus {
        available: atlas_ai::get_settings(&mut tx).await?.enabled,
    }))
}

/// The tool catalogue, generated from the OpenAPI contract: read tools the assistant can run, and write operations
/// listed as `proposal only, not implemented`. Approve, post, pay, reverse and role or policy changes never appear.
/// Needs `ai.use`.
#[utoipa::path(get, path = "/ai/tools", operation_id = "list_ai_tools", security(("bearer" = [])), responses(
    (status = 200, body = Vec<ToolInfo>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn tools(user: AuthUser) -> Result<Json<Vec<ToolInfo>>, ApiError> {
    user.require("ai.use", Scope::Tenant)?;
    Ok(Json(catalogue()))
}

/// Answers a question in plain language using only the read tools, with the caller's own permissions. Refused unless AI
/// is enabled for the organisation and the monthly request limit is not reached. Needs `ai.use`.
#[utoipa::path(post, path = "/ai/ask", operation_id = "ask_ai", security(("bearer" = [])), request_body = AskInput, responses(
    (status = 200, body = Answer), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody),
    (status = 422, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn ask(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<AskInput>,
) -> Result<Json<Answer>, ApiError> {
    user.authorize(&s, &rid.0, "ai.use", Scope::Tenant, "ai.ask")
        .await?;
    let tools = UserTools {
        pool: &s.pool,
        user: &user,
    };
    let answer = atlas_ai::ask(
        &s.pool,
        user.tenant_id,
        user.user_id,
        &rid.0,
        &body.question,
        &tools,
        OpenAiCompatible::from_settings,
    )
    .await?;
    Ok(Json(answer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_ai::{Assistant, Message, Provider, ProviderError, ToolCall};
    use std::sync::Mutex;

    fn user(tenant: Uuid, id: Uuid, perms: &[&str]) -> AuthUser {
        AuthUser {
            user_id: id,
            tenant_id: tenant,
            permissions: perms.iter().map(|p| p.to_string()).collect(),
        }
    }

    /// A tenant with one user and one product named `sku`.
    async fn tenant(pool: &PgPool, name: &str, sku: &str) -> (Uuid, Uuid) {
        let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
        let u: Uuid = sqlx::query_scalar(
            "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
        )
        .bind(t)
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
        let actor = Actor {
            user_id: u,
            request_id: "t",
        };
        let mut tx = atlas_database::begin_tenant(pool, t).await.unwrap();
        let unit = atlas_master_data::create_unit(
            &mut tx,
            &actor,
            atlas_master_data::NewUnit {
                code: "KG".into(),
                name: "Kg".into(),
            },
        )
        .await
        .unwrap();
        atlas_master_data::create_product(
            &mut tx,
            &actor,
            atlas_master_data::NewProduct {
                extensions: None,
                sku: sku.into(),
                name: sku.into(),
                unit_id: unit.id,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (t, u)
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn tools_use_the_callers_permissions_and_tenant(pool: PgPool) {
        let (ta, ua) = tenant(&pool, "A", "SKU-A").await;
        let (tb, ub) = tenant(&pool, "B", "SKU-B").await;
        let allowed = user(ta, ua, &["product.read"]);
        let out = UserTools {
            pool: &pool,
            user: &allowed,
        }
        .run("list_products", json!({}))
        .await
        .unwrap();
        let text = out.to_string();
        // RLS: tenant B's product is invisible even though the same tool is asked.
        assert!(text.contains("SKU-A") && !text.contains("SKU-B"));
        // No permission: refused exactly as the endpoint would, and no data.
        let denied = user(tb, ub, &["customer.read"]);
        let r = UserTools {
            pool: &pool,
            user: &denied,
        };
        assert!(matches!(
            r.run("list_products", json!({})).await,
            Err(ApiError::Forbidden)
        ));
        // Not on the allowlist: refused, whatever the permissions.
        let admin = user(tb, ub, &["*", "journal.post", "purchase_order.approve"]);
        for n in [
            "approve_purchase_order",
            "post_entry",
            "put_ai_settings",
            "create_product",
        ] {
            assert!(
                matches!(
                    UserTools {
                        pool: &pool,
                        user: &admin
                    }
                    .run(n, json!({}))
                    .await,
                    Err(ApiError::Forbidden)
                ),
                "{n}"
            );
        }
        // The model is only offered the tools its user may use.
        assert_eq!(
            r.specs()
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["list_customers"]
        );
    }

    #[test]
    fn catalogue_matches_the_allowlist_and_hides_forbidden_operations() {
        let c = catalogue();
        let reads: Vec<_> = c
            .iter()
            .filter(|t| t.kind == "read")
            .map(|t| t.name.as_str())
            .collect();
        let mut want: Vec<_> = READ_TOOLS.iter().map(|t| t.0).collect();
        want.sort();
        assert_eq!(reads, want);
        assert!(c
            .iter()
            .filter(|t| t.kind == "write")
            .all(|t| t.status == "proposal only, not implemented"));
        for t in &c {
            for bad in [
                "approve",
                "post_",
                "payment",
                "role",
                "polic",
                "user",
                "ai_settings",
            ] {
                assert!(
                    !t.operation_id.contains(bad),
                    "{} must not be listed",
                    t.operation_id
                );
            }
        }
        let p = c.iter().find(|t| t.name == "get_product").unwrap();
        assert_eq!(p.input_schema["required"], json!(["id"]));
    }

    /// Asks for a product list, then repeats back what the tool returned.
    struct Scripted(Mutex<Vec<Message>>);
    impl Provider for Scripted {
        async fn chat(&self, m: &[Message], _: &[ToolSpec]) -> Result<Assistant, ProviderError> {
            *self.0.lock().unwrap() = m.to_vec();
            Ok(match m.last() {
                Some(Message::Tool { content, .. }) => Assistant {
                    content: Some(content.clone()),
                    tool_calls: vec![],
                },
                _ => Assistant {
                    content: None,
                    tool_calls: vec![ToolCall {
                        id: "1".into(),
                        name: "list_products".into(),
                        arguments: "{}".into(),
                    }],
                },
            })
        }
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn ask_cannot_leak_data_the_user_may_not_read(pool: PgPool) {
        let (t, u) = tenant(&pool, "A", "SECRET-SKU").await;
        sqlx::query("INSERT INTO ai_settings (tenant_id, enabled, provider, base_url, model) VALUES ($1, true, 'local', 'http://x', 'm')").bind(t).execute(&pool).await.unwrap();
        for (perms, leaks) in [
            (&["product.read"][..], true),
            (&["customer.read"][..], false),
        ] {
            let me = user(t, u, perms);
            let tools = UserTools {
                pool: &pool,
                user: &me,
            };
            let a = atlas_ai::ask(&pool, t, u, "r", "what products?", &tools, |_| {
                Ok(Scripted(Mutex::new(vec![])))
            })
            .await
            .unwrap();
            assert_eq!(a.answer.contains("SECRET-SKU"), leaks);
        }
    }
}

//! What the AI used: tokens per model call (an `ai.usage` audit row each) and a cost estimate from the prices an admin entered
//! per model (falling back to the default price in the AI settings). Cost arithmetic is `numeric` in Postgres and travels as
//! text: never a float.

use crate::settings::price_text;
use atlas_audit::{record, Actor, Entry};
use atlas_errors::ApiError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageRow {
    /// What the row is: a day (YYYY-MM-DD), a person, a model or a connection.
    pub label: String,
    /// What to filter by for this row: the day, the person's id, the model, or the connection name.
    pub key: String,
    /// Calls to the provider (one question can take several).
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    /// Estimated, in the currency the prices were entered in; counts only the calls that have a price.
    pub cost: Option<String>,
    /// Calls with no price (neither for the model nor a default), so the cost above leaves them out.
    pub unpriced_calls: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageReport {
    pub days: i32,
    /// Questions asked in the period (all people and models; not narrowed by the filters).
    pub requests: i64,
    pub totals: UsageRow,
    pub by_day: Vec<UsageRow>,
    pub by_person: Vec<UsageRow>,
    pub by_model: Vec<UsageRow>,
    /// The provider connection (its name, else the provider) each call went through.
    pub by_connection: Vec<UsageRow>,
}

#[derive(sqlx::FromRow)]
struct Raw {
    dim: String,
    label: String,
    key: String,
    calls: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost: Option<String>,
    unpriced: i64,
}

impl From<Raw> for UsageRow {
    fn from(r: Raw) -> Self {
        Self {
            label: r.label,
            key: r.key,
            calls: r.calls,
            input_tokens: r.input_tokens,
            output_tokens: r.output_tokens,
            cost: r.cost,
            unpriced_calls: r.unpriced,
        }
    }
}

/// The report for the last `days` days (1 to 366), optionally for one person and/or one model. Needs a tenant connection; the
/// caller checks the permission.
pub async fn report(
    c: &mut PgConnection,
    days: i32,
    person: Option<Uuid>,
    model: Option<&str>,
) -> Result<UsageReport, ApiError> {
    if !(1..=366).contains(&days) {
        return Err(ApiError::Validation("days must be 1 to 366".into()));
    }
    // One static query: every call with its price, then the same rows grouped four ways and in total.
    let rows: Vec<Raw> = sqlx::query_as(
        "WITH c AS (
           SELECT a.created_at::date AS day, a.actor_user_id AS uid,
                  COALESCE(a.metadata->>'model', 'unknown') AS model,
                  COALESCE(a.metadata->>'connection', a.metadata->>'provider', 'Not recorded') AS conn,
                  COALESCE((a.metadata->>'input_tokens')::bigint, 0) AS i, COALESCE((a.metadata->>'output_tokens')::bigint, 0) AS o,
                  COALESCE(p.price_input_per_m, s.price_input_per_m) AS pi, COALESCE(p.price_output_per_m, s.price_output_per_m) AS po
           FROM audit_logs a
           LEFT JOIN ai_model_prices p ON p.model = COALESCE(a.metadata->>'model', 'unknown')
           LEFT JOIN ai_settings s ON true
           WHERE a.actor_kind = 'ai' AND a.action = 'ai.usage' AND a.created_at >= now() - make_interval(days => $1)
             AND ($2::uuid IS NULL OR a.actor_user_id = $2) AND ($3::text IS NULL OR a.metadata->>'model' = $3)
         ), k AS (
           SELECT *, CASE WHEN pi IS NULL OR po IS NULL THEN NULL ELSE (i * pi + o * po) / 1000000 END AS cost FROM c
         )
         SELECT dim, label, key, calls::bigint AS calls, input_tokens::bigint AS input_tokens, output_tokens::bigint AS output_tokens, round(cost, 4)::text AS cost, unpriced::bigint AS unpriced FROM (
           SELECT 'day' AS dim, to_char(day, 'YYYY-MM-DD') AS label, to_char(day, 'YYYY-MM-DD') AS key, count(*)::bigint AS calls,
                  sum(i)::bigint AS input_tokens, sum(o)::bigint AS output_tokens, sum(cost) AS cost, (count(*) FILTER (WHERE cost IS NULL))::bigint AS unpriced
             FROM k GROUP BY day
           UNION ALL
           SELECT 'person', COALESCE(u.display_name, u.email, 'Unknown'), COALESCE(k.uid::text, ''), count(*), sum(i), sum(o), sum(cost), count(*) FILTER (WHERE cost IS NULL)
             FROM k LEFT JOIN users u ON u.id = k.uid GROUP BY k.uid, u.display_name, u.email
           UNION ALL
           SELECT 'model', model, model, count(*), sum(i), sum(o), sum(cost), count(*) FILTER (WHERE cost IS NULL) FROM k GROUP BY model
           UNION ALL
           SELECT 'connection', conn, conn, count(*), sum(i), sum(o), sum(cost), count(*) FILTER (WHERE cost IS NULL) FROM k GROUP BY conn
           UNION ALL
           SELECT 'total', 'Total', '', count(*), COALESCE(sum(i), 0), COALESCE(sum(o), 0), sum(cost), count(*) FILTER (WHERE cost IS NULL) FROM k
         ) g",
    )
    .bind(days)
    .bind(person)
    .bind(model)
    .fetch_all(&mut *c)
    .await?;
    let requests: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE actor_kind = 'ai' AND action = 'ai.request' AND created_at >= now() - make_interval(days => $1)",
    )
    .bind(days)
    .fetch_one(&mut *c)
    .await?;
    let take = |dim: &str| -> Vec<UsageRow> {
        rows.iter()
            .filter(|r| r.dim == dim)
            .map(|r| UsageRow {
                label: r.label.clone(),
                key: r.key.clone(),
                calls: r.calls,
                input_tokens: r.input_tokens,
                output_tokens: r.output_tokens,
                cost: r.cost.clone(),
                unpriced_calls: r.unpriced,
            })
            .collect()
    };
    let mut by_day = take("day");
    by_day.sort_by(|a, b| a.key.cmp(&b.key));
    let ranked = |dim: &str| {
        let mut v = take(dim);
        v.sort_by_key(|r| std::cmp::Reverse(r.calls));
        v.truncate(100);
        v
    };
    let totals = take("total")
        .into_iter()
        .next()
        .expect("the total row always exists");
    Ok(UsageReport {
        days,
        requests,
        totals,
        by_day,
        by_person: ranked("person"),
        by_model: ranked("model"),
        by_connection: ranked("connection"),
    })
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModelPrice {
    pub model: String,
    pub price_input_per_m: String,
    pub price_output_per_m: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ModelPriceInput {
    pub model: String,
    /// A plain number such as `2.5`; send both empty to remove the model's price.
    pub price_input_per_m: Option<String>,
    pub price_output_per_m: Option<String>,
}

pub async fn list_prices(c: &mut PgConnection) -> Result<Vec<ModelPrice>, ApiError> {
    let rows: Vec<(String, String, String)> = sqlx::query_as("SELECT model, price_input_per_m::text, price_output_per_m::text FROM ai_model_prices ORDER BY model")
        .fetch_all(c)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(model, i, o)| ModelPrice {
            model,
            price_input_per_m: i,
            price_output_per_m: o,
        })
        .collect())
}

/// Sets or removes one model's price. Both prices are needed together; both empty removes it. Audited.
pub async fn set_price(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    i: ModelPriceInput,
) -> Result<Vec<ModelPrice>, ApiError> {
    let model = i.model.trim().to_string();
    if model.is_empty() || model.chars().count() > 100 {
        return Err(ApiError::Validation(
            "the model must be 1 to 100 characters".into(),
        ));
    }
    let (pin, pout) = (
        price_text(&i.price_input_per_m, "the input price")?,
        price_text(&i.price_output_per_m, "the output price")?,
    );
    match (&pin, &pout) {
        (Some(a), Some(b)) => {
            sqlx::query(
                "INSERT INTO ai_model_prices (tenant_id, model, price_input_per_m, price_output_per_m, updated_by)
                 VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2::numeric, $3::numeric, $4)
                 ON CONFLICT (tenant_id, model) DO UPDATE SET price_input_per_m = $2::numeric, price_output_per_m = $3::numeric, updated_by = $4, updated_at = now()",
            )
            .bind(&model)
            .bind(a)
            .bind(b)
            .bind(actor.user_id)
            .execute(&mut *c)
            .await?;
        }
        (None, None) => {
            sqlx::query("DELETE FROM ai_model_prices WHERE model = $1")
                .bind(&model)
                .execute(&mut *c)
                .await?;
        }
        _ => {
            return Err(ApiError::Validation(
                "give both the input and the output price, or neither to remove the price".into(),
            ))
        }
    }
    record(
        c,
        Entry {
            actor: Some(actor.user_id),
            action: "ai.model_price_set",
            entity_type: "ai_model_price",
            entity_id: Some(Uuid::new_v4()),
            request_id: Some(actor.request_id),
            metadata: json!({ "model": model, "input_per_m": pin, "output_per_m": pout }),
        },
    )
    .await?;
    list_prices(c).await
}

//! What the AI used: tokens per model call (an `ai.usage` audit row each) and a cost estimate from the prices an admin entered.
//! Cost arithmetic is `numeric` in Postgres and travels as text: never a float.

use atlas_errors::ApiError;
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageRow {
    /// A day (YYYY-MM-DD), a person, or a model, depending on the list.
    pub label: String,
    /// Calls to the provider (one question can take several).
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    /// Estimated, in the currency the prices were entered in; `null` when no prices are set.
    pub cost: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageReport {
    pub days: i32,
    /// Questions asked in the period.
    pub requests: i64,
    pub totals: UsageRow,
    pub by_day: Vec<UsageRow>,
    pub by_person: Vec<UsageRow>,
    pub by_model: Vec<UsageRow>,
    /// Whether prices are set, so the page can say how to get a cost.
    pub prices_set: bool,
}

#[derive(sqlx::FromRow)]
struct Raw {
    label: String,
    calls: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost: Option<String>,
}

impl From<Raw> for UsageRow {
    fn from(r: Raw) -> Self {
        Self {
            label: r.label,
            calls: r.calls,
            input_tokens: r.input_tokens,
            output_tokens: r.output_tokens,
            cost: r.cost,
        }
    }
}

/// `by` is `day`, `person` or `model`; the grouping is a fixed CASE, never caller text.
async fn grouped(c: &mut PgConnection, days: i32, by: &str) -> Result<Vec<UsageRow>, sqlx::Error> {
    let mut rows: Vec<UsageRow> = sqlx::query_as::<_, Raw>(
        "SELECT CASE $2 WHEN 'day' THEN to_char(a.created_at::date, 'YYYY-MM-DD')
                        WHEN 'person' THEN COALESCE(u.display_name, u.email, 'Unknown')
                        ELSE COALESCE(a.metadata->>'model', 'unknown') END AS label,
                count(*)::bigint AS calls,
                COALESCE(sum((a.metadata->>'input_tokens')::bigint), 0)::bigint AS input_tokens,
                COALESCE(sum((a.metadata->>'output_tokens')::bigint), 0)::bigint AS output_tokens,
                round((COALESCE(sum((a.metadata->>'input_tokens')::numeric), 0) * s.price_input_per_m
                     + COALESCE(sum((a.metadata->>'output_tokens')::numeric), 0) * s.price_output_per_m) / 1000000, 4)::text AS cost
         FROM audit_logs a
         LEFT JOIN users u ON u.tenant_id = a.tenant_id AND u.id = a.actor_user_id
         LEFT JOIN ai_settings s ON s.tenant_id = a.tenant_id
         WHERE a.actor_kind = 'ai' AND a.action = 'ai.usage' AND a.created_at >= now() - make_interval(days => $1)
         GROUP BY 1, s.price_input_per_m, s.price_output_per_m LIMIT 400",
    )
    .bind(days)
    .bind(by)
    .fetch_all(c)
    .await?
    .into_iter()
    .map(Into::into)
    .collect();
    if by == "day" {
        rows.sort_by(|a, b| b.label.cmp(&a.label));
    } else {
        rows.sort_by_key(|r| std::cmp::Reverse(r.calls));
    }
    rows.truncate(100);
    Ok(rows)
}

/// The report for the last `days` days (1 to 366). Needs a tenant connection; the caller checks the permission.
pub async fn report(c: &mut PgConnection, days: i32) -> Result<UsageReport, ApiError> {
    if !(1..=366).contains(&days) {
        return Err(ApiError::Validation("days must be 1 to 366".into()));
    }
    let by_day = grouped(c, days, "day").await?;
    let by_person = grouped(c, days, "person").await?;
    let by_model = grouped(c, days, "model").await?;
    let requests: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE actor_kind = 'ai' AND action = 'ai.request' AND created_at >= now() - make_interval(days => $1)",
    )
    .bind(days)
    .fetch_one(&mut *c)
    .await?;
    let prices_set: bool = sqlx::query_scalar(
        "SELECT COALESCE(bool_or(price_input_per_m IS NOT NULL AND price_output_per_m IS NOT NULL), false) FROM ai_settings",
    )
    .fetch_one(&mut *c)
    .await?;
    let sum = |f: fn(&UsageRow) -> i64| by_model.iter().map(f).sum::<i64>();
    // The total's cost is the sum of the per-model costs (each is already rounded from exact numerics).
    let totals_cost = if prices_set {
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT round((COALESCE(sum((a.metadata->>'input_tokens')::numeric), 0) * s.price_input_per_m
                         + COALESCE(sum((a.metadata->>'output_tokens')::numeric), 0) * s.price_output_per_m) / 1000000, 4)::text
             FROM audit_logs a JOIN ai_settings s ON s.tenant_id = a.tenant_id
             WHERE a.actor_kind = 'ai' AND a.action = 'ai.usage' AND a.created_at >= now() - make_interval(days => $1)
             GROUP BY s.price_input_per_m, s.price_output_per_m",
        )
        .bind(days)
        .fetch_optional(&mut *c)
        .await?
        .flatten()
        .or(Some("0.0000".into()))
    } else {
        None
    };
    let totals = UsageRow {
        label: "Total".into(),
        calls: sum(|r| r.calls),
        input_tokens: sum(|r| r.input_tokens),
        output_tokens: sum(|r| r.output_tokens),
        cost: totals_cost,
    };
    Ok(UsageReport {
        days,
        requests,
        totals,
        by_day,
        by_person,
        by_model,
        prices_set,
    })
}

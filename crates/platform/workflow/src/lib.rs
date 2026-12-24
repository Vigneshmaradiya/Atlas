//! Workflow engine (ADR 0019): approval workflows stored as versioned data per tenant and document type. A document
//! type with no active workflow is not touched by this module; callers fall back to their old behaviour.
//! Rules that are always on: the creator never decides on their own document, and one person approves at most once.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub const DOC_TYPES: [&str; 6] = [
    "purchase_order",
    "requisition",
    "supplier_invoice",
    "sales_order",
    "customer_invoice",
    "journal_entry",
];
const MAX_STEPS: usize = 10;
const SOD: &str =
    "segregation of duties: a document must be approved by someone other than its creator";

/// The permission an approver of this document type must hold; also the one a step's role must grant.
pub fn approve_permission(doc_type: &str) -> Result<&'static str, ApiError> {
    Ok(match doc_type {
        "purchase_order" => "purchase_order.approve",
        "requisition" => "requisition.approve",
        "supplier_invoice" => "supplier_invoice.post",
        "sales_order" => "sales_order.confirm",
        "customer_invoice" => "customer_invoice.post",
        "journal_entry" => "journal.post",
        _ => return Err(bad("unknown document type")),
    })
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

/// What conditions are matched against. Unknown values make a condition count as met (fail closed).
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct Ctx {
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub amount: Option<Decimal>,
    /// None: the amount is read as being in the condition's currency.
    pub currency: Option<String>,
    pub company_id: Option<Uuid>,
    pub warehouse_id: Option<Uuid>,
}

/// A document as the engine sees it; each domain builds this from its own tables.
pub struct Doc<'a> {
    pub doc_type: &'a str,
    pub id: Uuid,
    pub creator: Uuid,
    pub ctx: Ctx,
    /// Still waiting for approval (draft or submitted). A closed document with no instance was decided before the
    /// workflow existed, so its timeline is not "not started"; a closed one offers nobody a step to act on.
    pub open: bool,
    /// Already decided or closed (not merely not yet submitted): with no instance it was decided before the workflow existed.
    pub settled: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct StepView {
    pub step_no: i32,
    pub name: String,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub min_amount: Option<Decimal>,
    pub currency: Option<String>,
    pub company_id: Option<Uuid>,
    pub warehouse_id: Option<Uuid>,
    /// `role` or `user`.
    pub approver_kind: String,
    pub role_id: Option<Uuid>,
    pub role_name: Option<String>,
    pub user_id: Option<Uuid>,
    pub user_name: Option<String>,
    /// `any` one holder of the role, or `all` holders (the creator excepted).
    pub mode: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WorkflowStepInput {
    pub name: Option<String>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub min_amount: Option<Decimal>,
    pub currency: Option<String>,
    pub company_id: Option<Uuid>,
    pub warehouse_id: Option<Uuid>,
    /// `role` or `user`.
    pub approver_kind: String,
    pub role_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    /// `any` (default) or `all`; `all` needs a role.
    pub mode: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DefinitionInput {
    /// In order; numbered 1..n. Step 1 must have no condition.
    pub steps: Vec<WorkflowStepInput>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DefinitionView {
    pub id: Uuid,
    pub doc_type: String,
    pub version: i32,
    /// `active` or `retired`.
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub steps: Vec<StepView>,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct DecisionView {
    pub step_no: i32,
    pub decided_by: Uuid,
    pub decided_by_name: Option<String>,
    /// `approved` or `rejected`.
    pub decision: String,
    pub comment: Option<String>,
    pub decided_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TimelineStep {
    pub step: StepView,
    /// `done`, `current` or `waiting`.
    pub state: String,
    pub decisions: Vec<DecisionView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Timeline {
    pub version: i32,
    /// `not_started`, `pending`, `approved`, `rejected`.
    pub status: String,
    pub steps: Vec<TimelineStep>,
    /// Every decision, oldest first (rejections included).
    pub history: Vec<DecisionView>,
    /// True when the caller may decide the next step now.
    pub can_act: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ExplainInput {
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub amount: Option<Decimal>,
    pub currency: Option<String>,
    pub company_id: Option<Uuid>,
    pub warehouse_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExplainStep {
    pub step: StepView,
    /// Whether the document would need this step.
    pub applies: bool,
    /// People who could decide it (the role's holders, or 1 for a named user).
    pub eligible: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Explain {
    /// False when no workflow is active: the old behaviour applies.
    pub active: bool,
    pub version: Option<i32>,
    pub steps: Vec<ExplainStep>,
}

const STEPS_SQL: &str = "SELECT s.step_no, s.name, s.min_amount, s.currency, s.company_id, s.warehouse_id, s.approver_kind,
       s.role_id, r.name AS role_name, s.user_id, COALESCE(u.display_name, u.email) AS user_name, s.mode
  FROM workflow_steps s
  LEFT JOIN roles r ON r.tenant_id = s.tenant_id AND r.id = s.role_id
  LEFT JOIN users u ON u.tenant_id = s.tenant_id AND u.id = s.user_id
 WHERE s.definition_id = $1 ORDER BY s.step_no";

async fn steps_of(c: &mut PgConnection, definition: Uuid) -> Result<Vec<StepView>, ApiError> {
    Ok(sqlx::query_as(STEPS_SQL)
        .bind(definition)
        .fetch_all(c)
        .await?)
}

/// Whether a step is needed for a document. Every unknown or foreign value counts as met, so silence never skips a step.
pub fn applies(step: &StepView, ctx: &Ctx) -> bool {
    if let (Some(min), Some(cur)) = (step.min_amount, &step.currency) {
        let same = ctx.currency.as_deref().is_none_or(|c| c == cur);
        if same && ctx.amount.is_some_and(|a| a < min) {
            return false;
        }
    }
    let narrows =
        |want: Option<Uuid>, have: Option<Uuid>| want.is_some_and(|w| have.is_some_and(|h| h != w));
    !(narrows(step.company_id, ctx.company_id) || narrows(step.warehouse_id, ctx.warehouse_id))
}

async fn holders(c: &mut PgConnection, role: Uuid, except: Uuid) -> Result<Vec<Uuid>, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT user_id FROM user_roles WHERE role_id = $1 AND user_id <> $2")
            .bind(role)
            .bind(except)
            .fetch_all(c)
            .await?,
    )
}

/// The engine's reading of one document: its steps, what is decided and the next undecided step.
pub struct Eval {
    pub instance: Option<Uuid>,
    pub definition_id: Uuid,
    pub version: i32,
    pub status: String,
    pub creator: Uuid,
    pub ctx: Ctx,
    pub steps: Vec<StepView>,
    pub done: Vec<bool>,
    pub decisions: Vec<DecisionView>,
}

impl Eval {
    pub fn next(&self) -> Option<&StepView> {
        self.steps
            .iter()
            .zip(&self.done)
            .find(|(_, d)| !**d)
            .map(|(s, _)| s)
    }

    /// Whether `user` (who already holds the type's approve permission) may decide the next step. Ineligible is a 409.
    pub async fn check(&self, c: &mut PgConnection, user: Uuid) -> Result<(), ApiError> {
        if self.creator == user {
            return Err(ApiError::Conflict(SOD.into()));
        }
        if self.status != "pending" {
            return Err(ApiError::Conflict(format!(
                "this document is already {}",
                self.status
            )));
        }
        if self
            .decisions
            .iter()
            .any(|d| d.decided_by == user && d.decision == "approved")
        {
            return Err(ApiError::Conflict(
                "you have already approved a step of this document".into(),
            ));
        }
        let Some(step) = self.next() else {
            return Err(ApiError::Conflict("no step is waiting".into()));
        };
        let who = match step.approver_kind.as_str() {
            "user" => (step.user_id == Some(user))
                .then_some(())
                .ok_or_else(|| step.user_name.clone()),
            _ => {
                let role = step.role_id.expect("role step has a role");
                let holds: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM user_roles WHERE user_id = $1 AND role_id = $2)",
                )
                .bind(user)
                .bind(role)
                .fetch_one(&mut *c)
                .await?;
                holds.then_some(()).ok_or_else(|| step.role_name.clone())
            }
        };
        who.map_err(|n| {
            ApiError::Conflict(format!(
                "step {} must be approved by {}",
                step.step_no,
                n.map_or("someone else".to_string(), |n| format!(
                    "{} ({})",
                    n, step.approver_kind
                ))
            ))
        })
    }
}

async fn is_done(
    c: &mut PgConnection,
    s: &StepView,
    decisions: &[DecisionView],
    creator: Uuid,
) -> Result<bool, ApiError> {
    let at: Vec<Uuid> = decisions
        .iter()
        .filter(|d| d.step_no == s.step_no && d.decision == "approved")
        .map(|d| d.decided_by)
        .collect();
    if s.mode != "all" {
        return Ok(!at.is_empty());
    }
    let need = holders(c, s.role_id.expect("all-mode step has a role"), creator).await?;
    Ok(!need.is_empty() && need.iter().all(|u| at.contains(u)))
}

const DECISIONS_SQL: &str = "SELECT d.step_no, d.decided_by, COALESCE(u.display_name, u.email) AS decided_by_name, d.decision, d.comment, d.decided_at
  FROM workflow_decisions d JOIN users u ON u.tenant_id = d.tenant_id AND u.id = d.decided_by
 WHERE d.instance_id = $1 ORDER BY d.decided_at, d.id";

/// None when the document has no live instance and no workflow is active for its type (the old behaviour applies).
/// A running instance keeps governing its document even if the workflow was since replaced or switched off.
pub async fn evaluate(c: &mut PgConnection, doc: &Doc<'_>) -> Result<Option<Eval>, ApiError> {
    let live: Option<(Uuid, Uuid, i32, Uuid, serde_json::Value, String)> = sqlx::query_as(
        "SELECT id, definition_id, version, creator_id, context, status FROM workflow_instances
          WHERE doc_type = $1 AND doc_id = $2 AND status IN ('pending', 'approved')",
    )
    .bind(doc.doc_type)
    .bind(doc.id)
    .fetch_optional(&mut *c)
    .await?;
    let (instance, definition_id, version, status, creator, ctx) = match live {
        Some((id, def, version, creator, ctx, status)) => (
            Some(id),
            def,
            version,
            status,
            creator,
            serde_json::from_value(ctx).map_err(ApiError::internal)?,
        ),
        None => {
            let active: Option<(Uuid, i32)> = sqlx::query_as("SELECT id, version FROM workflow_definitions WHERE doc_type = $1 AND status = 'active'")
                .bind(doc.doc_type)
                .fetch_optional(&mut *c)
                .await?;
            let Some((def, version)) = active else {
                return Ok(None);
            };
            (
                None,
                def,
                version,
                "pending".to_string(),
                doc.creator,
                doc.ctx.clone(),
            )
        }
    };
    let steps: Vec<StepView> = steps_of(c, definition_id)
        .await?
        .into_iter()
        .filter(|s| applies(s, &ctx))
        .collect();
    let decisions: Vec<DecisionView> = match instance {
        Some(i) => {
            sqlx::query_as(DECISIONS_SQL)
                .bind(i)
                .fetch_all(&mut *c)
                .await?
        }
        None => vec![],
    };
    let mut done = Vec::new();
    for s in &steps {
        done.push(is_done(c, s, &decisions, creator).await?);
    }
    Ok(Some(Eval {
        instance,
        definition_id,
        version,
        status,
        creator,
        ctx,
        steps,
        done,
        decisions,
    }))
}

/// True when a workflow governs this document (a live instance, or an active workflow for its type).
pub async fn governs(c: &mut PgConnection, doc: &Doc<'_>) -> Result<bool, ApiError> {
    Ok(evaluate(c, doc).await?.is_some())
}

/// A rejection is binding: the document's newest instance, if no live one has started since, was rejected.
async fn rejected(c: &mut PgConnection, doc: &Doc<'_>) -> Result<bool, ApiError> {
    let last: Option<String> = sqlx::query_scalar("SELECT status FROM workflow_instances WHERE doc_type = $1 AND doc_id = $2 ORDER BY created_at DESC, id DESC LIMIT 1")
        .bind(doc.doc_type)
        .bind(doc.id)
        .fetch_optional(c)
        .await?;
    Ok(last.as_deref() == Some("rejected"))
}

/// True once the document's instance is fully approved.
pub async fn is_approved(
    c: &mut PgConnection,
    doc_type: &str,
    doc_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM workflow_instances WHERE doc_type = $1 AND doc_id = $2 AND status = 'approved')")
        .bind(doc_type)
        .bind(doc_id)
        .fetch_one(c)
        .await?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// More steps are waiting.
    Pending,
    /// The last step was approved.
    Approved,
    Rejected,
}

/// Records the caller's decision on the next step in the document's instance (started now if there is none), with
/// an audit entry, in the caller's transaction. The caller has checked the type's approve permission and locked the document.
pub async fn decide(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    doc: &Doc<'_>,
    approve: bool,
    comment: Option<&str>,
) -> Result<Outcome, ApiError> {
    let comment = comment.map(str::trim).filter(|s| !s.is_empty());
    if comment.is_some_and(|s| s.chars().count() > 500) {
        return Err(bad("a comment is at most 500 characters"));
    }
    let ev = evaluate(c, doc)
        .await?
        .ok_or_else(|| ApiError::Conflict("no workflow is active for this document type".into()))?;
    if ev.instance.is_none() && rejected(c, doc).await? {
        return Err(ApiError::Conflict(
            "this document was rejected; it cannot be approved again".into(),
        ));
    }
    ev.check(c, actor.user_id).await?;
    let step = ev.next().expect("checked").step_no;
    let instance = match ev.instance {
        Some(i) => i,
        None => {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO workflow_instances (tenant_id, doc_type, doc_id, definition_id, version, creator_id, context)
                 VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6) RETURNING id",
            )
            .bind(doc.doc_type)
            .bind(doc.id)
            .bind(ev.definition_id)
            .bind(ev.version)
            .bind(ev.creator)
            .bind(serde_json::to_value(&ev.ctx).map_err(ApiError::internal)?)
            .fetch_one(&mut *c)
            .await?;
            record(
                c,
                actor,
                "workflow.instance_started",
                id,
                json!({ "doc_type": doc.doc_type, "doc_id": doc.id, "version": ev.version }),
            )
            .await?;
            id
        }
    };
    sqlx::query(
        "INSERT INTO workflow_decisions (tenant_id, instance_id, step_no, decided_by, decision, comment, decided_at)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, clock_timestamp())",
    )
    .bind(instance)
    .bind(step)
    .bind(actor.user_id)
    .bind(if approve { "approved" } else { "rejected" })
    .bind(comment)
    .execute(&mut *c)
    .await?;
    record(
        c,
        actor,
        if approve {
            "workflow.approved"
        } else {
            "workflow.rejected"
        },
        instance,
        json!({ "doc_type": doc.doc_type, "doc_id": doc.id, "step": step, "comment": comment }),
    )
    .await?;
    let outcome = if !approve {
        Outcome::Rejected
    } else if evaluate(c, doc).await?.is_some_and(|e| e.next().is_none()) {
        Outcome::Approved
    } else {
        Outcome::Pending
    };
    if outcome != Outcome::Pending {
        let status = if outcome == Outcome::Approved {
            "approved"
        } else {
            "rejected"
        };
        close(c, instance, status).await?;
    }
    Ok(outcome)
}

async fn close(c: &mut PgConnection, instance: Uuid, status: &str) -> Result<(), ApiError> {
    sqlx::query("UPDATE workflow_instances SET status = $2, closed_at = now() WHERE id = $1")
        .bind(instance)
        .bind(status)
        .execute(c)
        .await?;
    Ok(())
}

async fn record(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    action: &str,
    id: Uuid,
    meta: serde_json::Value,
) -> Result<(), ApiError> {
    Ok(actor
        .record(c, action, "workflow_instance", id, meta)
        .await?)
}

/// An edit voids what was approved: the document's live instance is closed as `voided` (decisions stay as history).
pub async fn void(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    doc_type: &str,
    doc_id: Uuid,
) -> Result<(), ApiError> {
    let id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM workflow_instances WHERE doc_type = $1 AND doc_id = $2 AND status IN ('pending', 'approved')")
        .bind(doc_type)
        .bind(doc_id)
        .fetch_optional(&mut *c)
        .await?;
    if let Some(id) = id {
        close(c, id, "voided").await?;
        record(
            c,
            actor,
            "workflow.voided",
            id,
            json!({ "doc_type": doc_type, "doc_id": doc_id }),
        )
        .await?;
    }
    Ok(())
}

/// The approval timeline of a document; None when no workflow governs it and none ever did.
pub async fn timeline(
    c: &mut PgConnection,
    doc: &Doc<'_>,
    user: Uuid,
    holds_permission: bool,
) -> Result<Option<Timeline>, ApiError> {
    let mut ev = evaluate(c, doc).await?;
    if ev.as_ref().is_some_and(|e| e.instance.is_none())
        && (doc.settled || rejected(c, doc).await?)
    {
        ev = None; // decided before the workflow, or rejected: show the closed instance, never "not started"
    }
    let ev = match ev {
        Some(e) => e,
        None => {
            // Switched off or replaced after the document was decided: show the last closed instance read-only.
            let last: Option<(Uuid, i32, Uuid, serde_json::Value, String)> = sqlx::query_as(
                "SELECT id, version, definition_id, context, status FROM workflow_instances WHERE doc_type = $1 AND doc_id = $2 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(doc.doc_type)
            .bind(doc.id)
            .fetch_optional(&mut *c)
            .await?;
            let Some((id, version, def, ctx, status)) = last else {
                return Ok(None);
            };
            let ctx: Ctx = serde_json::from_value(ctx).map_err(ApiError::internal)?;
            let steps: Vec<StepView> = steps_of(c, def)
                .await?
                .into_iter()
                .filter(|s| applies(s, &ctx))
                .collect();
            let decisions: Vec<DecisionView> = sqlx::query_as(DECISIONS_SQL)
                .bind(id)
                .fetch_all(&mut *c)
                .await?;
            let done = steps
                .iter()
                .map(|s| {
                    decisions
                        .iter()
                        .any(|d| d.step_no == s.step_no && d.decision == "approved")
                })
                .collect();
            Eval {
                instance: Some(id),
                definition_id: def,
                version,
                status,
                creator: doc.creator,
                ctx,
                steps,
                done,
                decisions,
            }
        }
    };
    let current = ev.next().map(|s| s.step_no);
    let steps = ev
        .steps
        .iter()
        .zip(&ev.done)
        .map(|(s, done)| TimelineStep {
            state: if *done {
                "done"
            } else if doc.open && Some(s.step_no) == current && ev.status == "pending" {
                "current"
            } else {
                "waiting"
            }
            .into(),
            decisions: ev
                .decisions
                .iter()
                .filter(|d| d.step_no == s.step_no)
                .cloned()
                .collect(),
            step: s.clone(),
        })
        .collect();
    let (can_act, reason) = if ev.status != "pending" || !doc.open {
        (false, None)
    } else if !holds_permission {
        (
            false,
            Some("You are not allowed to approve this document".to_string()),
        )
    } else {
        match ev.check(c, user).await {
            Ok(()) => (true, None),
            Err(ApiError::Conflict(m)) => (false, Some(m)),
            Err(e) => return Err(e),
        }
    };
    let status = if ev.instance.is_none() {
        "not_started".to_string()
    } else {
        ev.status.clone()
    };
    Ok(Some(Timeline {
        version: ev.version,
        status,
        steps,
        history: ev.decisions,
        can_act,
        reason,
    }))
}

/// "Who would approve a document of this size?" against the active workflow.
pub async fn explain(
    c: &mut PgConnection,
    doc_type: &str,
    input: ExplainInput,
) -> Result<Explain, ApiError> {
    approve_permission(doc_type)?;
    let active: Option<(Uuid, i32)> = sqlx::query_as(
        "SELECT id, version FROM workflow_definitions WHERE doc_type = $1 AND status = 'active'",
    )
    .bind(doc_type)
    .fetch_optional(&mut *c)
    .await?;
    let Some((def, version)) = active else {
        return Ok(Explain {
            active: false,
            version: None,
            steps: vec![],
        });
    };
    let ctx = Ctx {
        amount: input.amount,
        currency: input.currency.map(|s| s.trim().to_uppercase()),
        company_id: input.company_id,
        warehouse_id: input.warehouse_id,
    };
    let mut steps = Vec::new();
    for s in steps_of(c, def).await? {
        let eligible = match s.role_id {
            Some(r) => holders(c, r, Uuid::nil()).await?.len() as i64,
            None => 1,
        };
        steps.push(ExplainStep {
            applies: applies(&s, &ctx),
            eligible,
            step: s,
        });
    }
    Ok(Explain {
        active: true,
        version: Some(version),
        steps,
    })
}

/// Every version of every document type, newest first within a type.
pub async fn list(c: &mut PgConnection) -> Result<Vec<DefinitionView>, ApiError> {
    let rows: Vec<(Uuid, String, i32, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, doc_type, version, status, created_at FROM workflow_definitions ORDER BY doc_type, version DESC").fetch_all(&mut *c).await?;
    let mut out = Vec::new();
    for (id, doc_type, version, status, created_at) in rows {
        out.push(DefinitionView {
            id,
            doc_type,
            version,
            status,
            created_at,
            steps: steps_of(c, id).await?,
        });
    }
    Ok(out)
}

/// Publishes a new version and retires the active one. Running instances keep the version they started under.
pub async fn publish(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    doc_type: &str,
    input: DefinitionInput,
) -> Result<DefinitionView, ApiError> {
    let perm = approve_permission(doc_type)?;
    if input.steps.is_empty() || input.steps.len() > MAX_STEPS {
        return Err(bad(format!("a workflow has 1 to {MAX_STEPS} steps")));
    }
    for (i, s) in input.steps.iter().enumerate() {
        let n = i + 1;
        if (s.min_amount.is_some() != s.currency.is_some())
            || s.min_amount
                .is_some_and(|m| m.is_sign_negative() || m.scale() > 2)
        {
            return Err(bad(format!("step {n}: give both an amount (0 or more, at most 2 decimals) and a currency, or neither")));
        }
        if s.currency
            .as_deref()
            .is_some_and(|cur| cur.len() != 3 || !cur.chars().all(|ch| ch.is_ascii_uppercase()))
        {
            return Err(bad(format!(
                "step {n}: currency must be a three-letter code such as INR"
            )));
        }
        if n == 1 && (s.min_amount.is_some() || s.company_id.is_some() || s.warehouse_id.is_some())
        {
            return Err(bad(
                "step 1 applies to every document, so it cannot have a condition",
            ));
        }
        if s.name.as_deref().is_some_and(|x| x.chars().count() > 80) {
            return Err(bad(format!("step {n}: the name is at most 80 characters")));
        }
        let all = s.mode.as_deref() == Some("all");
        if !matches!(s.mode.as_deref(), None | Some("any") | Some("all")) {
            return Err(bad(format!("step {n}: mode is any or all")));
        }
        match (s.approver_kind.as_str(), s.role_id, s.user_id) {
            ("role", Some(role), None) => {
                let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM role_permissions WHERE role_id = $1 AND permission_code = $2)")
                    .bind(role)
                    .bind(perm)
                    .fetch_one(&mut *c)
                    .await?;
                if !ok {
                    return Err(bad(format!(
                        "step {n}: that role cannot approve this document type ({perm})"
                    )));
                }
            }
            ("user", None, Some(user)) if !all => {
                let ok: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM user_roles ur JOIN role_permissions rp ON rp.tenant_id = ur.tenant_id AND rp.role_id = ur.role_id
                      WHERE ur.user_id = $1 AND rp.permission_code = $2)",
                )
                .bind(user)
                .bind(perm)
                .fetch_one(&mut *c)
                .await?;
                if !ok {
                    return Err(bad(format!(
                        "step {n}: that user cannot approve this document type ({perm})"
                    )));
                }
            }
            _ => {
                return Err(bad(format!(
                    "step {n}: choose a role (any or all) or one user"
                )))
            }
        }
        // RLS hides other tenants' rows, so a foreign id is "unknown" here.
        let known: (bool, bool) = sqlx::query_as(
            "SELECT $1::uuid IS NULL OR EXISTS (SELECT 1 FROM companies WHERE id = $1),
                    $2::uuid IS NULL OR EXISTS (SELECT 1 FROM warehouses WHERE id = $2)",
        )
        .bind(s.company_id)
        .bind(s.warehouse_id)
        .fetch_one(&mut *c)
        .await?;
        if known != (true, true) {
            return Err(bad(format!("step {n}: unknown company or warehouse")));
        }
    }
    sqlx::query("UPDATE workflow_definitions SET status = 'retired', retired_at = now() WHERE doc_type = $1 AND status = 'active'")
        .bind(doc_type)
        .execute(&mut *c)
        .await?;
    let version: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) + 1 FROM workflow_definitions WHERE doc_type = $1",
    )
    .bind(doc_type)
    .fetch_one(&mut *c)
    .await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO workflow_definitions (tenant_id, doc_type, version, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3) RETURNING id",
    )
    .bind(doc_type)
    .bind(version)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    for (i, s) in input.steps.iter().enumerate() {
        sqlx::query(
            "INSERT INTO workflow_steps (tenant_id, definition_id, step_no, name, min_amount, currency, company_id, warehouse_id, approver_kind, role_id, user_id, mode)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(s.name.as_deref().map(str::trim).unwrap_or(""))
        .bind(s.min_amount)
        .bind(&s.currency)
        .bind(s.company_id)
        .bind(s.warehouse_id)
        .bind(&s.approver_kind)
        .bind(s.role_id)
        .bind(s.user_id)
        .bind(s.mode.as_deref().unwrap_or("any"))
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "workflow.published",
            "workflow_definition",
            id,
            json!({ "doc_type": doc_type, "version": version, "steps": input.steps.len() }),
        )
        .await?;
    let created_at: DateTime<Utc> =
        sqlx::query_scalar("SELECT created_at FROM workflow_definitions WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    Ok(DefinitionView {
        id,
        doc_type: doc_type.into(),
        version,
        status: "active".into(),
        created_at,
        steps: steps_of(c, id).await?,
    })
}

/// Switches the type back to its old behaviour. Running instances finish under their own version.
pub async fn deactivate(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    doc_type: &str,
) -> Result<(), ApiError> {
    approve_permission(doc_type)?;
    let id: Option<Uuid> = sqlx::query_scalar("UPDATE workflow_definitions SET status = 'retired', retired_at = now() WHERE doc_type = $1 AND status = 'active' RETURNING id")
        .bind(doc_type)
        .fetch_optional(&mut *c)
        .await?;
    let id = id.ok_or(ApiError::NotFound("active workflow"))?;
    actor
        .record(
            c,
            "workflow.deactivated",
            "workflow_definition",
            id,
            json!({ "doc_type": doc_type }),
        )
        .await?;
    Ok(())
}

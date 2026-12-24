//! Approval workflow for purchase orders. The policy is tenant data; this module decides which steps an order
//! needs, who may decide the next one, and records each decision. No policy rows means one implicit step: anyone who
//! may approve, except the creator. The inbox and `approve` share `evaluate` + `Eval::check`, so they cannot disagree.
use super::{bad, get, lock_status, PurchaseOrder};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const MAX_STEPS: usize = 10;
const SOD: &str =
    "segregation of duties: an order must be approved by someone other than its creator";

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct PolicyStep {
    pub step_no: i32,
    /// The step applies to orders whose total (with tax) is at or above this.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub min_amount: Decimal,
    /// None: any holder of `purchase_order.approve`.
    pub role_id: Option<Uuid>,
    pub role_name: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PolicyView {
    /// None while the tenant uses the default policy (one step, no threshold).
    pub currency: Option<String>,
    pub steps: Vec<PolicyStep>,
    pub is_default: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StepInput {
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub min_amount: Decimal,
    pub role_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PolicyInput {
    /// Thresholds are in this currency; an order in another currency needs every step.
    pub currency: String,
    /// In order; step numbers are assigned 1..n. Empty restores the default policy.
    pub steps: Vec<StepInput>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StepProgress {
    pub step_no: i32,
    pub role_name: Option<String>,
    pub decided_by: Option<Uuid>,
    pub decided_by_name: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Progress {
    /// The steps this order needs under the current policy and total.
    pub steps: Vec<StepProgress>,
    /// True when the caller may decide the next step now (the Approve button).
    pub can_act: bool,
    /// Why not, when the order is still a draft and the caller cannot act.
    pub reason: Option<String>,
    /// Set while the draft waits for its creator's changes after an approver sent it back.
    pub sent_back: Option<SentBack>,
}

/// Body of `POST /purchase-orders/{id}/send-back`.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SendBackInput {
    /// Why the order goes back, 1 to 500 characters.
    pub reason: String,
}

/// An approver's return of a draft with the reason; the newest one counts until the draft is edited again.
#[derive(Debug, Serialize, ToSchema)]
pub struct SentBack {
    pub by: Uuid,
    pub by_name: Option<String>,
    pub reason: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct InboxItem {
    pub id: Uuid,
    pub number: String,
    pub supplier_name: String,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    pub order_date: chrono::NaiveDate,
    /// The step the caller would decide; None when only the final sign-off is left.
    #[sqlx(skip)]
    pub step_no: Option<i32>,
    #[sqlx(skip)]
    pub step_role: Option<String>,
}

/// The latest return that is newer than the last edit: the order waits for its creator and is in nobody's inbox.
async fn current_return(c: &mut PgConnection, id: Uuid) -> Result<Option<SentBack>, ApiError> {
    let row: Option<(Uuid, Option<String>, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT r.returned_by, COALESCE(u.display_name, u.email), r.reason, r.returned_at
         FROM purchase_order_returns r
         JOIN purchase_orders po ON po.tenant_id = r.tenant_id AND po.id = r.purchase_order_id
         JOIN users u ON u.tenant_id = r.tenant_id AND u.id = r.returned_by
         WHERE r.purchase_order_id = $1 AND r.returned_at > po.updated_at
         ORDER BY r.returned_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.map(|(by, by_name, reason, at)| SentBack {
        by,
        by_name,
        reason,
        at,
    }))
}

const SENT_BACK_MSG: &str = "this order was sent back and needs changes before it can be approved";

struct Eval {
    creator: Uuid,
    required: Vec<PolicyStep>,
    decided: Vec<(i32, Uuid)>,
    next: Option<PolicyStep>,
}

const STEPS_SQL: &str = "SELECT s.step_no, s.min_amount, s.role_id, r.name AS role_name
     FROM approval_policy_steps s LEFT JOIN roles r ON r.tenant_id = s.tenant_id AND r.id = s.role_id
     ORDER BY s.step_no";

async fn load_policy(c: &mut PgConnection) -> Result<(Option<String>, Vec<PolicyStep>), ApiError> {
    let currency: Option<String> = sqlx::query_scalar(
        "SELECT currency FROM approval_policies WHERE entity = 'purchase_order'",
    )
    .fetch_optional(&mut *c)
    .await?;
    if currency.is_none() {
        let step = PolicyStep {
            step_no: 1,
            min_amount: Decimal::ZERO,
            role_id: None,
            role_name: None,
        };
        return Ok((None, vec![step]));
    }
    let steps = sqlx::query_as(STEPS_SQL).fetch_all(&mut *c).await?;
    Ok((currency, steps))
}

/// The steps an order needs now, the decisions recorded so far and the next undecided step.
async fn evaluate(
    c: &mut PgConnection,
    id: Uuid,
    policy: &(Option<String>, Vec<PolicyStep>),
) -> Result<Eval, ApiError> {
    let (creator, currency, total): (Uuid, String, Decimal) = sqlx::query_as(
        "SELECT po.created_by, po.currency,
                COALESCE((SELECT SUM(l.line_total + l.tax_amount) FROM purchase_order_lines l WHERE l.purchase_order_id = po.id), 0),
                po.status = 'draft'
         FROM purchase_orders po WHERE po.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("purchase order"))?;
    let (policy_currency, steps) = policy;
    // A different currency than the policy's fails closed: every step applies.
    let same = policy_currency.as_deref().is_none_or(|p| p == currency);
    let required: Vec<PolicyStep> = steps
        .iter()
        .filter(|s| !same || s.min_amount <= total || s.step_no == 1)
        .cloned()
        .collect();
    let decided: Vec<(i32, Uuid)> = sqlx::query_as(
        "SELECT step_no, decided_by FROM purchase_order_approvals WHERE purchase_order_id = $1 ORDER BY step_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    let next = required
        .iter()
        .find(|s| !decided.iter().any(|d| d.0 == s.step_no))
        .cloned();
    Ok(Eval {
        creator,
        required,
        decided,
        next,
    })
}

impl Eval {
    /// Whether `user` (who already holds `purchase_order.approve`) may decide the next step. Ineligible is a 409.
    async fn check(&self, c: &mut PgConnection, user: Uuid) -> Result<(), ApiError> {
        if self.creator == user {
            return Err(ApiError::Conflict(SOD.into()));
        }
        if self.decided.iter().any(|d| d.1 == user) {
            return Err(ApiError::Conflict(
                "you have already approved a step of this order".into(),
            ));
        }
        if let Some(PolicyStep {
            role_id: Some(role),
            role_name,
            ..
        }) = &self.next
        {
            let holds: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM user_roles WHERE user_id = $1 AND role_id = $2)",
            )
            .bind(user)
            .bind(role)
            .fetch_one(&mut *c)
            .await?;
            if !holds {
                return Err(ApiError::Conflict(format!(
                    "this step must be approved by someone holding the role {}",
                    role_name.as_deref().unwrap_or("required")
                )));
            }
        }
        Ok(())
    }
}

/// Tells the people who may decide the order's next step that it waits for them. It uses the same rule as the
/// inbox (`evaluate` + `Eval::check`), so a notification never goes to someone the inbox would not show it to.
pub(crate) async fn notify_deciders(c: &mut PgConnection, id: Uuid) -> Result<(), ApiError> {
    let policy = load_policy(c).await?;
    let ev = evaluate(c, id, &policy).await?;
    let Some(next) = &ev.next else {
        return Ok(());
    };
    let (number, supplier): (String, String) = sqlx::query_as(
        "SELECT po.number, s.name FROM purchase_orders po JOIN suppliers s ON s.tenant_id = po.tenant_id AND s.id = po.supplier_id WHERE po.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let candidates =
        atlas_notifications::holders(c, "purchase_order.approve", next.role_id, &[ev.creator])
            .await?;
    let mut eligible = Vec::new();
    for u in candidates {
        if ev.check(c, u).await.is_ok() {
            eligible.push(u);
        }
    }
    atlas_notifications::notify_each(
        c,
        &eligible,
        &atlas_notifications::Note {
            kind: "approval_requested",
            title: &format!("Purchase order {number} needs your decision"),
            body: &supplier,
            link: &format!("/purchase-orders/{id}"),
            source_type: "purchase_order",
            source_id: id,
            dedupe_key: None,
        },
    )
    .await?;
    Ok(())
}

/// Tells the order's creator how it went (approved, or sent back).
async fn notify_creator(
    c: &mut PgConnection,
    id: Uuid,
    kind: &str,
    verb: &str,
    body: &str,
) -> Result<(), ApiError> {
    let (creator, number): (Uuid, String) =
        sqlx::query_as("SELECT created_by, number FROM purchase_orders WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    atlas_notifications::notify(
        c,
        creator,
        &atlas_notifications::Note {
            kind,
            title: &format!("Purchase order {number} was {verb}"),
            body,
            link: &format!("/purchase-orders/{id}"),
            source_type: "purchase_order",
            source_id: id,
            dedupe_key: None,
        },
    )
    .await?;
    Ok(())
}

/// Whether the draft is waiting for its creator after being sent back.
pub(crate) async fn is_sent_back(c: &mut PgConnection, id: Uuid) -> Result<bool, ApiError> {
    Ok(current_return(c, id).await?.is_some())
}

/// The order as the workflow engine sees it (ADR 0019): creator, total with tax, currency, company and warehouse.
pub async fn workflow_doc(
    c: &mut PgConnection,
    id: Uuid,
) -> Result<atlas_workflow::Doc<'static>, ApiError> {
    let (creator, currency, company, warehouse, total, draft): (Uuid, String, Uuid, Uuid, Decimal, bool) = sqlx::query_as(
        "SELECT po.created_by, po.currency, po.company_id, po.warehouse_id,
                COALESCE((SELECT SUM(l.line_total + l.tax_amount) FROM purchase_order_lines l WHERE l.purchase_order_id = po.id), 0),
                po.status = 'draft'
         FROM purchase_orders po WHERE po.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("purchase order"))?;
    Ok(atlas_workflow::Doc {
        doc_type: "purchase_order",
        id,
        creator,
        open: draft,
        settled: !draft,
        ctx: atlas_workflow::Ctx {
            amount: Some(total),
            currency: Some(currency),
            company_id: Some(company),
            warehouse_id: Some(warehouse),
        },
    })
}

/// Records the caller's decision on the next step; the order becomes `approved` once no step is left.
/// The caller has already checked `purchase_order.approve`.
pub async fn decide(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<PurchaseOrder, ApiError> {
    decide_with(c, actor, id, None).await
}

/// [`decide`] with a comment, which only an active workflow (ADR 0019) records.
pub async fn decide_with(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    comment: Option<&str>,
) -> Result<PurchaseOrder, ApiError> {
    let status = lock_status(c, id).await?;
    if status != "draft" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be approved"
        )));
    }
    if current_return(c, id).await?.is_some() {
        return Err(ApiError::Conflict(SENT_BACK_MSG.into()));
    }
    let doc = workflow_doc(c, id).await?;
    let engine = atlas_workflow::governs(c, &doc).await?;
    let policy = load_policy(c).await?;
    let legacy = if engine {
        None
    } else {
        let ev = evaluate(c, id, &policy).await?;
        ev.check(c, actor.user_id).await?;
        Some(ev)
    };
    let lines: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM purchase_order_lines WHERE purchase_order_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    if lines == 0 {
        return Err(bad("an order without lines cannot be approved"));
    }
    let finished = if let Some(ev) = legacy {
        if let Some(step) = &ev.next {
            sqlx::query(
                "INSERT INTO purchase_order_approvals (tenant_id, purchase_order_id, step_no, decided_by)
                 VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
            )
            .bind(id)
            .bind(step.step_no)
            .bind(actor.user_id)
            .execute(&mut *c)
            .await?;
            actor
                .record(
                    c,
                    "purchase_order.approval_decided",
                    "purchase_order",
                    id,
                    serde_json::json!({ "step": step.step_no }),
                )
                .await?;
        }
        evaluate(c, id, &policy).await?.next.is_none()
    } else {
        // An active workflow replaces the policy tables for this order; the engine audits each decision.
        atlas_workflow::decide(c, actor, &doc, true, comment).await?
            == atlas_workflow::Outcome::Approved
    };
    if finished {
        sqlx::query("UPDATE purchase_orders SET status = 'approved', approved_by = $2, approved_at = now(), updated_at = now() WHERE id = $1")
            .bind(id)
            .bind(actor.user_id)
            .execute(&mut *c)
            .await?;
        actor
            .record(
                c,
                "purchase_order.approved",
                "purchase_order",
                id,
                serde_json::json!({}),
            )
            .await?;
        // Tells other systems too (webhooks, ADR 0011), in the same transaction as the status change.
        let number: String = sqlx::query_scalar("SELECT number FROM purchase_orders WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
        atlas_reliability::enqueue(
            c,
            "purchase_order.approved",
            "purchase_order",
            id,
            serde_json::json!({ "number": number }),
        )
        .await?;
        notify_creator(c, id, "document_approved", "approved", "").await?;
    } else {
        notify_deciders(c, id).await?;
    }
    get(c, id).await
}

/// An approver sends a draft back to its creator with a reason. Same eligibility as approving; every
/// recorded decision is cleared and the return is appended to the history. The order stays a draft until it is edited.
pub async fn send_back(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    reason: &str,
) -> Result<PurchaseOrder, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(bad("a reason of 1 to 500 characters is required"));
    }
    let status = lock_status(c, id).await?;
    if status != "draft" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be sent back"
        )));
    }
    if current_return(c, id).await?.is_some() {
        return Err(ApiError::Conflict(
            "this order was already sent back and is waiting for changes".into(),
        ));
    }
    let doc = workflow_doc(c, id).await?;
    if let Some(ev) = atlas_workflow::evaluate(c, &doc).await? {
        ev.check(c, actor.user_id).await?;
    } else {
        let policy = load_policy(c).await?;
        let ev = evaluate(c, id, &policy).await?;
        ev.check(c, actor.user_id).await?;
    }
    clear_decisions(c, actor, id).await?;
    sqlx::query(
        "INSERT INTO purchase_order_returns (tenant_id, purchase_order_id, returned_by, reason)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(reason)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "purchase_order.sent_back",
            "purchase_order",
            id,
            serde_json::json!({ "reason": reason }),
        )
        .await?;
    notify_creator(c, id, "document_rejected", "sent back", reason).await?;
    get(c, id).await
}

/// An edit voids what was approved: decisions are cleared in the edit's own transaction.
pub(crate) async fn clear_decisions(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    atlas_workflow::void(c, actor, "purchase_order", id).await?;
    let n = sqlx::query("DELETE FROM purchase_order_approvals WHERE purchase_order_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?
        .rows_affected();
    if n > 0 {
        actor
            .record(
                c,
                "purchase_order.approvals_cleared",
                "purchase_order",
                id,
                serde_json::json!({ "decisions": n }),
            )
            .await?;
    }
    Ok(())
}

/// Approval progress and whether `user` can act. `holds_approve` is the caller's `purchase_order.approve` check.
pub async fn progress(
    c: &mut PgConnection,
    id: Uuid,
    user: Uuid,
    holds_approve: bool,
) -> Result<Progress, ApiError> {
    let status: String = sqlx::query_scalar("SELECT status FROM purchase_orders WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("purchase order"))?;
    // An active workflow (ADR 0019) answers instead of the policy tables, in the same shape. An order that left
    // draft without an instance was approved before the workflow was published: its trail is in the policy tables.
    let doc = workflow_doc(c, id).await?;
    let governed = atlas_workflow::evaluate(c, &doc)
        .await?
        .filter(|ev| status == "draft" || ev.instance.is_some());
    if let Some(ev) = governed {
        let sent_back = if status == "draft" {
            current_return(c, id).await?
        } else {
            None
        };
        let (can_act, reason) = if status != "draft" {
            (false, None)
        } else if sent_back.is_some() {
            (false, Some(SENT_BACK_MSG.to_string()))
        } else if !holds_approve {
            (
                false,
                Some("You are not allowed to approve orders".to_string()),
            )
        } else {
            match ev.check(c, user).await {
                Ok(()) => (true, None),
                Err(ApiError::Conflict(m)) => (false, Some(m)),
                Err(e) => return Err(e),
            }
        };
        let steps = ev
            .steps
            .iter()
            .map(|s| {
                let d = ev
                    .decisions
                    .iter()
                    .find(|d| d.step_no == s.step_no && d.decision == "approved");
                StepProgress {
                    step_no: s.step_no,
                    role_name: s.role_name.clone().or_else(|| s.user_name.clone()),
                    decided_by: d.map(|d| d.decided_by),
                    decided_by_name: d.and_then(|d| d.decided_by_name.clone()),
                    decided_at: d.map(|d| d.decided_at),
                }
            })
            .collect();
        return Ok(Progress {
            steps,
            can_act,
            reason,
            sent_back,
        });
    }
    let policy = load_policy(c).await?;
    let ev = evaluate(c, id, &policy).await?;
    let mut steps = Vec::new();
    for s in &ev.required {
        let d: Option<(Uuid, Option<String>, DateTime<Utc>)> = sqlx::query_as(
            "SELECT a.decided_by, COALESCE(u.display_name, u.email), a.decided_at
             FROM purchase_order_approvals a JOIN users u ON u.tenant_id = a.tenant_id AND u.id = a.decided_by
             WHERE a.purchase_order_id = $1 AND a.step_no = $2",
        )
        .bind(id)
        .bind(s.step_no)
        .fetch_optional(&mut *c)
        .await?;
        steps.push(StepProgress {
            step_no: s.step_no,
            role_name: s.role_name.clone(),
            decided_by: d.as_ref().map(|d| d.0),
            decided_by_name: d.as_ref().and_then(|d| d.1.clone()),
            decided_at: d.map(|d| d.2),
        });
    }
    let sent_back = if status == "draft" {
        current_return(c, id).await?
    } else {
        None
    };
    let (can_act, reason) = if status != "draft" {
        (false, None)
    } else if sent_back.is_some() {
        (false, Some(SENT_BACK_MSG.to_string()))
    } else if !holds_approve {
        (
            false,
            Some("You are not allowed to approve orders".to_string()),
        )
    } else {
        match ev.check(c, user).await {
            Ok(()) => (true, None),
            Err(ApiError::Conflict(m)) => (false, Some(m)),
            Err(e) => return Err(e),
        }
    };
    Ok(Progress {
        steps,
        can_act,
        reason,
        sent_back,
    })
}

/// Someone who prepared or approved an order, and when.
#[derive(Debug, Serialize, ToSchema)]
pub struct Signer {
    pub user_id: Uuid,
    pub name: String,
    pub at: DateTime<Utc>,
    /// True when this person has a signature image on file; fetch it from the order's signer endpoint.
    pub has_signature: bool,
}

/// The people whose names (and signature images) belong on a printed order: its creator and those who approved it.
#[derive(Debug, Serialize, ToSchema)]
pub struct Signers {
    pub prepared: Signer,
    pub authorised: Vec<Signer>,
}

async fn has_signature(c: &mut PgConnection, user: Uuid) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user_signatures WHERE user_id = $1)")
            .bind(user)
            .fetch_one(c)
            .await?,
    )
}

/// The creator and the approvers recorded in the approval trail, nobody else.
pub async fn signers(c: &mut PgConnection, id: Uuid) -> Result<Signers, ApiError> {
    let (user_id, name, at): (Uuid, Option<String>, DateTime<Utc>) = sqlx::query_as(
        "SELECT po.created_by, COALESCE(u.display_name, u.email), po.created_at
         FROM purchase_orders po JOIN users u ON u.tenant_id = po.tenant_id AND u.id = po.created_by WHERE po.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("purchase order"))?;
    let mut authorised = Vec::new();
    for s in progress(c, id, Uuid::nil(), false).await?.steps {
        if let (Some(user_id), Some(at)) = (s.decided_by, s.decided_at) {
            authorised.push(Signer {
                user_id,
                name: s.decided_by_name.unwrap_or_default(),
                at,
                has_signature: has_signature(c, user_id).await?,
            });
        }
    }
    Ok(Signers {
        prepared: Signer {
            user_id,
            name: name.unwrap_or_default(),
            at,
            has_signature: has_signature(c, user_id).await?,
        },
        authorised,
    })
}

/// Paging for the inbox, same contract as the order list.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct InboxParams {
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InboxPage {
    pub items: Vec<InboxItem>,
    /// Orders the caller can decide now, ignoring paging.
    pub total: i64,
}

/// Draft orders `user` (who holds `purchase_order.approve`) can decide now, oldest first. Eligibility is filtered
/// before paging, so `total` counts only orders the caller can act on.
pub async fn inbox(
    c: &mut PgConnection,
    user: Uuid,
    p: &InboxParams,
) -> Result<InboxPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    let eligible = eligible_drafts(c, user, i64::MAX).await?;
    let total = eligible.len() as i64;
    let items = eligible
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .collect();
    Ok(InboxPage { items, total })
}

/// How many of the OLDEST `scan` draft orders `user` can decide now (the cap applies to drafts before the eligibility
/// check). Home shows a count, and evaluating every draft (4 queries each) took 0.3 s at 700 drafts: this bounds the
/// work. With more than `scan` open drafts the result can be lower than the true count.
pub async fn waiting_count(c: &mut PgConnection, user: Uuid, scan: i64) -> Result<i64, ApiError> {
    Ok(eligible_drafts(c, user, scan).await?.len() as i64)
}

async fn eligible_drafts(
    c: &mut PgConnection,
    user: Uuid,
    scan: i64,
) -> Result<Vec<InboxItem>, ApiError> {
    // shortcut: evaluates every candidate draft one by one (the policy is loaded once); when this gets slow, move the
    // rule into one SQL query shared with `decide`.
    let candidates: Vec<InboxItem> = sqlx::query_as(
        "SELECT po.id, po.number, s.name AS supplier_name, po.currency, po.order_date,
                COALESCE((SELECT SUM(l.line_total + l.tax_amount) FROM purchase_order_lines l WHERE l.purchase_order_id = po.id), 0) AS total
         FROM purchase_orders po JOIN suppliers s ON s.tenant_id = po.tenant_id AND s.id = po.supplier_id
         WHERE po.status = 'draft' AND po.created_by <> $1
           AND EXISTS (SELECT 1 FROM purchase_order_lines l WHERE l.purchase_order_id = po.id)
           AND NOT EXISTS (SELECT 1 FROM purchase_order_approvals a WHERE a.purchase_order_id = po.id AND a.decided_by = $1)
           AND NOT EXISTS (SELECT 1 FROM purchase_order_returns r WHERE r.purchase_order_id = po.id AND r.returned_at > po.updated_at)
         ORDER BY po.order_date, po.number LIMIT $2",
    )
    .bind(user)
    .bind(scan)
    .fetch_all(&mut *c)
    .await?;
    let policy = load_policy(c).await?;
    let mut eligible = Vec::new();
    for mut item in candidates {
        let doc = workflow_doc(c, item.id).await?;
        if let Some(ev) = atlas_workflow::evaluate(c, &doc).await? {
            if ev.check(c, user).await.is_ok() {
                let next = ev.next();
                item.step_no = next.map(|s| s.step_no);
                item.step_role =
                    next.and_then(|s| s.role_name.clone().or_else(|| s.user_name.clone()));
                eligible.push(item);
            }
            continue;
        }
        let ev = evaluate(c, item.id, &policy).await?;
        if ev.check(c, user).await.is_ok() {
            item.step_no = ev.next.as_ref().map(|s| s.step_no);
            item.step_role = ev.next.and_then(|s| s.role_name);
            eligible.push(item);
        }
    }
    Ok(eligible)
}

pub async fn get_policy(c: &mut PgConnection) -> Result<PolicyView, ApiError> {
    let (currency, steps) = load_policy(c).await?;
    Ok(PolicyView {
        is_default: currency.is_none(),
        currency,
        steps,
    })
}

/// Replaces the whole policy. Every step role must grant `purchase_order.approve`, so no step can strand an order.
pub async fn put_policy(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: PolicyInput,
) -> Result<PolicyView, ApiError> {
    if input.steps.len() > MAX_STEPS {
        return Err(bad(format!("a policy has at most {MAX_STEPS} steps")));
    }
    if input.steps.is_empty() {
        sqlx::query("DELETE FROM approval_policies WHERE entity = 'purchase_order'")
            .execute(&mut *c)
            .await?;
    } else {
        let currency = input.currency.trim().to_uppercase();
        if currency.len() != 3 || !currency.chars().all(|ch| ch.is_ascii_uppercase()) {
            return Err(bad("currency must be a three-letter code such as INR"));
        }
        let mut last = Decimal::ZERO;
        for (i, s) in input.steps.iter().enumerate() {
            if s.min_amount.scale() > 2 || s.min_amount < last {
                return Err(bad("thresholds need at most two decimals and may not decrease from one step to the next"));
            }
            if i == 0 && !s.min_amount.is_zero() {
                return Err(bad(
                    "the first step applies to every order, so its threshold must be 0",
                ));
            }
            last = s.min_amount;
            if let Some(role) = s.role_id {
                let grants: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM role_permissions WHERE role_id = $1 AND permission_code = 'purchase_order.approve')",
                )
                .bind(role)
                .fetch_one(&mut *c)
                .await?;
                if !grants {
                    return Err(bad(format!(
                        "step {}: that role cannot approve purchase orders",
                        i + 1
                    )));
                }
            }
        }
        let policy: Uuid = sqlx::query_scalar(
            "INSERT INTO approval_policies (tenant_id, entity, currency)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, 'purchase_order', $1)
             ON CONFLICT (tenant_id, entity) DO UPDATE SET currency = EXCLUDED.currency, updated_at = now()
             RETURNING id",
        )
        .bind(&currency)
        .fetch_one(&mut *c)
        .await?;
        sqlx::query("DELETE FROM approval_policy_steps WHERE policy_id = $1")
            .bind(policy)
            .execute(&mut *c)
            .await?;
        for (i, s) in input.steps.iter().enumerate() {
            sqlx::query(
                "INSERT INTO approval_policy_steps (tenant_id, policy_id, step_no, min_amount, role_id)
                 VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
            )
            .bind(policy)
            .bind(i as i32 + 1)
            .bind(s.min_amount)
            .bind(s.role_id)
            .execute(&mut *c)
            .await?;
        }
    }
    let view = get_policy(c).await?;
    actor
        .record(
            c,
            "approval_policy.updated",
            "approval_policy",
            Uuid::nil(),
            serde_json::json!({ "steps": view.steps.len(), "currency": view.currency }),
        )
        .await?;
    Ok(view)
}

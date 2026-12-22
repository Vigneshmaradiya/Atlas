//! HTTP layer for the workflow engine (ADR 0019): definitions per document type, a dry-run explainer, a document's
//! approval timeline and the decide endpoint that the web's approval panel uses for every wired document type.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_workflow::{DefinitionInput, DefinitionView, Doc, Explain, ExplainInput, Timeline};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema)]
pub struct TimelineReply {
    /// None when no workflow governs the document.
    pub timeline: Option<Timeline>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DecideInput {
    /// `approve` or `reject`.
    pub decision: String,
    /// Up to 500 characters; required to reject.
    pub comment: Option<String>,
}

/// The document types whose endpoints call the engine today, with the permission that reads them.
fn read_permission(doc_type: &str) -> Result<&'static str, ApiError> {
    match doc_type {
        "purchase_order" => Ok("purchase_order.read"),
        "requisition" => Ok("requisition.read"),
        "supplier_invoice" => Ok("finance.read"),
        _ => Err(ApiError::Validation(
            "this document type is not enforced by a workflow yet".into(),
        )),
    }
}

async fn doc_of(c: &mut PgConnection, doc_type: &str, id: Uuid) -> Result<Doc<'static>, ApiError> {
    match doc_type {
        "purchase_order" => atlas_procurement::approvals::workflow_doc(c, id).await,
        "requisition" => atlas_procurement::requisitions::workflow_doc(c, id).await,
        _ => atlas_finance::ap::workflow_doc(c, id).await,
    }
}

/// Every version of every workflow, newest first within a document type. Needs `workflow.read`.
#[utoipa::path(get, path = "/workflows", operation_id = "list_workflows", security(("bearer" = [])), responses(
    (status = 200, body = Vec<DefinitionView>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<DefinitionView>>, ApiError> {
    user.require("workflow.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_workflow::list(&mut tx).await?))
}

/// Publishes a new version for the document type and retires the active one; running documents keep their version.
/// Needs `workflow.write`.
#[utoipa::path(put, path = "/workflows/{doc_type}", operation_id = "publish_workflow", security(("bearer" = [])), request_body = DefinitionInput,
    params(("doc_type" = String, Path, description = "purchase_order, requisition, supplier_invoice, sales_order, customer_invoice or journal_entry")),
    responses((status = 200, body = DefinitionView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn publish(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(doc_type): ApiPath<String>,
    ApiJson(body): ApiJson<DefinitionInput>,
) -> Result<Json<DefinitionView>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "workflow.write",
        Scope::Tenant,
        "workflow.publish",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let v = atlas_workflow::publish(&mut tx, &actor, &doc_type, body).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// Switches the document type back to its old approval behaviour. Needs `workflow.write`.
#[utoipa::path(delete, path = "/workflows/{doc_type}/active", operation_id = "deactivate_workflow", security(("bearer" = [])),
    params(("doc_type" = String, Path, description = "Document type")),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn deactivate(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(doc_type): ApiPath<String>,
) -> Result<StatusCode, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "workflow.write",
        Scope::Tenant,
        "workflow.deactivate",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_workflow::deactivate(&mut tx, &actor, &doc_type).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Dry run: which steps and how many possible approvers a document of this size would need under the active version.
/// Needs `workflow.read`.
#[utoipa::path(post, path = "/workflows/{doc_type}/explain", operation_id = "explain_workflow", security(("bearer" = [])), request_body = ExplainInput,
    params(("doc_type" = String, Path, description = "Document type")),
    responses((status = 200, body = Explain), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn explain(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(doc_type): ApiPath<String>,
    ApiJson(body): ApiJson<ExplainInput>,
) -> Result<Json<Explain>, ApiError> {
    user.require("workflow.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_workflow::explain(&mut tx, &doc_type, body).await?,
    ))
}

/// A document's approval timeline: steps, who decided each with when and the comment, and whether the caller may act.
/// Needs the document type's read permission.
#[utoipa::path(get, path = "/workflows/{doc_type}/{id}/timeline", operation_id = "workflow_timeline", security(("bearer" = [])),
    params(("doc_type" = String, Path, description = "purchase_order, requisition or supplier_invoice"), ("id" = Uuid, Path, description = "Document id")),
    responses((status = 200, body = TimelineReply), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn timeline(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath((doc_type, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<TimelineReply>, ApiError> {
    user.require(read_permission(&doc_type)?, Scope::Tenant)?;
    let holds = user
        .require(
            atlas_workflow::approve_permission(&doc_type)?,
            Scope::Tenant,
        )
        .is_ok();
    let mut tx = s.tenant_tx(&user).await?;
    let doc = doc_of(&mut tx, &doc_type, id).await?;
    let timeline = atlas_workflow::timeline(&mut tx, &doc, user.user_id, holds).await?;
    Ok(Json(TimelineReply { timeline }))
}

/// Approves (or rejects, with a comment) the document's next workflow step. Purchase orders and requisitions finish
/// through their own approve logic; a supplier invoice is then ready to post. Needs the type's approve permission.
#[utoipa::path(post, path = "/workflows/{doc_type}/{id}/decide", operation_id = "workflow_decide", security(("bearer" = [])), request_body = DecideInput,
    params(("doc_type" = String, Path, description = "purchase_order, requisition or supplier_invoice"), ("id" = Uuid, Path, description = "Document id")),
    responses((status = 200, body = TimelineReply), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn decide(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath((doc_type, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<DecideInput>,
) -> Result<Json<TimelineReply>, ApiError> {
    read_permission(&doc_type)?;
    let perm = atlas_workflow::approve_permission(&doc_type)?;
    user.authorize(&s, &rid.0, perm, Scope::Tenant, "workflow.decide")
        .await?;
    let approve = match body.decision.as_str() {
        "approve" => true,
        "reject" => false,
        _ => return Err(ApiError::Validation("decision is approve or reject".into())),
    };
    let comment = body.comment.as_deref();
    if !approve && comment.is_none_or(|c| c.trim().is_empty()) {
        return Err(ApiError::Validation("give a comment to reject".into()));
    }
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    match (doc_type.as_str(), approve) {
        ("purchase_order", true) => {
            atlas_procurement::approvals::decide_with(&mut tx, &actor, id, comment).await?;
        }
        ("purchase_order", false) => {
            return Err(ApiError::Validation(
                "an order is sent back, not rejected".into(),
            ))
        }
        ("requisition", true) => {
            atlas_procurement::requisitions::approve_with(&mut tx, &actor, id, comment).await?;
        }
        ("requisition", false) => {
            let input = atlas_procurement::requisitions::Rejection {
                reason: comment.unwrap_or_default().to_string(),
            };
            atlas_procurement::requisitions::reject(&mut tx, &actor, id, input).await?;
        }
        _ => {
            let status: String =
                sqlx::query_scalar("SELECT status FROM supplier_invoices WHERE id = $1 FOR UPDATE")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or(ApiError::NotFound("supplier invoice"))?;
            if status != "draft" {
                return Err(ApiError::Conflict(format!(
                    "the invoice is already {status}"
                )));
            }
            let doc = doc_of(&mut tx, &doc_type, id).await?;
            atlas_workflow::decide(&mut tx, &actor, &doc, approve, comment).await?;
        }
    }
    let doc = doc_of(&mut tx, &doc_type, id).await?;
    let timeline = atlas_workflow::timeline(&mut tx, &doc, user.user_id, true).await?;
    tx.commit().await?;
    Ok(Json(TimelineReply { timeline }))
}

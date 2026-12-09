//! HTTP layer for custom field definitions (ADR 0014). The rules live in `atlas_master_data::custom_fields`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_master_data::custom_fields::{FieldDef, FieldDefPatch, NewFieldDef, ENTITIES};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EntityParam {
    /// `supplier`, `product`, `purchase_order` or `purchase_order_line`.
    entity: String,
}

/// The custom fields of one kind of record, in display order. Needs that record's read permission (`supplier.read`,
/// `product.read` or `purchase_order.read`), so the forms of people who cannot configure fields still show them.
#[utoipa::path(get, path = "/custom-fields", operation_id = "list_custom_fields", security(("bearer" = [])), params(EntityParam), responses(
    (status = 200, body = Vec<FieldDef>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<EntityParam>,
) -> Result<Json<Vec<FieldDef>>, ApiError> {
    if !ENTITIES.contains(&p.entity.as_str()) {
        return Err(ApiError::Validation(
            "entity must be supplier, product, purchase_order or purchase_order_line".into(),
        ));
    }
    // A line field is read with the order it belongs to.
    let read = if p.entity == "purchase_order_line" {
        "purchase_order".to_owned()
    } else {
        p.entity.clone()
    };
    user.require(&format!("{read}.read"), Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_master_data::custom_fields::list_field_defs(&mut tx, &p.entity).await?,
    ))
}

/// Adds a custom field. Needs `custom_field.write`; 409 when the key is already used for that record kind.
#[utoipa::path(post, path = "/custom-fields", operation_id = "create_custom_field", security(("bearer" = [])), request_body = NewFieldDef, responses(
    (status = 201, body = FieldDef), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewFieldDef>,
) -> Result<(StatusCode, Json<FieldDef>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "custom_field.write",
        Scope::Tenant,
        "custom_field.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let def = atlas_master_data::custom_fields::create_field_def(&mut tx, &actor, body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(def)))
}

/// Changes a custom field's label, requirement, options, limits, order or active state. Its key and kind never change.
/// Needs `custom_field.write`; 409 when a removed option is still used.
#[utoipa::path(patch, path = "/custom-fields/{id}", operation_id = "update_custom_field", security(("bearer" = [])), request_body = FieldDefPatch,
    params(("id" = Uuid, Path, description = "Custom field id")), responses(
    (status = 200, body = FieldDef), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<FieldDefPatch>,
) -> Result<Json<FieldDef>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "custom_field.write",
        Scope::Tenant,
        "custom_field.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let def = atlas_master_data::custom_fields::update_field_def(&mut tx, &actor, id, body).await?;
    tx.commit().await?;
    Ok(Json(def))
}

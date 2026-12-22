//! HTTP layer for user administration. Atlas holds credentials (ADR 0021), membership, roles and active status; an account
//! is only ever touched through a `users` row of the caller's own tenant.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::native_auth;
use crate::system::ErrorBody;
use atlas_administration::{NewUser, RoleInput, RoleRow, UserListParams, UserPage, UserRow};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_identity::native;
use atlas_identity::native::temporary_password;
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// People in the caller's organisation, with their roles and whether they are active: search (`q`), `active`
/// filter, sorting and paging. Needs `user.read`.
#[utoipa::path(get, path = "/users", operation_id = "list_users", security(("bearer" = [])), params(UserListParams), responses(
    (status = 200, body = UserPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<UserListParams>,
) -> Result<Json<UserPage>, ApiError> {
    user.require("user.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::list_users(&mut tx, &params).await?,
    ))
}

/// Roles of the caller's organisation and the permissions each grants. Needs `role.read`.
#[utoipa::path(get, path = "/roles", security(("bearer" = [])), responses(
    (status = 200, body = Vec<RoleRow>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_roles(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<RoleRow>>, ApiError> {
    user.require("role.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_administration::list_roles(&mut tx).await?))
}

/// Every permission code that exists, for building a role. Needs `role.read`.
#[utoipa::path(get, path = "/permissions", operation_id = "list_permissions", security(("bearer" = [])), responses(
    (status = 200, body = Vec<String>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_permissions(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<String>>, ApiError> {
    user.require("role.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_administration::list_permissions(&mut tx).await?))
}

/// Creates a custom role. You can only include permissions you hold yourself. Needs `role.write`; 409 when the name is taken.
#[utoipa::path(post, path = "/roles", operation_id = "create_role", security(("bearer" = [])), request_body = RoleInput, responses(
    (status = 201, body = RoleRow), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_role(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<RoleInput>,
) -> Result<(StatusCode, Json<RoleRow>), ApiError> {
    user.authorize(&s, &rid.0, "role.write", Scope::Tenant, "role.create")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let role = atlas_administration::create_role(&mut tx, &actor, body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(role)))
}

/// Replaces a custom role's name and permissions. Built-in roles and roles you hold yourself cannot be changed, and you
/// cannot edit a role that grants more than you hold. Needs `role.write`.
#[utoipa::path(put, path = "/roles/{id}", operation_id = "update_role", security(("bearer" = [])), request_body = RoleInput,
    params(("id" = Uuid, Path, description = "Role id")), responses(
    (status = 200, body = RoleRow), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_role(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<RoleInput>,
) -> Result<Json<RoleRow>, ApiError> {
    user.authorize(&s, &rid.0, "role.write", Scope::Tenant, "role.update")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let role = atlas_administration::update_role(&mut tx, &actor, id, body).await?;
    tx.commit().await?;
    Ok(Json(role))
}

/// Deletes a custom role nobody holds. 409 for a built-in role or one still assigned. Needs `role.write`.
#[utoipa::path(delete, path = "/roles/{id}", operation_id = "delete_role", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Role id")), responses(
    (status = 204, description = "Deleted"), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn delete_role(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    user.authorize(&s, &rid.0, "role.write", Scope::Tenant, "role.delete")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_administration::delete_role(&mut tx, &actor, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A new account and its one-time password.
#[derive(Serialize, ToSchema)]
pub struct CreatedUser {
    pub user: UserRow,
    /// Shown once. The person must change it at first sign-in. Never stored, logged or audited.
    pub temporary_password: String,
}

/// Creates the account and its one-time password, and adds the person to the organisation with the chosen roles. The
/// temporary password is returned once and must be replaced at first sign-in. Needs `user.write`; 409 when the email is
/// already used.
#[utoipa::path(post, path = "/users", operation_id = "create_user", security(("bearer" = [])), request_body = NewUser, responses(
    (status = 201, body = CreatedUser), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewUser>,
) -> Result<(StatusCode, Json<CreatedUser>), ApiError> {
    user.authorize(&s, &rid.0, "user.write", Scope::Tenant, "user.create")
        .await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    // The account and its temporary credential are one tenant transaction: nothing is left half made.
    let password = temporary_password();
    let hash = native::hash_password(&password)
        .await
        .map_err(native_auth::map)?;
    let mut tx = s.tenant_tx(&user).await?;
    let subject = Uuid::new_v4().to_string();
    let created = atlas_administration::create_user(
        &mut tx,
        &actor,
        s.native.signer.issuer(),
        &subject,
        body,
    )
    .await?;
    native::store_credential(&mut tx, created.id, &hash, true)
        .await
        .map_err(native_auth::map)?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedUser {
            user: created,
            temporary_password: password,
        }),
    ))
}

/// A one-time link that lets the person choose a new password.
#[derive(Serialize, ToSchema)]
pub struct ResetLink {
    /// Shown once; only its hash is stored. Valid for 30 minutes and usable once.
    pub link: String,
    pub expires_at: String,
}

/// Makes a password reset link for a user of your organisation (not yourself) to hand over, since Atlas has no email
/// service. Replaces any earlier unused link. For an account that has no Atlas password yet (see ADR 0025) this is how it
/// gets one. Needs `user.write`.
#[utoipa::path(post, path = "/users/{id}/reset-link", operation_id = "user_reset_link", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")), responses(
    (status = 200, body = ResetLink), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody)))]
pub async fn reset_link(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ResetLink>, ApiError> {
    user.authorize(&s, &rid.0, "user.write", Scope::Tenant, "user.reset_link")
        .await?;
    let n = s.native.as_ref();
    if id == user.user_id {
        return Err(ApiError::Forbidden);
    }
    let mut tx = s.tenant_tx(&user).await?;
    atlas_administration::provider_account(&mut tx, id).await?; // 404 unless the user is in this organisation
    let (token, expires) = native::issue_reset(&mut tx, id, Some(user.user_id))
        .await
        .map_err(native_auth::map)?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_administration::record_event(&mut tx, &actor, "user.reset_link_issued", id).await?;
    tx.commit().await?;
    Ok(Json(ResetLink {
        link: format!("{}/reset-password?token={token}", n.public_url),
        expires_at: expires.to_rfc3339(),
    }))
}

/// The roles to give a user (replaces the current ones).
#[derive(Deserialize, ToSchema)]
pub struct RolesInput {
    pub role_ids: Vec<Uuid>,
}

/// Replaces a user's roles. You may hand out only roles whose permissions you hold, cannot change your own access, and the
/// last active administrator cannot be removed. Needs `user.write`.
#[utoipa::path(put, path = "/users/{id}/roles", security(("bearer" = [])), request_body = RolesInput,
    params(("id" = Uuid, Path, description = "User id")), responses(
    (status = 200, body = UserRow), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_roles(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<RolesInput>,
) -> Result<Json<UserRow>, ApiError> {
    user.authorize(&s, &rid.0, "user.write", Scope::Tenant, "user.roles")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let out = atlas_administration::set_user_roles(&mut tx, &actor, id, body.role_ids).await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// Whether the user can sign in to Atlas.
#[derive(Deserialize, ToSchema)]
pub struct ActiveInput {
    pub active: bool,
}

/// Deactivates or reactivates a user. Access stops at once (permissions are read on every request). You cannot
/// deactivate yourself or the last administrator. Needs `user.write`.
#[utoipa::path(post, path = "/users/{id}/active", security(("bearer" = [])), request_body = ActiveInput,
    params(("id" = Uuid, Path, description = "User id")), responses(
    (status = 200, body = UserRow), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn set_active(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ActiveInput>,
) -> Result<Json<UserRow>, ApiError> {
    user.authorize(&s, &rid.0, "user.write", Scope::Tenant, "user.active")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let out = atlas_administration::set_active(&mut tx, &actor, id, body.active).await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// A fresh one-time password.
#[derive(Serialize, ToSchema)]
pub struct PasswordReset {
    /// Shown once. The person must change it at next sign-in.
    pub temporary_password: String,
}

/// Sets a new temporary password for a user of your organisation (not yourself). Needs `user.write`.
#[utoipa::path(post, path = "/users/{id}/reset-password", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")), responses(
    (status = 200, body = PasswordReset), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody)))]
pub async fn reset_password(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PasswordReset>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "user.write",
        Scope::Tenant,
        "user.reset_password",
    )
    .await?;
    if id == user.user_id {
        return Err(ApiError::Forbidden);
    }
    let password = temporary_password();
    let hash = native::hash_password(&password)
        .await
        .map_err(native_auth::map)?;
    let mut tx = s.tenant_tx(&user).await?;
    atlas_administration::provider_account(&mut tx, id).await?; // 404 unless the user is in this organisation
    native::adopt(&mut tx, id, s.native.signer.issuer())
        .await
        .map_err(native_auth::map)?;
    native::store_credential(&mut tx, id, &hash, true)
        .await
        .map_err(native_auth::map)?;
    native::revoke_sessions(&mut tx, id, None, "password_reset")
        .await
        .map_err(native_auth::map)?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_administration::record_event(&mut tx, &actor, "user.password_reset", id).await?;
    tx.commit().await?;
    Ok(Json(PasswordReset {
        temporary_password: password,
    }))
}

//! HTTP layer for user administration (ADR 0015). The identity provider holds credentials; Atlas holds membership, roles and
//! active status. A provider account is only ever touched through a `users` row of the caller's own tenant.
use crate::auth::{AppState, AuthUser, NativeState, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::native_auth;
use crate::system::ErrorBody;
use atlas_administration::{NewUser, RoleInput, RoleRow, UserListParams, UserPage, UserRow};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_identity::native;
use atlas_identity::{temporary_password, ProvisionError, Provisioner};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

fn provisioner(s: &AppState) -> Result<&Provisioner, ApiError> {
    s.provisioner.as_deref().ok_or_else(|| {
        ApiError::Unavailable("creating accounts is not configured for this installation".into())
    })
}

fn provider_error(e: ProvisionError) -> ApiError {
    match e {
        ProvisionError::Exists => {
            ApiError::Conflict("a user with this email already exists".into())
        }
        ProvisionError::Unavailable(m) => {
            tracing::error!(error = %m, "identity provider call failed");
            ApiError::Unavailable("the identity provider could not be reached; try again".into())
        }
    }
}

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

/// Creates the account in the identity provider and adds the person to the organisation with the chosen roles.
/// The temporary password is returned once. Needs `user.write`; 503 when account creation is not configured; 409
/// when the email is already used. Retrying after a failure is safe: the email must be unique.
#[utoipa::path(post, path = "/users", operation_id = "create_user", security(("bearer" = [])), request_body = NewUser, responses(
    (status = 201, body = CreatedUser), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody), (status = 503, body = ErrorBody)))]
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
    if let Some(n) = s.native.as_deref() {
        return create_native(&s, n, &user, &actor, body).await;
    }
    let provider = provisioner(&s)?;

    // Validate and check roles first, in a transaction that is then rolled back: nothing is created in the provider
    // for a request that Atlas would refuse. The same checks run again for real below.
    let email = body.email.trim().to_lowercase();
    {
        let mut tx = s.tenant_tx(&user).await?;
        let taken: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = $1)")
                .bind(&email)
                .fetch_one(&mut *tx)
                .await?;
        if taken {
            return Err(ApiError::Conflict(
                "a user with this email already exists".into(),
            ));
        }
        atlas_administration::create_user(
            &mut tx,
            &actor,
            "dry-run",
            "dry-run",
            NewUser {
                email: body.email.clone(),
                display_name: body.display_name.clone(),
                role_ids: body.role_ids.clone(),
            },
        )
        .await?;
        // dropped without commit
    }

    let password = temporary_password();
    let subject = provider
        .create_user(&email, body.display_name.trim(), &password)
        .await
        .map_err(provider_error)?;
    let saved = async {
        let mut tx = s.tenant_tx(&user).await?;
        let issuer: &str = &s.issuer;
        let created =
            atlas_administration::create_user(&mut tx, &actor, issuer, &subject, body).await?;
        tx.commit().await?;
        Ok::<_, ApiError>(created)
    }
    .await;
    match saved {
        Ok(created) => Ok((
            StatusCode::CREATED,
            Json(CreatedUser {
                user: created,
                temporary_password: password,
            }),
        )),
        Err(e) => {
            // Atlas could not save: remove the account made a moment ago so it does not block the email.
            if let Err(c) = provider.delete_user(&subject).await {
                tracing::error!(error = %c, "could not remove the account created for a failed request");
            }
            Err(e)
        }
    }
}

/// Native sign-in (ADR 0046): the account and its temporary credential are one tenant transaction, so there is no
/// provider-side orphan to clean up. The person must choose their own password at first sign-in.
async fn create_native(
    s: &AppState,
    n: &NativeState,
    user: &AuthUser,
    actor: &Actor<'_>,
    body: NewUser,
) -> Result<(StatusCode, Json<CreatedUser>), ApiError> {
    let password = temporary_password();
    let hash = native::hash_password(&password)
        .await
        .map_err(native_auth::map)?;
    let mut tx = s.tenant_tx(user).await?;
    let subject = Uuid::new_v4().to_string();
    let created =
        atlas_administration::create_user(&mut tx, actor, n.signer.issuer(), &subject, body)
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
/// service. Replaces any earlier unused link. 503 when Atlas is not using its own sign-in. Needs `user.write`.
#[utoipa::path(post, path = "/users/{id}/reset-link", operation_id = "user_reset_link", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")), responses(
    (status = 200, body = ResetLink), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn reset_link(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ResetLink>, ApiError> {
    user.authorize(&s, &rid.0, "user.write", Scope::Tenant, "user.reset_link")
        .await?;
    let n = s.native.as_deref().ok_or_else(|| {
        ApiError::Unavailable("reset links are only available with Atlas's own sign-in".into())
    })?;
    if id == user.user_id {
        return Err(ApiError::Forbidden);
    }
    let mut tx = s.tenant_tx(&user).await?;
    let (issuer, _) = atlas_administration::provider_account(&mut tx, id).await?;
    if *issuer != *n.signer.issuer() {
        return Err(ApiError::Unavailable(
            "this account is managed by another identity provider".into(),
        ));
    }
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

/// Deactivates or reactivates a user. Access stops at once (permissions are read on every request) and, when the
/// identity provider is connected, its sessions end too. You cannot deactivate yourself or the last administrator.
/// Needs `user.write`.
#[utoipa::path(post, path = "/users/{id}/active", security(("bearer" = [])), request_body = ActiveInput,
    params(("id" = Uuid, Path, description = "User id")), responses(
    (status = 200, body = UserRow), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 503, body = ErrorBody)))]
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
    let account = atlas_administration::provider_account(&mut tx, id).await?;
    let out = atlas_administration::set_active(&mut tx, &actor, id, body.active).await?;
    tx.commit().await?;
    // Atlas access is already decided. The provider is told afterwards so its sessions end too; if that fails the
    // administrator is told, and repeating the request is safe.
    if let Some(p) = s.provisioner.as_deref() {
        if *account.0 == *s.issuer {
            p.set_enabled(&account.1, body.active)
                .await
                .map_err(provider_error)?;
        }
    }
    Ok(Json(out))
}

/// A fresh one-time password.
#[derive(Serialize, ToSchema)]
pub struct PasswordReset {
    /// Shown once. The person must change it at next sign-in.
    pub temporary_password: String,
}

/// Sets a new temporary password for a user of your organisation (not yourself). Needs `user.write`; 503 when account
/// management is not configured.
#[utoipa::path(post, path = "/users/{id}/reset-password", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")), responses(
    (status = 200, body = PasswordReset), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 503, body = ErrorBody)))]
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
    if let Some(n) = s.native.as_deref() {
        let password = temporary_password();
        let hash = native::hash_password(&password)
            .await
            .map_err(native_auth::map)?;
        let mut tx = s.tenant_tx(&user).await?;
        let (issuer, _) = atlas_administration::provider_account(&mut tx, id).await?;
        if *issuer != *n.signer.issuer() {
            return Err(ApiError::Unavailable(
                "this account is managed by another identity provider".into(),
            ));
        }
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
        return Ok(Json(PasswordReset {
            temporary_password: password,
        }));
    }
    let provider = provisioner(&s)?;
    let mut tx = s.tenant_tx(&user).await?;
    let (issuer, subject) = atlas_administration::provider_account(&mut tx, id).await?;
    if *issuer != *s.issuer {
        return Err(ApiError::Unavailable(
            "this account is managed by another identity provider".into(),
        ));
    }
    let password = temporary_password();
    provider
        .reset_password(&subject, &password)
        .await
        .map_err(provider_error)?;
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

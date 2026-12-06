//! HTTP layer for user administration (ADR 0015). The identity provider holds credentials; Atlas holds membership, roles and
//! active status. A provider account is only ever touched through a `users` row of the caller's own tenant.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_administration::{NewUser, RoleRow, UserRow};
use atlas_audit::Actor;
use atlas_errors::ApiError;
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

/// People in the caller's organisation, with their roles and whether they are active. Needs `user.read`.
#[utoipa::path(get, path = "/users", operation_id = "list_users", security(("bearer" = [])), responses(
    (status = 200, body = Vec<UserRow>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<UserRow>>, ApiError> {
    user.require("user.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_administration::list_users(&mut tx).await?))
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
    let provider = provisioner(&s)?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };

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
            &user.permissions,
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
        let created = atlas_administration::create_user(
            &mut tx,
            &actor,
            &user.permissions,
            issuer,
            &subject,
            body,
        )
        .await?;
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
    let out =
        atlas_administration::set_user_roles(&mut tx, &actor, &user.permissions, id, body.role_ids)
            .await?;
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
    let provider = provisioner(&s)?;
    if id == user.user_id {
        return Err(ApiError::Forbidden);
    }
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

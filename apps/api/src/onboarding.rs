//! HTTP layer for first-run setup and invitations (ADR 0037). Setup and invitation management need a signed-in
//! administrator; looking up and accepting an invitation are public and are guarded by the secret token alone.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_identity::{temporary_password, ProvisionError};
use atlas_onboarding::invitations::{self, Invitation, Issued};
use atlas_onboarding::setup::{self, PackInfo, SetupInput, SetupResult, SetupStatus};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// The industry packs the wizard offers. Needs `setup.run`.
#[utoipa::path(get, path = "/setup/packs", operation_id = "list_setup_packs", security(("bearer" = [])), responses(
    (status = 200, body = Vec<PackInfo>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn packs(user: AuthUser) -> Result<Json<Vec<PackInfo>>, ApiError> {
    user.require("setup.run", Scope::Tenant)?;
    Ok(Json(setup::packs()))
}

/// The setup checklist, computed now from the organisation's data. Needs `setup.run`.
#[utoipa::path(get, path = "/setup/status", operation_id = "setup_status", security(("bearer" = [])), responses(
    (status = 200, body = SetupStatus), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn status(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<SetupStatus>, ApiError> {
    user.require("setup.run", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(setup::status(&mut tx).await?))
}

/// Sets up a new organisation from an industry pack in one transaction. Repeating it changes nothing and returns the
/// first result (`applied: false`); 409 when the organisation already has a company. Needs `setup.run`.
#[utoipa::path(post, path = "/setup/apply", operation_id = "apply_setup", security(("bearer" = [])), request_body = SetupInput, responses(
    (status = 200, body = SetupResult), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn apply(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<SetupInput>,
) -> Result<Json<SetupResult>, ApiError> {
    user.authorize(&s, &rid.0, "setup.run", Scope::Tenant, "setup.apply")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = setup::apply(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// Invitations of the organisation, newest first. Needs `invitation.write`.
#[utoipa::path(get, path = "/invitations", operation_id = "list_invitations", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Invitation>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Invitation>>, ApiError> {
    user.require("invitation.write", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(invitations::list(&mut tx).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct InviteInput {
    pub email: String,
    /// The role the person gets; one you may hand out yourself.
    pub role_id: Uuid,
}

/// Invites an email address with a role. The one-time token is returned once; the link is
/// `/accept-invite?token=...` on the web app. No email is sent by Atlas: give the link to the person. Needs
/// `invitation.write`; 409 when the email is already a user or has an open invitation.
#[utoipa::path(post, path = "/invitations", operation_id = "create_invitation", security(("bearer" = [])), request_body = InviteInput, responses(
    (status = 201, body = Issued), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<InviteInput>,
) -> Result<(StatusCode, Json<Issued>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "invitation.write",
        Scope::Tenant,
        "invitation.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = invitations::create(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        &body.email,
        body.role_id,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// Makes a new token and expiry for an invitation that is pending or expired; the old link stops working. Needs
/// `invitation.write`; 409 when it was accepted or revoked.
#[utoipa::path(post, path = "/invitations/{id}/resend", operation_id = "resend_invitation", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invitation id")), responses(
    (status = 200, body = Issued), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn resend(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Issued>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "invitation.write",
        Scope::Tenant,
        "invitation.resend",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = invitations::resend(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// Cancels an invitation that has not been accepted. Needs `invitation.write`.
#[utoipa::path(post, path = "/invitations/{id}/revoke", operation_id = "revoke_invitation", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invitation id")), responses(
    (status = 200, body = Invitation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn revoke(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Invitation>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "invitation.write",
        Scope::Tenant,
        "invitation.revoke",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = invitations::revoke(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(out))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TokenQuery {
    pub token: String,
}

/// What an invitation link is for.
#[derive(Serialize, ToSchema)]
pub struct InvitationPreview {
    pub email: String,
    pub organisation: String,
}

fn not_open() -> ApiError {
    ApiError::NotFound("invitation")
}

/// Public. Shows who an invitation is for, so the invitee can confirm before accepting. 404 when the token is
/// unknown, expired, revoked or used.
#[utoipa::path(get, path = "/invitations/lookup", operation_id = "lookup_invitation", params(TokenQuery), responses(
    (status = 200, body = InvitationPreview), (status = 404, body = ErrorBody)))]
pub async fn lookup(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<TokenQuery>,
) -> Result<Json<InvitationPreview>, ApiError> {
    let open = invitations::find_open(&s.pool, &q.token)
        .await?
        .ok_or_else(not_open)?;
    Ok(Json(InvitationPreview {
        email: open.email,
        organisation: open.organisation,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct AcceptInput {
    pub token: String,
    pub display_name: String,
    /// The password the person chooses (native sign-in only; 10 to 128 characters, not containing their email or name).
    /// Without it a one-time password is made and returned instead.
    pub password: Option<String>,
}

/// The new account.
#[derive(Serialize, ToSchema)]
pub struct Accepted {
    pub email: String,
    /// A one-time password, when the person did not choose one. Shown once. They must change it at first sign-in.
    /// Never stored, logged or audited.
    pub temporary_password: Option<String>,
}

/// Native sign-in (ADR 0046): the account, the invited role and the credential are saved in one tenant transaction.
/// The invitee chooses a password (checked against the policy) or, when none is sent, gets a one-time password that
/// must be changed at first sign-in.
async fn accept_native(
    s: &AppState,
    n: &crate::auth::NativeState,
    rid: &RequestId,
    body: AcceptInput,
) -> Result<Json<Accepted>, ApiError> {
    use atlas_identity::native;
    let open = invitations::find_open(&s.pool, &body.token)
        .await?
        .ok_or_else(not_open)?;
    let name = body.display_name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::Validation(
            "name must be 1 to 100 characters".into(),
        ));
    }
    let (password, temporary) = match body.password {
        Some(p) => {
            native::password::check_policy(&p, &open.email, Some(name))
                .map_err(ApiError::Validation)?;
            (p, None)
        }
        None => {
            let t = temporary_password();
            (t.clone(), Some(t))
        }
    };
    let hash = native::hash_password(&password)
        .await
        .map_err(crate::native_auth::map)?;
    let mut tx = atlas_database::begin_tenant(&s.pool, open.tenant_id).await?;
    let subject = Uuid::new_v4().to_string();
    let user =
        invitations::accept(&mut tx, &open, &rid.0, n.signer.issuer(), &subject, name).await?;
    native::store_credential(&mut tx, user.id, &hash, temporary.is_some())
        .await
        .map_err(crate::native_auth::map)?;
    tx.commit().await?;
    Ok(Json(Accepted {
        email: open.email,
        temporary_password: temporary,
    }))
}

/// Public. Accepts an invitation: creates the account in the identity provider and adds the person to the
/// organisation with the invited role. 404 for an unknown, expired, revoked or used token; 503 when account creation
/// is not configured.
#[utoipa::path(post, path = "/invitations/accept", operation_id = "accept_invitation", request_body = AcceptInput, responses(
    (status = 200, body = Accepted), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
    (status = 422, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn accept(
    State(s): State<AppState>,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<AcceptInput>,
) -> Result<Json<Accepted>, ApiError> {
    if let Some(n) = s.native.as_deref() {
        return accept_native(&s, n, &rid, body).await;
    }
    let provider = s.provisioner.as_deref().ok_or_else(|| {
        ApiError::Unavailable("creating accounts is not configured for this installation".into())
    })?;
    let open = invitations::find_open(&s.pool, &body.token)
        .await?
        .ok_or_else(not_open)?;
    let name = body.display_name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::Validation(
            "name must be 1 to 100 characters".into(),
        ));
    }
    let password = temporary_password();
    let subject = provider
        .create_user(&open.email, name, &password)
        .await
        .map_err(|e| match e {
            ProvisionError::Exists => {
                ApiError::Conflict("a user with this email already exists".into())
            }
            ProvisionError::Unavailable(m) => {
                tracing::error!(error = %m, "identity provider call failed");
                ApiError::Unavailable(
                    "the identity provider could not be reached; try again".into(),
                )
            }
        })?;
    let saved = async {
        let mut tx = atlas_database::begin_tenant(&s.pool, open.tenant_id).await?;
        invitations::accept(&mut tx, &open, &rid.0, &s.issuer, &subject, name).await?;
        tx.commit().await?;
        Ok::<_, ApiError>(())
    }
    .await;
    match saved {
        Ok(()) => Ok(Json(Accepted {
            email: open.email,
            temporary_password: Some(password),
        })),
        Err(e) => {
            // Atlas could not save: remove the account made a moment ago so it does not block the email.
            if let Err(c) = provider.delete_user(&subject).await {
                tracing::error!(error = %c, "could not remove the account created for a failed invitation");
            }
            Err(e)
        }
    }
}

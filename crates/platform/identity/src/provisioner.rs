//! Creates and manages accounts in the bundled Keycloak through its Admin API (ADR 0015).
//!
//! It holds only what the service account is allowed to do (manage and view users). It never decides who may be
//! touched: callers pass a provider id they resolved from a `users` row inside the caller's own tenant.

use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum ProvisionError {
    /// The account (username or email) already exists in the provider. Never reused.
    #[error("an account with this email already exists")]
    Exists,
    /// The provider could not be reached or refused the service account.
    #[error("identity provider unavailable: {0}")]
    Unavailable(String),
}

impl From<reqwest::Error> for ProvisionError {
    fn from(e: reqwest::Error) -> Self {
        Self::Unavailable(e.without_url().to_string())
    }
}

#[derive(Clone)]
pub struct Provisioner {
    http: reqwest::Client,
    /// `{keycloak}/realms/{realm}`: also the token issuer.
    issuer: String,
    /// `{keycloak}/admin/realms/{realm}`
    admin: String,
    client_id: String,
    client_secret: String,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

impl Provisioner {
    /// Provisioning is optional: with no client configured the API still starts and creating users answers
    /// "not configured" (self-hosters on an external provider keep working).
    pub fn from_env(issuer: &str) -> Option<Self> {
        let client_id = std::env::var("ATLAS_PROVISION_CLIENT_ID").ok()?;
        let client_secret = std::env::var("ATLAS_PROVISION_CLIENT_SECRET").ok()?;
        Self::new(issuer, client_id, client_secret)
    }

    pub fn new(issuer: &str, client_id: String, client_secret: String) -> Option<Self> {
        let (base, realm) = issuer.split_once("/realms/")?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()?;
        Some(Self {
            http,
            issuer: issuer.trim_end_matches('/').to_string(),
            admin: format!("{base}/admin/realms/{realm}"),
            client_id,
            client_secret,
        })
    }

    async fn token(&self) -> Result<String, ProvisionError> {
        let r = self
            .http
            .post(format!("{}/protocol/openid-connect/token", self.issuer))
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
            ])
            .send()
            .await?;
        if !r.status().is_success() {
            return Err(ProvisionError::Unavailable(format!(
                "service account refused ({})",
                r.status()
            )));
        }
        Ok(r.json::<Token>().await?.access_token)
    }

    /// Creates an enabled account that must change its password at first sign-in. Returns the provider's id.
    /// `password` is shown to the administrator once by the caller and is never logged here.
    pub async fn create_user(
        &self,
        email: &str,
        display_name: &str,
        password: &str,
    ) -> Result<String, ProvisionError> {
        let token = self.token().await?;
        let mut words = display_name.split_whitespace();
        let first = words.next().unwrap_or(display_name);
        let rest = words.collect::<Vec<_>>().join(" ");
        let last = if rest.is_empty() {
            first.to_string()
        } else {
            rest
        };
        let r = self
            .http
            .post(format!("{}/users", self.admin))
            .bearer_auth(&token)
            .json(&serde_json::json!({
                "username": email, "email": email, "firstName": first, "lastName": last,
                "enabled": true, "emailVerified": false,
                "requiredActions": ["UPDATE_PASSWORD"],
                "credentials": [{ "type": "password", "value": password, "temporary": true }],
            }))
            .send()
            .await?;
        match r.status().as_u16() {
            201 => r
                .headers()
                .get("location")
                .and_then(|l| l.to_str().ok())
                .and_then(|l| l.rsplit('/').next())
                .map(str::to_string)
                .ok_or_else(|| ProvisionError::Unavailable("no account id returned".into())),
            409 => Err(ProvisionError::Exists),
            s => Err(ProvisionError::Unavailable(format!("create refused ({s})"))),
        }
    }

    /// Enables or disables an account. Disabling also ends its live sessions, so access stops at once.
    pub async fn set_enabled(&self, subject: &str, enabled: bool) -> Result<(), ProvisionError> {
        let token = self.token().await?;
        let r = self
            .http
            .put(format!("{}/users/{subject}", self.admin))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "enabled": enabled }))
            .send()
            .await?;
        if !r.status().is_success() {
            return Err(ProvisionError::Unavailable(format!(
                "update refused ({})",
                r.status()
            )));
        }
        if !enabled {
            self.http
                .post(format!("{}/users/{subject}/logout", self.admin))
                .bearer_auth(&token)
                .send()
                .await?;
        }
        Ok(())
    }

    /// Removes an account this request created moments ago, when the Atlas side failed to save. Never used on
    /// an account that has an Atlas user.
    pub async fn delete_user(&self, subject: &str) -> Result<(), ProvisionError> {
        let token = self.token().await?;
        let r = self
            .http
            .delete(format!("{}/users/{subject}", self.admin))
            .bearer_auth(&token)
            .send()
            .await?;
        if !r.status().is_success() {
            return Err(ProvisionError::Unavailable(format!(
                "delete refused ({})",
                r.status()
            )));
        }
        Ok(())
    }

    /// Sets a new temporary password and requires a change at next sign-in.
    pub async fn reset_password(
        &self,
        subject: &str,
        password: &str,
    ) -> Result<(), ProvisionError> {
        let token = self.token().await?;
        let r = self
            .http
            .put(format!("{}/users/{subject}/reset-password", self.admin))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "type": "password", "value": password, "temporary": true }))
            .send()
            .await?;
        if !r.status().is_success() {
            return Err(ProvisionError::Unavailable(format!(
                "reset refused ({})",
                r.status()
            )));
        }
        Ok(())
    }
}

/// A one-time password for a new account: 128 random bits, readable in groups. Temporary: the person must change it.
pub fn temporary_password() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    format!("{}-{}-{}-{}", &a[0..6], &a[6..12], &a[12..18], &a[18..24])
}

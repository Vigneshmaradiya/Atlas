use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid token: {0}")]
    Invalid(#[from] jsonwebtoken::errors::Error),
    #[error("no signing key for kid {0:?}")]
    UnknownKey(Option<String>),
    #[error("could not fetch signing keys: {0}")]
    Fetch(#[from] reqwest::Error),
}

/// What Atlas takes from a verified token: who the identity provider says this is.
#[derive(Debug, Deserialize)]
pub struct Claims {
    pub iss: String,
    pub sub: String,
}

/// Verifies RS256 OIDC bearer tokens against an issuer's signing keys (JWKS).
pub struct Verifier {
    issuer: String,
    audience: String,
    jwks_url: Option<String>,
    keys: RwLock<JwkSet>,
    last_fetch: RwLock<Option<Instant>>,
    http: reqwest::Client,
}

/// Floor between key refetches, so unknown `kid`s can't be used to hammer the identity provider.
const REFETCH_EVERY: Duration = Duration::from_secs(30);

impl Verifier {
    /// Keys are fetched from `jwks_url` on first use and again when a token names an unknown `kid`.
    pub fn from_url(issuer: String, audience: String, jwks_url: String) -> Self {
        Self::new(issuer, audience, Some(jwks_url), JwkSet { keys: vec![] })
    }

    /// Fixed keys, never refetched (tests).
    pub fn with_keys(issuer: String, audience: String, keys: JwkSet) -> Self {
        Self::new(issuer, audience, None, keys)
    }

    fn new(issuer: String, audience: String, jwks_url: Option<String>, keys: JwkSet) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("http client");
        Self {
            issuer,
            audience,
            jwks_url,
            keys: RwLock::new(keys),
            last_fetch: RwLock::new(None),
            http,
        }
    }

    pub async fn verify(&self, token: &str) -> Result<Claims, AuthError> {
        let header = decode_header(token)?;
        let key = self.key_for(header.kid.as_deref()).await?;
        let mut v = Validation::new(Algorithm::RS256); // only RS256: no alg downgrade to "none"/HS256
        v.set_issuer(&[&self.issuer]);
        v.set_audience(&[&self.audience]);
        v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        Ok(decode::<Claims>(token, &key, &v)?.claims)
    }

    async fn key_for(&self, kid: Option<&str>) -> Result<DecodingKey, AuthError> {
        if let Some(k) = self.find(kid).await {
            return k;
        }
        if self.refetch().await? {
            if let Some(k) = self.find(kid).await {
                return k;
            }
        }
        Err(AuthError::UnknownKey(kid.map(str::to_owned)))
    }

    async fn find(&self, kid: Option<&str>) -> Option<Result<DecodingKey, AuthError>> {
        let set = self.keys.read().await;
        let jwk = set.find(kid?)?;
        Some(DecodingKey::from_jwk(jwk).map_err(AuthError::from))
    }

    /// Returns whether new keys were fetched (false when static or throttled).
    async fn refetch(&self) -> Result<bool, AuthError> {
        let Some(url) = &self.jwks_url else {
            return Ok(false);
        };
        let mut last = self.last_fetch.write().await;
        if last.is_some_and(|t| t.elapsed() < REFETCH_EVERY) {
            return Ok(false);
        }
        *last = Some(Instant::now());
        let set: JwkSet = self
            .http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        *self.keys.write().await = set;
        tracing::info!("refreshed identity provider signing keys");
        Ok(true)
    }
}

use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid token: {0}")]
    Invalid(#[from] jsonwebtoken::errors::Error),
    #[error("no signing key for kid {0:?}")]
    UnknownKey(Option<String>),
}

/// What Atlas takes from a verified token: the issuer (Atlas itself) and the user's subject.
#[derive(Debug, Deserialize)]
pub struct Claims {
    pub iss: String,
    pub sub: String,
}

/// Verifies RS256 bearer tokens against Atlas's own signing keys (the JWKS of `native::Signer`).
pub struct Verifier {
    issuer: String,
    audience: String,
    keys: JwkSet,
}

impl Verifier {
    /// Fixed keys: Atlas signs its own tokens, so there is nothing to fetch.
    pub fn with_keys(issuer: String, audience: String, keys: JwkSet) -> Self {
        Self {
            issuer,
            audience,
            keys,
        }
    }

    pub async fn verify(&self, token: &str) -> Result<Claims, AuthError> {
        let header = decode_header(token)?;
        let kid = header.kid.as_deref();
        let jwk = kid
            .and_then(|k| self.keys.find(k))
            .ok_or_else(|| AuthError::UnknownKey(kid.map(str::to_owned)))?;
        let key = DecodingKey::from_jwk(jwk)?;
        let mut v = Validation::new(Algorithm::RS256); // only RS256: no alg downgrade to "none"/HS256
        v.set_issuer(&[&self.issuer]);
        v.set_audience(&[&self.audience]);
        v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        Ok(decode::<Claims>(token, &key, &v)?.claims)
    }
}

//! Access tokens: short-lived RS256 JWTs signed with the installation's key, verified by the `Verifier` (ADR 0046). The public half is published as a JWKS.
use crate::Verifier;
use jsonwebtoken::{
    encode,
    jwk::{Jwk, JwkSet, ThumbprintHash},
    Algorithm, EncodingKey, Header,
};
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

/// How long an access token lives.
pub const ACCESS_TTL_SECS: u64 = 15 * 60;
pub const AUDIENCE: &str = "atlas-api";

pub struct Signer {
    key: EncodingKey,
    kid: String,
    jwks: JwkSet,
    issuer: String,
}

#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    aud: &'a str,
    sub: &'a str,
    sid: String,
    iat: u64,
    exp: u64,
}

impl Signer {
    /// `pem` is an RSA private key (PKCS#8 or PKCS#1), e.g. from `openssl genpkey -algorithm RSA`.
    pub fn from_pem(pem: &[u8], issuer: &str) -> Result<Self, String> {
        let key = EncodingKey::from_rsa_pem(pem)
            .map_err(|e| format!("signing key is not a usable RSA PEM: {e}"))?;
        let mut jwk = Jwk::from_encoding_key(&key, Algorithm::RS256)
            .map_err(|e| format!("cannot derive public key: {e}"))?;
        let kid = jwk
            .thumbprint(ThumbprintHash::SHA256)
            .map_err(|e| format!("cannot name key: {e}"))?;
        jwk.common.key_id = Some(kid.clone());
        Ok(Self {
            key,
            kid,
            jwks: JwkSet { keys: vec![jwk] },
            issuer: issuer.trim_end_matches('/').to_owned(),
        })
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    pub fn jwks(&self) -> &JwkSet {
        &self.jwks
    }

    /// The verifier for tokens this signer makes: fixed keys, never refetched.
    pub fn verifier(&self) -> Verifier {
        Verifier::with_keys(self.issuer.clone(), AUDIENCE.into(), self.jwks.clone())
    }

    /// Signs any claims with the installation key, same `kid` as access tokens (used for exported ledger heads, ADR 0055).
    /// Callers must set their own `aud` so the result can never pass as an access token.
    pub fn sign_claims<T: Serialize>(&self, claims: &T) -> Result<String, String> {
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(self.kid.clone());
        encode(&header, claims, &self.key).map_err(|e| format!("could not sign: {e}"))
    }

    /// An access token for the user whose `users.subject` is `sub`, tied to session `sid`.
    pub fn sign(&self, sub: &str, sid: Uuid) -> Result<String, String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(self.kid.clone());
        let claims = Claims {
            iss: &self.issuer,
            aud: AUDIENCE,
            sub,
            sid: sid.to_string(),
            iat: now,
            exp: now + ACCESS_TTL_SECS,
        };
        encode(&header, &claims, &self.key).map_err(|e| format!("could not sign token: {e}"))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A throwaway 2048-bit key made only for these tests. It signs nothing real.
    pub const TEST_KEY: &str = include_str!("test_key.pem");

    #[tokio::test]
    async fn a_signed_token_verifies_with_the_existing_verifier_and_rejects_tampering() {
        let signer = Signer::from_pem(TEST_KEY.as_bytes(), "http://atlas.test/").unwrap();
        let token = signer.sign("sub-1", Uuid::nil()).unwrap();
        let claims = signer.verifier().verify(&token).await.unwrap();
        assert_eq!(
            (claims.iss.as_str(), claims.sub.as_str()),
            ("http://atlas.test", "sub-1")
        );
        assert!(signer
            .verifier()
            .verify(&format!("{token}x"))
            .await
            .is_err());
        // Another issuer's verifier refuses it.
        let other = Signer::from_pem(TEST_KEY.as_bytes(), "http://other.test").unwrap();
        assert!(other.verifier().verify(&token).await.is_err());
        // The JWKS carries the key id the token names, and no private members.
        let json = serde_json::to_string(signer.jwks()).unwrap();
        assert!(json.contains(&signer.kid) && !json.contains("\"d\""));
    }
}

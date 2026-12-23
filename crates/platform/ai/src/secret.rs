//! Encryption at rest for the provider key (ADR 0040): AES-256-GCM with a server secret from `ATLAS_SECRETS_KEY`
//! (64 hex characters = 32 bytes). The organisation id is bound in as associated data, so a sealed key copied to
//! another organisation's row does not open. Format: `v1:` + hex(nonce || ciphertext || tag).
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use uuid::Uuid;

/// Why a key could not be sealed or opened. The text is safe to show: it never contains key material.
#[derive(Debug, PartialEq, Eq)]
pub struct VaultError(pub &'static str);

const MISSING: VaultError = VaultError(
    "the server has no ATLAS_SECRETS_KEY (64 hex characters, for example from `openssl rand -hex 32`), so it cannot store a key",
);

/// The server secret. No `Debug`, so it cannot reach a log by accident.
pub struct Vault(LessSafeKey);

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Vault {
    pub fn from_hex(s: &str) -> Result<Self, VaultError> {
        let bytes = unhex(s.trim()).filter(|b| b.len() == 32).ok_or(VaultError(
            "ATLAS_SECRETS_KEY must be exactly 64 hex characters (32 bytes)",
        ))?;
        let k = UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| VaultError("bad secret"))?;
        Ok(Self(LessSafeKey::new(k)))
    }

    pub fn from_env() -> Result<Self, VaultError> {
        match std::env::var("ATLAS_SECRETS_KEY") {
            Ok(v) if !v.trim().is_empty() => Self::from_hex(&v),
            _ => Err(MISSING),
        }
    }

    pub fn seal(&self, tenant: Uuid, plain: &str) -> Result<String, VaultError> {
        let mut nonce = [0u8; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| VaultError("no random source"))?;
        let mut buf = plain.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(tenant.as_bytes()),
                &mut buf,
            )
            .map_err(|_| VaultError("encryption failed"))?;
        Ok(format!("v1:{}{}", hex(&nonce), hex(&buf)))
    }

    pub fn open(&self, tenant: Uuid, sealed: &str) -> Result<String, VaultError> {
        const BAD: VaultError = VaultError(
            "the stored key cannot be decrypted (ATLAS_SECRETS_KEY changed, or the value was altered)",
        );
        let raw = sealed.strip_prefix("v1:").and_then(unhex).ok_or(BAD)?;
        if raw.len() < NONCE_LEN {
            return Err(BAD);
        }
        let (nonce, rest) = raw.split_at(NONCE_LEN);
        let mut buf = rest.to_vec();
        let plain = self
            .0
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| BAD)?,
                Aad::from(tenant.as_bytes()),
                &mut buf,
            )
            .map_err(|_| BAD)?;
        String::from_utf8(plain.to_vec()).map_err(|_| BAD)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    #[test]
    fn round_trip_and_fresh_nonce() {
        let v = Vault::from_hex(K).unwrap();
        let t = Uuid::new_v4();
        let a = v.seal(t, "sk-secret-123").unwrap();
        assert!(!a.contains("sk-secret"));
        assert_eq!(v.open(t, &a).unwrap(), "sk-secret-123");
        assert_ne!(a, v.seal(t, "sk-secret-123").unwrap());
    }

    #[test]
    fn tamper_wrong_tenant_wrong_key_and_garbage_are_refused() {
        let v = Vault::from_hex(K).unwrap();
        let t = Uuid::new_v4();
        let a = v.seal(t, "sk-secret-123").unwrap();
        let mut flipped = a.clone().into_bytes();
        let last = flipped.len() - 1;
        flipped[last] = if flipped[last] == b'0' { b'1' } else { b'0' };
        assert!(v.open(t, &String::from_utf8(flipped).unwrap()).is_err());
        assert!(v.open(Uuid::new_v4(), &a).is_err());
        let other = Vault::from_hex(&K.replace('0', "f")).unwrap();
        assert!(other.open(t, &a).is_err());
        for bad in ["", "v1:", "v1:zz", "v2:00", "v1:00ff", &a[3..]] {
            assert!(v.open(t, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_server_key_must_be_32_bytes_of_hex() {
        for bad in ["", "abc", &K[2..], &format!("{K}00"), &K.replace('0', "g")] {
            assert!(Vault::from_hex(bad).is_err(), "{bad}");
        }
    }
}

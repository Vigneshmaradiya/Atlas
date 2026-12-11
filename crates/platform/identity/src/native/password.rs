//! Password policy and argon2id hashing (ADR 0046). The `argon2` crate does the hashing and the constant-time compare;
//! each hash is a PHC string carrying its own random salt and parameters.
use argon2::{password_hash::PasswordHasher, password_hash::PasswordVerifier, Argon2};
use std::sync::OnceLock;

pub const MIN_LEN: usize = 10;
/// Upper bound so a huge input cannot be used to burn argon2 CPU.
pub const MAX_LEN: usize = 128;

/// Why a password is refused. The message is safe to show.
pub fn check_policy(password: &str, email: &str, name: Option<&str>) -> Result<(), String> {
    let n = password.chars().count();
    if n < MIN_LEN {
        return Err(format!("use at least {MIN_LEN} characters"));
    }
    if n > MAX_LEN {
        return Err(format!("use at most {MAX_LEN} characters"));
    }
    let lower = password.to_lowercase();
    let email = email.trim().to_lowercase();
    let local = email.split('@').next().unwrap_or("");
    // Short local parts ("al") would block innocent passwords; three characters is where it starts to mean something.
    if (local.chars().count() >= 3 && lower.contains(local))
        || (!email.is_empty() && lower.contains(&email))
    {
        return Err("do not use your email address in your password".into());
    }
    if let Some(name) = name
        .map(|n| n.trim().to_lowercase())
        .filter(|n| n.chars().count() >= 3)
    {
        if lower.contains(&name) {
            return Err("do not use your name in your password".into());
        }
    }
    Ok(())
}

/// Hashes with argon2id and a fresh random salt. CPU heavy: call from `spawn_blocking`.
pub fn hash(password: &str) -> Result<String, String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| format!("could not hash password: {e}"))
}

/// Constant-time verification of `password` against a stored PHC string. A malformed stored hash is a failure.
pub fn verify(password: &str, phc: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), phc)
        .is_ok()
}

/// What an unknown email is checked against, so that path costs the same as a real one.
pub fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| hash("atlas-dummy-password-for-timing").expect("argon2 hashes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_enforces_length_and_denies_email_and_name() {
        assert!(check_policy("short", "a@b.test", None).is_err());
        assert!(check_policy(&"x".repeat(129), "a@b.test", None).is_err());
        assert!(check_policy("correct horse battery", "a@b.test", None).is_ok());
        assert!(check_policy("my-alice-secret-1", "alice@acme.test", None).is_err());
        assert!(check_policy("ALICE@ACME.TEST!!", "alice@acme.test", None).is_err());
        assert!(check_policy("Dana Doe is me 12", "d@acme.test", Some("Dana Doe")).is_err());
        // A two-letter local part or name is too short to mean anything and must not block.
        assert!(check_policy("some-al-password", "al@acme.test", Some("Al")).is_ok());
    }

    /// The dev seed (`database/seeds/dev-native.sql`) holds these hashes. Regenerate with
    /// `cargo test -p atlas-identity print_dev_hashes -- --ignored --nocapture` if the parameters change.
    #[test]
    #[ignore]
    fn print_dev_hashes() {
        for p in ["alice-dev", "bob-dev", "carol-dev"] {
            println!("{p} {}", hash(p).unwrap());
        }
    }

    #[test]
    fn dev_seed_hashes_verify() {
        let seed = include_str!("../../../../../database/seeds/dev-native.sql");
        for p in ["alice-dev", "bob-dev", "carol-dev"] {
            let line = seed
                .lines()
                .find(|l| l.contains(&format!("-- {p}")))
                .unwrap_or_else(|| panic!("no hash for {p}"));
            let phc = line.split('\'').nth(1).unwrap();
            assert!(verify(p, phc), "{p}");
        }
    }

    #[test]
    fn hash_verifies_only_the_right_password_and_each_hash_has_its_own_salt() {
        let a = hash("correct horse battery").unwrap();
        let b = hash("correct horse battery").unwrap();
        assert!(a.starts_with("$argon2id$"));
        assert_ne!(a, b, "salt is per hash");
        assert!(verify("correct horse battery", &a));
        assert!(!verify("correct horse batterz", &a));
        assert!(!verify("x", "not a hash"));
        assert!(!verify("x", dummy_hash()));
    }
}

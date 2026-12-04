use crate::error::{AppError, AppResult};
use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;

/// Hash a plaintext password with Argon2id and a random per-password salt.
pub fn hash_password(plain: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(plain.as_bytes(), &salt)
        .map_err(|e| AppError::internal(format!("argon2 hash: {e}")))?;
    Ok(hash.to_string())
}

/// Verify a candidate password against a stored Argon2 hash.
pub fn verify_password(stored_hash: &str, candidate: &str) -> bool {
    let parsed = match PasswordHash::new(stored_hash) {
        Ok(p) => p,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(candidate.as_bytes(), &parsed)
        .is_ok()
}

/// Enforce a minimal password policy: >= 8 chars, at least one letter and one digit.
pub fn validate_policy(plain: &str) -> AppResult<()> {
    if plain.chars().count() < 8 {
        return Err(AppError::ErrValidation(
            "Password must be at least 8 characters.".into(),
        ));
    }
    let has_letter = plain.chars().any(|c| c.is_alphabetic());
    let has_digit = plain.chars().any(|c| c.is_ascii_digit());
    if !has_letter || !has_digit {
        return Err(AppError::ErrValidation(
            "Password must include at least one letter and one digit.".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify_roundtrip() {
        let h = hash_password("Secret123").unwrap();
        assert!(verify_password(&h, "Secret123"));
        assert!(!verify_password(&h, "wrong"));
    }

    #[test]
    fn hashes_are_salted_and_differ() {
        let a = hash_password("Secret123").unwrap();
        let b = hash_password("Secret123").unwrap();
        assert_ne!(a, b, "same password should produce different salted hashes");
    }

    #[test]
    fn policy_rejects_weak_passwords() {
        assert!(validate_policy("short1").is_err()); // too short
        assert!(validate_policy("alllettersonly").is_err()); // no digit
        assert!(validate_policy("12345678").is_err()); // no letter
        assert!(validate_policy("Secret123").is_ok());
    }

    #[test]
    fn verify_rejects_garbage_hash() {
        assert!(!verify_password("not-a-hash", "whatever"));
    }
}

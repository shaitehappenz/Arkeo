use crate::error::{AppError, AppResult};

const SERVICE: &str = "ph.gov.provincialadministrator.arkeo";
const ACCOUNT: &str = "gmail_app_password";

/// Store the Gmail App Password securely. Primary: OS keychain via `keyring`.
/// The password is never written to the settings table or logs.
pub fn set_gmail_password(secret: &str) -> AppResult<()> {
    if secret.trim().is_empty() {
        return Err(AppError::ErrValidation("App password is empty.".into()));
    }
    let entry = keyring::Entry::new(SERVICE, ACCOUNT)
        .map_err(|e| AppError::internal(format!("keyring entry: {e}")))?;
    entry
        .set_password(secret)
        .map_err(|e| AppError::internal(format!("keyring set: {e}")))?;
    Ok(())
}

/// Retrieve the Gmail App Password from the keychain, if set.
pub fn get_gmail_password() -> AppResult<Option<String>> {
    let entry = keyring::Entry::new(SERVICE, ACCOUNT)
        .map_err(|e| AppError::internal(format!("keyring entry: {e}")))?;
    match entry.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AppError::internal(format!("keyring get: {e}"))),
    }
}

/// Whether a Gmail App Password is currently stored.
pub fn has_gmail_password() -> bool {
    matches!(get_gmail_password(), Ok(Some(_)))
}

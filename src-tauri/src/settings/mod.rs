use crate::db::DbPool;
use crate::error::{AppError, AppResult};
use crate::secrets;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Full settings view returned to the frontend. Secrets are masked (only a boolean marker).
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    pub archive_folder: String,
    pub scanner_path: String,
    pub scanner_profile: String,
    /// "wia", "twain", or "" (auto/profile).
    pub scanner_driver: String,
    /// Selected device name ("" = default).
    pub scanner_device: String,
    /// Scan page size: "" (driver default) or a NAPS2 size ("a4","letter",
    /// "legal", "8.5x13in", ...). Prevents the "cut-off" from a too-small size.
    pub scanner_page_size: String,
    /// Scan resolution in DPI.
    pub scanner_dpi: i64,
    /// Color mode: "color", "gray", or "bw".
    pub scanner_bit_depth: String,
    /// Auto-straighten (deskew) scanned pages.
    pub scanner_deskew: bool,
    pub smtp_sender: String,
    pub smtp_password_set: bool,
    pub recipients: Vec<String>,
    pub notify_on_any_status: bool,
    pub overdue_hours: i64,
    pub idle_timeout_minutes: i64,
    pub login_max_fails: i64,
    pub login_cooldown_minutes: i64,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub archive_folder: Option<String>,
    pub scanner_path: Option<String>,
    pub scanner_profile: Option<String>,
    pub scanner_driver: Option<String>,
    pub scanner_device: Option<String>,
    pub scanner_page_size: Option<String>,
    pub scanner_dpi: Option<i64>,
    pub scanner_bit_depth: Option<String>,
    pub scanner_deskew: Option<bool>,
    pub smtp_sender: Option<String>,
    pub recipients: Option<Vec<String>>,
    pub notify_on_any_status: Option<bool>,
    pub overdue_hours: Option<i64>,
    pub idle_timeout_minutes: Option<i64>,
    pub login_max_fails: Option<i64>,
    pub login_cooldown_minutes: Option<i64>,
}

fn get_raw(pool: &DbPool, key: &str) -> AppResult<Option<String>> {
    let conn = crate::db::conn(pool)?;
    let v = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();
    Ok(v)
}

fn set_raw(pool: &DbPool, key: &str, value: &str) -> AppResult<()> {
    let conn = crate::db::conn(pool)?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn get_str(pool: &DbPool, key: &str, default: &str) -> String {
    get_raw(pool, key).ok().flatten().unwrap_or_else(|| default.to_string())
}

fn get_i64(pool: &DbPool, key: &str, default: i64) -> i64 {
    get_raw(pool, key)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn get_bool(pool: &DbPool, key: &str) -> bool {
    get_raw(pool, key).ok().flatten().as_deref() == Some("1")
}

/// Load the full settings view with secrets masked.
pub fn load(pool: &DbPool) -> AppResult<SettingsDto> {
    let recipients: Vec<String> = serde_json::from_str(&get_str(pool, "recipients", "[]"))
        .unwrap_or_default();
    Ok(SettingsDto {
        archive_folder: resolved_archive_folder(pool),
        scanner_path: get_str(pool, "scanner_path", ""),
        scanner_profile: get_str(pool, "scanner_profile", ""),
        scanner_driver: get_str(pool, "scanner_driver", ""),
        scanner_device: get_str(pool, "scanner_device", ""),
        // Default to Legal (8.5x14"): width covers Letter/Legal/Long bond and
        // the height avoids clipping long documents — the usual cut-off cause.
        scanner_page_size: get_str(pool, "scanner_page_size", "legal"),
        scanner_dpi: get_i64(pool, "scanner_dpi", 300),
        scanner_bit_depth: get_str(pool, "scanner_bit_depth", "color"),
        scanner_deskew: get_bool(pool, "scanner_deskew"),
        smtp_sender: get_str(pool, "smtp_sender", ""),
        smtp_password_set: secrets::has_gmail_password(),
        recipients,
        notify_on_any_status: get_bool(pool, "notify_on_any_status"),
        overdue_hours: get_i64(pool, "overdue_hours", 24),
        idle_timeout_minutes: get_i64(pool, "idle_timeout_minutes", 10),
        login_max_fails: get_i64(pool, "login_max_fails", 5),
        login_cooldown_minutes: get_i64(pool, "login_cooldown_minutes", 15),
    })
}

/// Archive folder, resolving to a default under the app data dir if unset.
pub fn resolved_archive_folder(pool: &DbPool) -> String {
    let configured = get_str(pool, "archive_folder", "");
    if !configured.trim().is_empty() {
        return configured;
    }
    default_archive_folder()
}

pub fn default_archive_folder() -> String {
    let base = dirs_data_dir();
    base.join("Arkeo").join("Archive").to_string_lossy().to_string()
}

fn dirs_data_dir() -> std::path::PathBuf {
    // %APPDATA% on Windows; fall back to current dir.
    std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Apply a patch with validation and return the updated view.
pub fn update(pool: &DbPool, patch: SettingsPatch) -> AppResult<SettingsDto> {
    if let Some(v) = &patch.archive_folder {
        if !v.trim().is_empty() {
            std::fs::create_dir_all(v).map_err(|e| {
                AppError::ErrValidation(format!("Archive folder is not usable: {e}"))
            })?;
        }
        set_raw(pool, "archive_folder", v.trim())?;
    }
    if let Some(v) = &patch.scanner_path {
        set_raw(pool, "scanner_path", v.trim())?;
    }
    if let Some(v) = &patch.scanner_profile {
        set_raw(pool, "scanner_profile", v.trim())?;
    }
    if let Some(v) = &patch.scanner_driver {
        set_raw(pool, "scanner_driver", v.trim())?;
    }
    if let Some(v) = &patch.scanner_device {
        set_raw(pool, "scanner_device", v.trim())?;
    }
    if let Some(v) = &patch.scanner_page_size {
        set_raw(pool, "scanner_page_size", v.trim())?;
    }
    if let Some(v) = patch.scanner_dpi {
        if !(50..=1200).contains(&v) {
            return Err(AppError::ErrValidation(
                "Resolution must be between 50 and 1200 DPI.".into(),
            ));
        }
        set_raw(pool, "scanner_dpi", &v.to_string())?;
    }
    if let Some(v) = &patch.scanner_bit_depth {
        let d = v.trim().to_ascii_lowercase();
        if !d.is_empty() && !["color", "gray", "bw"].contains(&d.as_str()) {
            return Err(AppError::ErrValidation(
                "Color mode must be color, gray, or bw.".into(),
            ));
        }
        set_raw(pool, "scanner_bit_depth", &d)?;
    }
    if let Some(v) = patch.scanner_deskew {
        set_raw(pool, "scanner_deskew", if v { "1" } else { "0" })?;
    }
    if let Some(v) = &patch.smtp_sender {
        set_raw(pool, "smtp_sender", v.trim())?;
    }
    if let Some(v) = &patch.recipients {
        let cleaned: Vec<String> = v
            .iter()
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect();
        for r in &cleaned {
            if !r.contains('@') {
                return Err(AppError::ErrValidation(format!("Invalid email: {r}")));
            }
        }
        set_raw(pool, "recipients", &serde_json::to_string(&cleaned).unwrap())?;
    }
    if let Some(v) = patch.notify_on_any_status {
        set_raw(pool, "notify_on_any_status", if v { "1" } else { "0" })?;
    }
    if let Some(v) = patch.overdue_hours {
        if v < 1 {
            return Err(AppError::ErrValidation("Overdue threshold must be at least 1 hour.".into()));
        }
        set_raw(pool, "overdue_hours", &v.to_string())?;
    }
    if let Some(v) = patch.idle_timeout_minutes {
        if v < 1 {
            return Err(AppError::ErrValidation("Idle timeout must be at least 1 minute.".into()));
        }
        set_raw(pool, "idle_timeout_minutes", &v.to_string())?;
    }
    if let Some(v) = patch.login_max_fails {
        if v < 1 {
            return Err(AppError::ErrValidation("Max failed logins must be at least 1.".into()));
        }
        set_raw(pool, "login_max_fails", &v.to_string())?;
    }
    if let Some(v) = patch.login_cooldown_minutes {
        if v < 1 {
            return Err(AppError::ErrValidation("Cooldown must be at least 1 minute.".into()));
        }
        set_raw(pool, "login_cooldown_minutes", &v.to_string())?;
    }

    load(pool)
}

/// Mark that a Gmail secret is set (marker only; the secret lives in the keychain).
pub fn set_password_marker(pool: &DbPool, present: bool) -> AppResult<()> {
    set_raw(pool, "smtp_password_set", if present { "1" } else { "0" })
}

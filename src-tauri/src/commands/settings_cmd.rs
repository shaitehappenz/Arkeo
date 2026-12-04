use crate::commands::auth_cmd::require_session;
use crate::error::AppResult;
use crate::rbac::{self, Role};
use crate::settings::{self, SettingsDto, SettingsPatch};
use crate::state::AppState;
use crate::{audit, mailer, scanner, secrets};
use serde::Serialize;
use tauri::State;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDto {
    /// "wia" or "twain".
    pub driver: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannerStatus {
    /// The NAPS2 tool path is set and the file exists.
    pub tool_found: bool,
    pub path: String,
    /// Whether the path was located automatically on this check.
    pub auto_detected: bool,
    /// Connected scanner devices across WIA and TWAIN (may be empty).
    pub devices: Vec<DeviceDto>,
    /// Currently selected driver + device (from settings).
    pub selected_driver: String,
    pub selected_device: String,
}

fn detected_devices(path: &str) -> Vec<DeviceDto> {
    scanner::list_all_devices(path)
        .unwrap_or_default()
        .into_iter()
        .map(|d| DeviceDto {
            driver: d.driver.as_flag().to_string(),
            name: d.name,
        })
        .collect()
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>, token: String) -> AppResult<SettingsDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    settings::load(&state.pool)
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    token: String,
    patch: SettingsPatch,
) -> AppResult<SettingsDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    let updated = settings::update(&state.pool, patch)?;
    // Apply any security-related changes to the live stores.
    state.refresh_security_config();

    audit::log(&state.pool, Some(session.user_id), "settings_updated", None, None);
    Ok(updated)
}

#[tauri::command]
pub fn set_gmail_password(
    state: State<'_, AppState>,
    token: String,
    app_password: String,
) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    secrets::set_gmail_password(&app_password)?;
    settings::set_password_marker(&state.pool, true)?;
    audit::log(&state.pool, Some(session.user_id), "gmail_password_set", None, None);
    Ok(())
}

#[tauri::command]
pub fn test_email(state: State<'_, AppState>, token: String) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    let (subject, body) = mailer::templates::test();
    mailer::send(&state.pool, None, "test", &subject, &body)?;
    audit::log(&state.pool, Some(session.user_id), "test_email_sent", None, None);
    Ok(())
}

/// Report scanner status. If the configured tool path is missing/empty, this
/// automatically tries to locate NAPS2 and persists the path when found —
/// so after installing NAPS2 the app detects it with no manual path entry.
#[tauri::command]
pub fn scanner_status(state: State<'_, AppState>, token: String) -> AppResult<ScannerStatus> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;

    let cfg = settings::load(&state.pool)?;
    let mut path = cfg.scanner_path.clone();
    let mut auto_detected = false;

    // If not set or no longer on disk, try to auto-detect and save it.
    if !scanner::scanner_exists(&path) {
        if let Some(found) = scanner::detect_naps2_path() {
            path = found;
            auto_detected = true;
            // Only Super Admin can persist settings; Admins get a read-only detect.
            if session.role == Role::SuperAdmin {
                let _ = settings::update(
                    &state.pool,
                    SettingsPatch {
                        scanner_path: Some(path.clone()),
                        ..Default::default()
                    },
                );
            }
        }
    }

    let tool_found = scanner::scanner_exists(&path);
    let devices = if tool_found { detected_devices(&path) } else { Vec::new() };

    Ok(ScannerStatus {
        tool_found,
        path,
        auto_detected,
        devices,
        selected_driver: cfg.scanner_driver,
        selected_device: cfg.scanner_device,
    })
}

/// Explicit "Detect scanner" action for the Settings screen: locate NAPS2,
/// persist the path, and return the refreshed status (incl. connected devices
/// across WIA and TWAIN so an Epson WorkForce is found automatically).
#[tauri::command]
pub fn detect_scanner(state: State<'_, AppState>, token: String) -> AppResult<ScannerStatus> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    let found = scanner::detect_naps2_path();
    let path = match found {
        Some(p) => {
            settings::update(
                &state.pool,
                SettingsPatch {
                    scanner_path: Some(p.clone()),
                    ..Default::default()
                },
            )?;
            audit::log(
                &state.pool,
                Some(session.user_id),
                "scanner_detected",
                Some(&p),
                None,
            );
            p
        }
        None => {
            return Err(crate::error::AppError::ErrScannerUnavailable(
                "Could not find NAPS2 on this computer. Install NAPS2, then try again.".into(),
            ));
        }
    };

    let cfg = settings::load(&state.pool)?;
    Ok(ScannerStatus {
        tool_found: true,
        path: path.clone(),
        auto_detected: true,
        devices: detected_devices(&path),
        selected_driver: cfg.scanner_driver,
        selected_device: cfg.scanner_device,
    })
}

/// Open the full NAPS2 scanner UI so the operator can reach the native driver
/// settings (page size auto-detect, advanced Epson options, profile editing).
/// This is the "direct link" to the scanner's own settings from within Arkeo.
#[tauri::command]
pub fn open_scanner_ui(state: State<'_, AppState>, token: String) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;

    let cfg = settings::load(&state.pool)?;
    let mut console = cfg.scanner_path.clone();
    if !scanner::scanner_exists(&console) {
        console = scanner::detect_naps2_path().ok_or_else(|| {
            crate::error::AppError::ErrScannerUnavailable(
                "Could not find NAPS2. Install NAPS2, then try again.".into(),
            )
        })?;
    }

    let gui = scanner::naps2_gui_path(&console).ok_or_else(|| {
        crate::error::AppError::ErrScannerUnavailable(
            "Found NAPS2's console but not its app window (NAPS2.exe).".into(),
        )
    })?;

    #[cfg(target_os = "windows")]
    std::process::Command::new(&gui)
        .spawn()
        .map_err(|e| crate::error::AppError::internal(format!("open scanner UI: {e}")))?;

    audit::log(
        &state.pool,
        Some(session.user_id),
        "scanner_ui_opened",
        Some(&gui.to_string_lossy()),
        None,
    );
    Ok(())
}

/// Save the chosen scanner driver + device so every scan uses this hardware
/// directly, with no NAPS2 UI. Pass empty driver/device to clear the selection.
#[tauri::command]
pub fn select_scanner_device(
    state: State<'_, AppState>,
    token: String,
    driver: String,
    device: String,
) -> AppResult<SettingsDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    // Validate the driver value if provided.
    if !driver.trim().is_empty() && scanner::ScanDriver::parse(&driver).is_none() {
        return Err(crate::error::AppError::ErrValidation(
            "Driver must be 'wia' or 'twain'.".into(),
        ));
    }

    let updated = settings::update(
        &state.pool,
        SettingsPatch {
            scanner_driver: Some(driver.trim().to_string()),
            scanner_device: Some(device.trim().to_string()),
            ..Default::default()
        },
    )?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "scanner_device_selected",
        Some(device.trim()),
        Some(driver.trim()),
    );
    Ok(updated)
}

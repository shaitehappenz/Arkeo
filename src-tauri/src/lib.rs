pub mod audit;
pub mod auth;
pub mod backup;
pub mod budget;
pub mod commands;
pub mod db;
pub mod documents;
pub mod error;
pub mod mailer;
pub mod offices;
pub mod rbac;
pub mod scanner;
pub mod scheduler;
pub mod secrets;
pub mod settings;
pub mod state;

use state::AppState;
use std::path::PathBuf;

/// Resolve the SQLite database path under the OS app-data dir.
fn db_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Arkeo").join("arkeo.db")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger_init();

    // Apply a queued restore (if any) BEFORE opening the database, so the file
    // swap never conflicts with an open connection.
    backup::apply_pending_restore(&db_path());

    let pool = db::init_pool(&db_path()).expect("failed to initialize database");

    // On startup, if the NAPS2 tool path isn't set/valid, try to find it so the
    // scanner "just works" after the user installs NAPS2 — no manual path entry.
    {
        let cfg = settings::load(&pool);
        if let Ok(cfg) = cfg {
            if !scanner::scanner_exists(&cfg.scanner_path) {
                if let Some(found) = scanner::detect_naps2_path() {
                    let _ = settings::update(
                        &pool,
                        settings::SettingsPatch {
                            scanner_path: Some(found),
                            ..Default::default()
                        },
                    );
                }
            }
        }
    }

    let app_state = AppState::new(pool.clone());

    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init());

    // GitHub-backed auto-update (desktop only).
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }

    builder
        .manage(app_state)
        .setup(move |_app| {
            // Start the overdue-notification scheduler on Tauri's async runtime.
            scheduler::spawn(pool.clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::auth_cmd::login,
            commands::auth_cmd::logout,
            commands::auth_cmd::lock_session,
            commands::auth_cmd::current_user,
            commands::auth_cmd::change_password,
            commands::user_cmd::list_users,
            commands::user_cmd::create_user,
            commands::user_cmd::update_user,
            commands::user_cmd::reset_password,
            commands::document_cmd::scan_document,
            commands::document_cmd::list_documents,
            commands::document_cmd::get_document,
            commands::document_cmd::change_status,
            commands::document_cmd::set_archived,
            commands::document_cmd::delete_document,
            commands::document_cmd::open_document,
            commands::document_cmd::read_document_base64,
            commands::office_cmd::list_offices,
            commands::office_cmd::list_all_offices,
            commands::office_cmd::create_office,
            commands::office_cmd::set_office_active,
            // --- Budget ---
            commands::budget_cmd::budget_overview,
            commands::budget_cmd::get_budget,
            commands::budget_cmd::list_budget_transactions,
            commands::budget_cmd::create_budget,
            commands::budget_cmd::update_budget,
            commands::budget_cmd::add_budget_transaction,
            commands::budget_cmd::delete_budget,
            commands::budget_cmd::delete_budget_transaction,
            commands::settings_cmd::get_settings,
            commands::settings_cmd::update_settings,
            commands::settings_cmd::set_gmail_password,
            commands::settings_cmd::test_email,
            commands::settings_cmd::scanner_status,
            commands::settings_cmd::detect_scanner,
            commands::settings_cmd::select_scanner_device,
            commands::settings_cmd::open_scanner_ui,
            commands::dashboard_cmd::dashboard_summary,
            commands::dashboard_cmd::monitoring_panel,
            commands::audit_cmd::list_audit,
            commands::audit_cmd::list_notifications,
            commands::audit_cmd::resend_notification,
            commands::audit_cmd::email_overview,
            commands::audit_cmd::list_document_notifications,
            commands::system_cmd::check_internet,
            commands::system_cmd::app_version,
            commands::system_cmd::sync_status,
            commands::backup_cmd::export_backup,
            commands::backup_cmd::list_backups,
            commands::backup_cmd::restore_backup,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Arkeo");
}

fn env_logger_init() {
    // Lightweight logging init; ignore if already set.
    let _ = log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Info));
}

struct SimpleLogger;
static LOGGER: SimpleLogger = SimpleLogger;

impl log::Log for SimpleLogger {
    fn enabled(&self, _m: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("[{}] {}", record.level(), record.args());
        }
    }
    fn flush(&self) {}
}

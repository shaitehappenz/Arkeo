use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Result of a scan: the absolute path of the produced PDF and its page count.
pub struct ScanResult {
    pub file_path: PathBuf,
    pub page_count: i64,
}

/// Build a unique output filename within the archive folder.
pub fn unique_pdf_path(archive_folder: &str) -> PathBuf {
    let date = chrono::Utc::now().format("%Y%m%d");
    let id = uuid::Uuid::new_v4();
    Path::new(archive_folder).join(format!("{date}-{id}.pdf"))
}

/// Paper source selected by the user. Maps to NAPS2's `--source`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScanMode {
    /// Flatbed glass — a single page. Only works on scanners that have glass.
    Single,
    /// Automatic document feeder, one-sided (front only). All sheets → one PDF.
    Batch,
    /// Automatic document feeder, two-sided. Both faces of every sheet in one
    /// pass on duplex-capable hardware (e.g. Epson WorkForce DS-530 II).
    Duplex,
}

impl ScanMode {
    pub fn parse(s: Option<&str>) -> ScanMode {
        match s.map(|v| v.to_ascii_lowercase()) {
            Some(ref v) if v == "batch" => ScanMode::Batch,
            Some(ref v) if v == "duplex" => ScanMode::Duplex,
            _ => ScanMode::Single,
        }
    }
}

/// Scanner driver backend NAPS2 should use to reach the device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScanDriver {
    Wia,
    Twain,
}

impl ScanDriver {
    pub fn as_flag(&self) -> &'static str {
        match self {
            ScanDriver::Wia => "wia",
            ScanDriver::Twain => "twain",
        }
    }

    pub fn parse(s: &str) -> Option<ScanDriver> {
        match s.trim().to_ascii_lowercase().as_str() {
            "wia" => Some(ScanDriver::Wia),
            "twain" => Some(ScanDriver::Twain),
            _ => None,
        }
    }

    /// Drivers to try, in order, when none is configured. WIA first (works for
    /// most consumer scanners incl. Epson WorkForce), then TWAIN as fallback.
    pub fn candidates() -> [ScanDriver; 2] {
        [ScanDriver::Wia, ScanDriver::Twain]
    }
}

/// Information needed to invoke the scanner.
pub struct ScanConfig {
    pub scanner_path: String,
    pub scanner_profile: String,
    pub archive_folder: String,
    /// Chosen driver (None = let NAPS2/profile decide).
    pub driver: Option<ScanDriver>,
    /// Chosen device name (empty = default device).
    pub device: String,
    /// Page size, e.g. "legal", "a4", "8.5x13in" (empty = driver default).
    pub page_size: String,
    /// Resolution in DPI (<=0 = driver default).
    pub dpi: i64,
    /// Color mode: "color" | "gray" | "bw" (empty = driver default).
    pub bit_depth: String,
    /// Auto-straighten scanned pages.
    pub deskew: bool,
}

/// Build the NAPS2 console command (not yet spawned). Separated for unit testing.
/// Flags target NAPS2 8.x: `--noprofile` uses default scan settings (so it works
/// without a pre-made GUI profile), `--source` selects flatbed vs feeder, and
/// `-v` makes NAPS2 report the reason on failure.
pub fn build_command(cfg: &ScanConfig, output: &Path, mode: ScanMode) -> Command {
    let mut cmd = Command::new(&cfg.scanner_path);
    cmd.arg("--output").arg(output);

    // Prefer an explicit driver/device (Option B) over a saved profile.
    if let Some(driver) = cfg.driver {
        cmd.arg("--driver").arg(driver.as_flag());
    }
    if !cfg.device.trim().is_empty() {
        cmd.arg("--device").arg(cfg.device.trim());
    }

    // Use a saved GUI profile only when no explicit device is chosen; otherwise
    // tell NAPS2 to use default settings so it doesn't fail looking for a
    // most-recently-used GUI profile that may not exist.
    let using_profile = cfg.device.trim().is_empty() && !cfg.scanner_profile.trim().is_empty();
    if using_profile {
        cmd.arg("--profile").arg(cfg.scanner_profile.trim());
    } else {
        cmd.arg("--noprofile");
    }

    // Paper source: glass (flatbed), feeder (ADF one-sided), duplex (ADF both sides).
    match mode {
        ScanMode::Single => {
            cmd.arg("--source").arg("glass");
        }
        ScanMode::Batch => {
            cmd.arg("--source").arg("feeder");
        }
        ScanMode::Duplex => {
            cmd.arg("--source").arg("duplex");
        }
    }

    // Scan quality / geometry. Setting the page size is what stops documents
    // from being cut off when the driver default (often Letter) is too small.
    if !cfg.page_size.trim().is_empty() {
        cmd.arg("--pagesize").arg(cfg.page_size.trim());
    }
    if cfg.dpi > 0 {
        cmd.arg("--dpi").arg(cfg.dpi.to_string());
    }
    if !cfg.bit_depth.trim().is_empty() {
        cmd.arg("--bitdepth").arg(cfg.bit_depth.trim());
    }
    if cfg.deskew {
        cmd.arg("--deskew");
    }

    // Verbose (so failures print a reason) and force overwrite of the output file.
    cmd.arg("--verbose");
    cmd.arg("--force");
    cmd
}

/// Count pages in a produced PDF by scanning for page objects. Best-effort:
/// returns at least 1. Avoids pulling in a full PDF parser.
pub fn count_pdf_pages(path: &Path) -> i64 {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return 1,
    };
    let hay = &bytes;
    let needle = b"/Type";
    let page = b"/Page";
    let pages_kw = b"/Pages";
    let mut count: i64 = 0;
    let mut i = 0;
    while i + needle.len() < hay.len() {
        if &hay[i..i + needle.len()] == needle {
            // Look ahead for "/Page" not immediately followed by "s".
            let after = &hay[i + needle.len()..];
            let trimmed: Vec<u8> = after.iter().take_while(|b| **b == b' ').copied().collect();
            let start = i + needle.len() + trimmed.len();
            if start + page.len() <= hay.len() && &hay[start..start + page.len()] == page {
                let is_pages = start + pages_kw.len() <= hay.len()
                    && &hay[start..start + pages_kw.len()] == pages_kw;
                if !is_pages {
                    count += 1;
                }
            }
        }
        i += 1;
    }
    count.max(1)
}

/// Map a process outcome to a typed error or success. Separated for unit testing.
pub fn interpret_outcome(
    status_code: Option<i32>,
    stderr: &str,
    output_exists: bool,
) -> AppResult<()> {
    let lower = stderr.to_lowercase();
    if output_exists && status_code == Some(0) {
        return Ok(());
    }
    if lower.contains("no device")
        || lower.contains("no scanner")
        || lower.contains("device not found")
    {
        return Err(AppError::ErrScannerUnavailable(
            "No scanner is connected. Connect a scanner and try again.".into(),
        ));
    }
    if lower.contains("cancel") {
        return Err(AppError::ErrScanFailed("The scan was cancelled.".into()));
    }
    if !output_exists {
        return Err(AppError::ErrScanFailed(
            "The scanner did not produce a document. Please try again.".into(),
        ));
    }
    Err(AppError::ErrScanFailed(
        "Scanning failed. Check the scanner and try again.".into(),
    ))
}

/// Run the scanner end-to-end. The archive folder is created if needed.
pub fn run_scan(cfg: &ScanConfig, mode: ScanMode) -> AppResult<ScanResult> {
    if cfg.scanner_path.trim().is_empty() {
        return Err(AppError::ErrScannerUnavailable(
            "Scanner is not configured. Set the NAPS2 path in Settings.".into(),
        ));
    }
    if !Path::new(&cfg.scanner_path).exists() {
        return Err(AppError::ErrScannerUnavailable(
            "Scanner tool not found at the configured path.".into(),
        ));
    }
    std::fs::create_dir_all(&cfg.archive_folder)
        .map_err(|e| AppError::internal(format!("create archive dir: {e}")))?;

    let output = unique_pdf_path(&cfg.archive_folder);
    let mut cmd = build_command(cfg, &output, mode);

    let out = cmd
        .output()
        .map_err(|e| AppError::ErrScanFailed(format!("Could not start the scanner: {e}")))?;

    // NAPS2 prints progress/errors to stdout under -v; combine both streams.
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let exists = output.exists();

    // Enrich a generic scan failure with the tail of NAPS2's own output so the
    // real cause (e.g. no paper in the feeder, source unsupported) is visible.
    if let Err(e) = interpret_outcome(out.status.code(), &combined, exists) {
        if let AppError::ErrScanFailed(msg) = &e {
            let tail: Vec<&str> = combined
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .collect();
            if !tail.is_empty() {
                let detail = tail.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" ");
                return Err(AppError::ErrScanFailed(format!("{msg} (scanner: {detail})")));
            }
        }
        return Err(e);
    }

    let page_count = count_pdf_pages(&output);
    Ok(ScanResult {
        file_path: output,
        page_count,
    })
}

/// Whether the configured scanner tool exists on disk.
pub fn scanner_exists(scanner_path: &str) -> bool {
    !scanner_path.trim().is_empty() && Path::new(scanner_path).exists()
}

/// Resolve the NAPS2 GUI executable (NAPS2.exe) from the console path, which
/// lives in the same folder. Used to open the full scanner settings UI where
/// the native Epson driver dialog (auto-size, advanced options) is available.
pub fn naps2_gui_path(console_path: &str) -> Option<PathBuf> {
    let dir = Path::new(console_path).parent()?;
    for name in ["NAPS2.exe", "NAPS2.App.exe"] {
        let candidate = dir.join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// Candidate locations where NAPS2's console executable is commonly installed.
fn candidate_naps2_paths() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();

    // Environment-based program directories (per-machine and per-user installs).
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "LOCALAPPDATA"] {
        if let Some(v) = std::env::var_os(var) {
            roots.push(PathBuf::from(v));
        }
    }
    // Common absolute fallbacks.
    roots.push(PathBuf::from(r"C:\Program Files"));
    roots.push(PathBuf::from(r"C:\Program Files (x86)"));

    // NAPS2 7+ ships NAPS2.Console.exe; older builds shipped NAPS2.Console.exe too.
    let exe_names = ["NAPS2.Console.exe", "NAPS2.console.exe"];
    for root in roots {
        for sub in ["NAPS2", r"NAPS2\App", r"Programs\NAPS2"] {
            for exe in exe_names {
                out.push(root.join(sub).join(exe));
            }
        }
    }
    out
}

/// Read the NAPS2 install location from the Windows registry (best-effort).
#[cfg(target_os = "windows")]
fn naps2_path_from_registry() -> Option<PathBuf> {
    // Query common uninstall/app registry keys for an InstallLocation.
    let queries = [
        r"HKLM\SOFTWARE\NAPS2",
        r"HKLM\SOFTWARE\WOW6432Node\NAPS2",
        r"HKCU\SOFTWARE\NAPS2",
    ];
    for key in queries {
        let out = Command::new("reg")
            .args(["query", key, "/v", "InstallLocation"])
            .output()
            .ok()?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = text.lines().find(|l| l.contains("InstallLocation")) {
                // Format: "    InstallLocation    REG_SZ    C:\Path\To\NAPS2"
                if let Some(idx) = line.find("REG_SZ") {
                    let dir = line[idx + "REG_SZ".len()..].trim();
                    if !dir.is_empty() {
                        let candidate = Path::new(dir).join("NAPS2.Console.exe");
                        if candidate.exists() {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn naps2_path_from_registry() -> Option<PathBuf> {
    None
}

/// Try to find `NAPS2.Console.exe` automatically: common install dirs, the
/// registry, then PATH. Returns the first existing path found.
pub fn detect_naps2_path() -> Option<String> {
    for candidate in candidate_naps2_paths() {
        if candidate.exists() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    if let Some(p) = naps2_path_from_registry() {
        return Some(p.to_string_lossy().to_string());
    }
    // Finally, see if it is resolvable via PATH.
    if let Ok(out) = Command::new("where").arg("NAPS2.Console.exe").output() {
        if out.status.success() {
            if let Some(first) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = first.trim();
                if !p.is_empty() && Path::new(p).exists() {
                    return Some(p.to_string());
                }
            }
        }
    }
    None
}

/// A detected scanner device and the driver it was found through.
#[derive(Clone, Debug)]
pub struct DetectedDevice {
    pub driver: ScanDriver,
    pub name: String,
}

/// List devices for one specific driver.
pub fn list_devices_for(scanner_path: &str, driver: ScanDriver) -> AppResult<Vec<String>> {
    if !scanner_exists(scanner_path) {
        return Err(AppError::ErrScannerUnavailable(
            "Scanner tool (NAPS2) was not found.".into(),
        ));
    }
    let out = Command::new(scanner_path)
        .arg("--driver")
        .arg(driver.as_flag())
        .arg("--listdevices")
        .output()
        .map_err(|e| AppError::ErrScannerUnavailable(format!("Could not run NAPS2: {e}")))?;

    let stdout = String::from_utf8_lossy(&out.stdout);
    let devices: Vec<String> = stdout
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.to_lowercase().contains("no devices"))
        .map(|l| l.to_string())
        .collect();
    Ok(devices)
}

/// List connected devices across both WIA and TWAIN drivers. This is how an
/// Epson WorkForce (or any installed scanner) is detected without the user
/// touching NAPS2's UI.
pub fn list_all_devices(scanner_path: &str) -> AppResult<Vec<DetectedDevice>> {
    if !scanner_exists(scanner_path) {
        return Err(AppError::ErrScannerUnavailable(
            "Scanner tool (NAPS2) was not found.".into(),
        ));
    }
    let mut out: Vec<DetectedDevice> = Vec::new();
    for driver in ScanDriver::candidates() {
        if let Ok(names) = list_devices_for(scanner_path, driver) {
            for name in names {
                // Avoid listing the same physical device twice if both drivers see it.
                if !out.iter().any(|d| d.name.eq_ignore_ascii_case(&name)) {
                    out.push(DetectedDevice { driver, name });
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_paths_differ() {
        let a = unique_pdf_path("C:/tmp");
        let b = unique_pdf_path("C:/tmp");
        assert_ne!(a, b);
        assert!(a.to_string_lossy().ends_with(".pdf"));
    }

    #[test]
    fn success_requires_output_and_zero_code() {
        assert!(interpret_outcome(Some(0), "", true).is_ok());
    }

    #[test]
    fn detects_missing_scanner() {
        let e = interpret_outcome(Some(1), "No device found", false).unwrap_err();
        assert!(matches!(e, AppError::ErrScannerUnavailable(_)));
    }

    #[test]
    fn detects_cancellation() {
        let e = interpret_outcome(Some(1), "User cancelled the operation", false).unwrap_err();
        assert!(matches!(e, AppError::ErrScanFailed(_)));
    }

    #[test]
    fn no_output_is_scan_failed() {
        let e = interpret_outcome(Some(0), "", false).unwrap_err();
        assert!(matches!(e, AppError::ErrScanFailed(_)));
    }

    fn cfg(profile: &str, driver: Option<ScanDriver>, device: &str) -> ScanConfig {
        ScanConfig {
            scanner_path: "naps2.exe".into(),
            scanner_profile: profile.into(),
            archive_folder: "C:/tmp".into(),
            driver,
            device: device.into(),
            page_size: String::new(),
            dpi: 0,
            bit_depth: String::new(),
            deskew: false,
        }
    }

    fn cfg_quality(page_size: &str, dpi: i64, bit_depth: &str, deskew: bool) -> ScanConfig {
        ScanConfig {
            scanner_path: "naps2.exe".into(),
            scanner_profile: String::new(),
            archive_folder: "C:/tmp".into(),
            driver: None,
            device: String::new(),
            page_size: page_size.into(),
            dpi,
            bit_depth: bit_depth.into(),
            deskew,
        }
    }

    fn args_of(cfg: &ScanConfig, mode: ScanMode) -> Vec<String> {
        build_command(cfg, Path::new("C:/tmp/x.pdf"), mode)
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn profile_used_when_no_device_selected() {
        let args = args_of(&cfg("Default", None, ""), ScanMode::Batch);
        assert!(args.iter().any(|a| a == "--output"));
        assert!(args.iter().any(|a| a == "--profile"));
        assert!(args.iter().any(|a| a == "Default"));
    }

    #[test]
    fn explicit_driver_and_device_take_priority_over_profile() {
        let args = args_of(
            &cfg("Default", Some(ScanDriver::Wia), "EPSON WF-2850"),
            ScanMode::Batch,
        );
        assert!(args.iter().any(|a| a == "--driver"));
        assert!(args.iter().any(|a| a == "wia"));
        assert!(args.iter().any(|a| a == "--device"));
        assert!(args.iter().any(|a| a == "EPSON WF-2850"));
        // Profile is suppressed when a device is explicitly chosen.
        assert!(!args.iter().any(|a| a == "--profile"));
    }

    #[test]
    fn twain_driver_flag() {
        let args = args_of(&cfg("", Some(ScanDriver::Twain), "Scanner X"), ScanMode::Batch);
        assert!(args.iter().any(|a| a == "twain"));
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|w| w[0] == flag && w[1] == value)
    }

    #[test]
    fn single_uses_glass_batch_uses_feeder() {
        let single = args_of(&cfg("", None, ""), ScanMode::Single);
        assert!(has_pair(&single, "--source", "glass"));
        assert!(!single.iter().any(|a| a == "--pagecount"), "no invalid --pagecount flag");

        let batch = args_of(&cfg("", None, ""), ScanMode::Batch);
        assert!(has_pair(&batch, "--source", "feeder"));

        let duplex = args_of(&cfg("", None, ""), ScanMode::Duplex);
        assert!(has_pair(&duplex, "--source", "duplex"));
    }

    #[test]
    fn quality_flags_emitted_when_set() {
        let args = args_of(&cfg_quality("legal", 300, "gray", true), ScanMode::Batch);
        assert!(has_pair(&args, "--pagesize", "legal"), "page size prevents cut-off");
        assert!(has_pair(&args, "--dpi", "300"));
        assert!(has_pair(&args, "--bitdepth", "gray"));
        assert!(args.iter().any(|a| a == "--deskew"));
    }

    #[test]
    fn quality_flags_omitted_when_unset() {
        let args = args_of(&cfg("", None, ""), ScanMode::Batch);
        assert!(!args.iter().any(|a| a == "--pagesize"));
        assert!(!args.iter().any(|a| a == "--dpi"));
        assert!(!args.iter().any(|a| a == "--bitdepth"));
        assert!(!args.iter().any(|a| a == "--deskew"));
    }

    #[test]
    fn noprofile_used_when_scanning_by_device() {
        // No profile + no device -> default settings via --noprofile.
        let args = args_of(&cfg("", Some(ScanDriver::Wia), "EPSON"), ScanMode::Single);
        assert!(args.iter().any(|a| a == "--noprofile"));
        assert!(!args.iter().any(|a| a == "--profile"));
    }

    #[test]
    fn scan_mode_parse() {
        assert!(ScanMode::parse(Some("batch")) == ScanMode::Batch);
        assert!(ScanMode::parse(Some("BATCH")) == ScanMode::Batch);
        assert!(ScanMode::parse(Some("duplex")) == ScanMode::Duplex);
        assert!(ScanMode::parse(Some("DUPLEX")) == ScanMode::Duplex);
        assert!(ScanMode::parse(Some("single")) == ScanMode::Single);
        assert!(ScanMode::parse(None) == ScanMode::Single);
    }

    #[test]
    fn driver_parse_roundtrip() {
        assert_eq!(ScanDriver::parse("wia"), Some(ScanDriver::Wia));
        assert_eq!(ScanDriver::parse("TWAIN"), Some(ScanDriver::Twain));
        assert_eq!(ScanDriver::parse("nope"), None);
        assert_eq!(ScanDriver::Wia.as_flag(), "wia");
        assert_eq!(ScanDriver::Twain.as_flag(), "twain");
    }
}

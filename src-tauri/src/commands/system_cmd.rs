//! System-level commands: connectivity checking and app version.
//!
//! The internet check is dependency-free: it opens a short-timeout TCP
//! connection to a couple of highly-available hosts. A successful handshake to
//! any of them means the machine has working internet (not just a LAN link).

use serde::Serialize;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InternetStatus {
    /// True if any probe host answered within the timeout.
    pub online: bool,
    /// Round-trip of the successful probe in milliseconds (None if offline).
    pub latency_ms: Option<u64>,
    /// Which host answered (for diagnostics), or the last one tried.
    pub via: String,
}

/// Hosts used to confirm real internet. 443 (HTTPS) and 53 (DNS) are almost
/// never blocked, and these anycast IPs avoid a DNS lookup of their own.
const PROBES: &[(&str, &str)] = &[
    ("1.1.1.1:443", "Cloudflare"),
    ("8.8.8.8:53", "Google DNS"),
    ("github.com:443", "GitHub"),
];

fn try_probe(addr: &str, timeout: Duration) -> Option<u64> {
    let start = Instant::now();
    // Resolve (for the hostname probe) then connect with a timeout.
    let sock = addr.to_socket_addrs().ok()?.next()?;
    match TcpStream::connect_timeout(&sock, timeout) {
        Ok(_) => Some(start.elapsed().as_millis() as u64),
        Err(_) => None,
    }
}

/// Check whether the machine currently has internet access.
#[tauri::command]
pub fn check_internet() -> InternetStatus {
    let timeout = Duration::from_millis(2500);
    let mut last = "";
    for (addr, name) in PROBES {
        last = name;
        if let Some(latency_ms) = try_probe(addr, timeout) {
            return InternetStatus {
                online: true,
                latency_ms: Some(latency_ms),
                via: (*name).to_string(),
            };
        }
    }
    InternetStatus {
        online: false,
        latency_ms: None,
        via: last.to_string(),
    }
}

/// Return the running application version (from Cargo/tauri.conf), so the UI can
/// show it next to the update checker.
#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

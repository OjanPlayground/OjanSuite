use crate::models::{DiskOverview, RestrictedPath, ScanModule};
use crate::safety::should_skip_during_scan;
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use jwalk::WalkDir;
use std::ffi::CString;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Returns overall disk capacity for `/` using `statvfs` plus local Time Machine snapshots.
pub fn get_disk_overview() -> DiskOverview {
    let mount = "/";
    let (total_bytes, available_bytes, used_bytes) = statvfs_root(mount).unwrap_or((0, 0, 0));
    let used_percent = if total_bytes > 0 {
        (used_bytes as f64 / total_bytes as f64) * 100.0
    } else {
        0.0
    };

    let time_machine_snapshots = list_local_tm_snapshots();

    DiskOverview {
        mount_point: mount.to_string(),
        total_bytes,
        used_bytes,
        available_bytes,
        used_percent,
        time_machine_snapshots,
    }
}

fn statvfs_root(mount: &str) -> Option<(u64, u64, u64)> {
    let c_path = CString::new(mount).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }

    let block_size = stat.f_frsize as u64;
    let total = (stat.f_blocks as u64).saturating_mul(block_size);
    let available = (stat.f_bavail as u64).saturating_mul(block_size);
    let used = total.saturating_sub(available);
    Some((total, available, used))
}

/// Read-only inspection of local Time Machine snapshots via `tmutil`.
pub fn list_local_tm_snapshots() -> Vec<String> {
    let output = Command::new("tmutil")
        .args(["listlocalsnapshots", "/"])
        .output();

    let Ok(out) = output else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }

    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("com.apple.TimeMachine."))
        .map(ToOwned::to_owned)
        .collect()
}

/// Queries Spotlight `kMDItemLastUsedDate` via `mdls`, falling back to filesystem timestamps.
pub fn get_last_used_date(path: &Path) -> Option<DateTime<Utc>> {
    if let Ok(output) = Command::new("mdls")
        .args(["-raw", "-name", "kMDItemLastUsedDate"])
        .arg(path)
        .output()
    {
        if output.status.success() {
            let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !raw.is_empty() && raw != "(null)" {
                // Typical mdls output: "2026-10-14 08:22:11 +0000"
                if let Ok(dt) = DateTime::parse_from_str(&raw, "%Y-%m-%d %H:%M:%S %z") {
                    return Some(dt.with_timezone(&Utc));
                }
                if let Ok(naive) = NaiveDateTime::parse_from_str(&raw, "%Y-%m-%d %H:%M:%S") {
                    return Some(Utc.from_utc_datetime(&naive));
                }
            }
        }
    }

    get_modified_date(path)
}

/// Returns filesystem modified timestamp (or accessed timestamp if available).
pub fn get_modified_date(path: &Path) -> Option<DateTime<Utc>> {
    let meta = fs::metadata(path).ok()?;
    let st = meta.modified().or_else(|_| meta.accessed()).ok()?;
    Some(DateTime::<Utc>::from(st))
}

/// Reads `CFBundleIdentifier` from a macOS `.app` bundle's `Contents/Info.plist`.
pub fn read_bundle_id(app_path: &Path) -> Option<String> {
    let plist_path = app_path.join("Contents/Info.plist");
    let value = plist::Value::from_file(plist_path).ok()?;
    value
        .as_dictionary()?
        .get("CFBundleIdentifier")?
        .as_string()
        .map(ToOwned::to_owned)
}

/// Checks if an `io::Error` is a macOS TCC / Full Disk Access permission error.
pub fn is_permission_denied(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(libc::EPERM) | Some(libc::EACCES))
}

/// Parallel directory size calculation using `jwalk`.
/// Gracefully skips TCC-restricted directories and records them in `restricted`.
pub fn dir_size_fast(
    root: &Path,
    module: ScanModule,
    restricted: &Mutex<Vec<RestrictedPath>>,
    cancel: &AtomicBool,
) -> u64 {
    if cancel.load(Ordering::Relaxed) || should_skip_during_scan(root) {
        return 0;
    }

    match fs::symlink_metadata(root) {
        Ok(meta) if meta.is_file() => return meta.len(),
        Ok(meta) if meta.file_type().is_symlink() => return 0,
        Err(e) => {
            if is_permission_denied(&e) {
                record_restricted(restricted, root, module, &e.to_string());
            }
            return 0;
        }
        _ => {}
    }

    let mut total: u64 = 0;
    for entry in WalkDir::new(root).skip_hidden(false).follow_links(false) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        match entry {
            Ok(ent) => {
                if ent.file_type().is_file() {
                    if let Ok(meta) = ent.metadata() {
                        total = total.saturating_add(meta.len());
                    }
                }
            }
            Err(err) => {
                if let Some(io_err) = err.io_error() {
                    if is_permission_denied(io_err) {
                        let p = err.path().unwrap_or(root);
                        record_restricted(restricted, p, module, &io_err.to_string());
                    }
                }
            }
        }
    }
    total
}

pub fn record_restricted(
    restricted: &Mutex<Vec<RestrictedPath>>,
    path: &Path,
    module: ScanModule,
    error: &str,
) {
    if let Ok(mut guard) = restricted.lock() {
        // Deduplicate by path so we don't spam the UI banner with nested EPERM errors
        if !guard.iter().any(|r| r.path == path) && guard.len() < 200 {
            guard.push(RestrictedPath {
                path: path.to_path_buf(),
                module,
                error: error.to_string(),
            });
        }
    }
}

/// Helper to check whether a CLI tool exists in PATH.
pub fn command_exists(program: &str) -> bool {
    Command::new("which")
        .arg(program)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

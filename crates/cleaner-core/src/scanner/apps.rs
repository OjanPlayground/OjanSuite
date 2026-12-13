use crate::macos_meta::{
    dir_size_fast, get_last_used_date, get_modified_date, is_permission_denied, read_bundle_id,
    record_restricted,
};
use crate::models::{ActionCategory, RestrictedPath, ScanItem, ScanModule, ScanOptions, UsageStatus};
use chrono::Utc;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Scans `/Applications` and `~/Applications` for heavy apps (> min_app_mb)
/// and detects orphaned app data in `~/Library/{Application Support,Containers,Caches}`.
pub fn scan_apps_and_orphans(
    options: &ScanOptions,
    restricted: &Mutex<Vec<RestrictedPath>>,
    cancel: &AtomicBool,
) -> Vec<ScanItem> {
    let mut items = Vec::new();
    let mut installed_names: HashSet<String> = HashSet::new();
    let mut installed_bundle_ids: HashSet<String> = HashSet::new();

    let min_bytes = options.min_app_mb.saturating_mul(1024 * 1024);
    let now = Utc::now();

    let mut app_dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = dirs::home_dir() {
        app_dirs.push(home.join("Applications"));
    }

    for app_dir in app_dirs {
        if cancel.load(Ordering::Relaxed) || !app_dir.exists() {
            continue;
        }
        let entries = match fs::read_dir(&app_dir) {
            Ok(rd) => rd,
            Err(e) => {
                if is_permission_denied(&e) {
                    record_restricted(restricted, &app_dir, ScanModule::Apps, &e.to_string());
                }
                continue;
            }
        };

        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("app") {
                continue;
            }

            let app_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Unknown App")
                .to_string();

            installed_names.insert(app_name.to_lowercase());
            let bundle_id = read_bundle_id(&path);
            if let Some(ref bid) = bundle_id {
                installed_bundle_ids.insert(bid.to_lowercase());
            }

            let size_bytes = dir_size_fast(&path, ScanModule::Apps, restricted, cancel);
            if size_bytes < min_bytes {
                continue;
            }

            let last_used = get_last_used_date(&path);
            let last_modified = get_modified_date(&path);
            let effective_date = last_used.or(last_modified);

            let days_unused = effective_date
                .map(|dt| (now - dt).num_days())
                .unwrap_or(0);

            let (category, usage_status, reason) = if days_unused >= options.dormancy_days {
                (
                    ActionCategory::UninstallReinstall,
                    UsageStatus::Dormant,
                    format!(
                        "Aplikasi besar tidak dibuka selama {} hari; bisa di-uninstall dan di-install ulang kapan saja.",
                        days_unused
                    ),
                )
            } else if days_unused >= 30 {
                (
                    ActionCategory::UninstallReinstall,
                    UsageStatus::RarelyUsed,
                    format!(
                        "Aplikasi besar jarang dibuka ({} hari lalu); pertimbangkan uninstall jika jarang dibutuhkan.",
                        days_unused
                    ),
                )
            } else {
                (
                    ActionCategory::KeepLocal,
                    UsageStatus::Active,
                    format!("Masih aktif dipakai ({} hari lalu).", days_unused.max(0)),
                )
            };

            items.push(ScanItem {
                id: format!("app:{}", path.display()),
                name: format!("{}.app", app_name),
                path,
                size_bytes,
                last_used,
                last_modified,
                module: ScanModule::Apps,
                category,
                usage_status,
                reason,
                bundle_id,
                maintenance_cmd: None,
                is_directory: true,
            });
        }
    }

    // Orphaned App Data Detector in ~/Library
    if let Some(home) = dirs::home_dir() {
        let orphan_targets = [
            ("Library/Application Support", 100 * 1024 * 1024u64), // >100 MB
            ("Library/Containers", 100 * 1024 * 1024u64),
            ("Library/Caches", 50 * 1024 * 1024u64), // >50 MB
        ];

        // Vendors/system prefixes that should never be flagged as orphans
        let safe_prefixes = [
            "com.apple.",
            "apple",
            "cloudkit",
            "group.com.apple.",
            "crashreporter",
            "knowledge",
            "mobilesync",
            "addressbook",
            "callhistory",
            "clouddocs",
            "dock",
            "fileprovider",
            "google",
            "mozilla",
            "homebrew",
        ];

        for (rel_dir, min_orphan_bytes) in orphan_targets {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let base = home.join(rel_dir);
            let entries = match fs::read_dir(&base) {
                Ok(rd) => rd,
                Err(e) => {
                    if is_permission_denied(&e) {
                        record_restricted(restricted, &base, ScanModule::Apps, &e.to_string());
                    }
                    continue;
                }
            };

            for entry in entries.flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let folder_name = match path.file_name().and_then(|s| s.to_str()) {
                    Some(n) => n.to_string(),
                    None => continue,
                };
                let lower = folder_name.to_lowercase();

                if safe_prefixes.iter().any(|p| lower.starts_with(p)) {
                    continue;
                }

                let matches_installed = installed_names.iter().any(|app| {
                    lower == *app || lower.contains(app) || app.contains(&lower)
                }) || installed_bundle_ids.iter().any(|bid| {
                    lower == *bid || lower.contains(bid)
                });

                if matches_installed {
                    continue;
                }

                let size_bytes = dir_size_fast(&path, ScanModule::Apps, restricted, cancel);
                if size_bytes < min_orphan_bytes {
                    continue;
                }

                let last_modified = get_modified_date(&path);
                let is_cache = rel_dir.contains("Caches");

                items.push(ScanItem {
                    id: format!("orphan:{}", path.display()),
                    name: format!("{} ({})", folder_name, rel_dir.trim_start_matches("Library/")),
                    path,
                    size_bytes,
                    last_used: None,
                    last_modified,
                    module: ScanModule::Apps,
                    category: ActionCategory::SafeToDelete,
                    usage_status: if is_cache {
                        UsageStatus::CacheRegenerative
                    } else {
                        UsageStatus::Orphaned
                    },
                    reason: if is_cache {
                        "Cache aplikasi yang tidak terdeteksi lagi di /Applications (regeneratif & aman dihapus).".to_string()
                    } else {
                        "Kemungkinan sisa data aplikasi yang sudah di-uninstall (tidak cocok dengan app terpasang).".to_string()
                    },
                    bundle_id: None,
                    maintenance_cmd: None,
                    is_directory: true,
                });
            }
        }
    }

    items
}

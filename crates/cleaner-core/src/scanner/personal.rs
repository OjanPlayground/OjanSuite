use crate::macos_meta::{
    dir_size_fast, get_last_used_date, get_modified_date, is_permission_denied, record_restricted,
};
use crate::models::{ActionCategory, RestrictedPath, ScanItem, ScanModule, ScanOptions, UsageStatus};
use chrono::Utc;
use jwalk::WalkDir;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Scans ~/Downloads, ~/Desktop, ~/Documents, ~/Movies, ~/Pictures (incl. Photos Library),
/// and local iOS/iPadOS backups in ~/Library/Application Support/MobileSync/Backup.
pub fn scan_personal_files(
    options: &ScanOptions,
    restricted: &Mutex<Vec<RestrictedPath>>,
    cancel: &AtomicBool,
) -> Vec<ScanItem> {
    let mut items = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return items;
    };

    let min_bytes = options.min_personal_file_mb.saturating_mul(1024 * 1024);
    let now = Utc::now();

    // 1. iOS / iPadOS local device backups
    let backups_dir = home.join("Library/Application Support/MobileSync/Backup");
    if backups_dir.exists() && !cancel.load(Ordering::Relaxed) {
        match fs::read_dir(&backups_dir) {
            Ok(rd) => {
                for entry in rd.flatten() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    let size_bytes = dir_size_fast(&path, ScanModule::Personal, restricted, cancel);
                    if size_bytes < min_bytes {
                        continue;
                    }
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("iOS Backup")
                        .to_string();

                    items.push(ScanItem {
                        id: format!("ios-backup:{}", path.display()),
                        name: format!("Backup iOS/iPadOS ({})", name),
                        path: path.clone(),
                        size_bytes,
                        last_used: None,
                        last_modified: get_modified_date(&path),
                        module: ScanModule::Personal,
                        category: ActionCategory::MoveToExternal,
                        usage_status: UsageStatus::Dormant,
                        reason: "Backup perangkat iOS/iPadOS lokal berukuran besar; pindahkan ke external drive atau iCloud Backup.".to_string(),
                        bundle_id: None,
                        maintenance_cmd: None,
                        is_directory: true,
                    });
                }
            }
            Err(e) => {
                if is_permission_denied(&e) {
                    record_restricted(restricted, &backups_dir, ScanModule::Personal, &e.to_string());
                }
            }
        }
    }

    // 2. Photos Library bundle check in ~/Pictures
    let photos_lib = home.join("Pictures/Photos Library.photoslibrary");
    if photos_lib.exists() && !cancel.load(Ordering::Relaxed) {
        let size_bytes = dir_size_fast(&photos_lib, ScanModule::Personal, restricted, cancel);
        if size_bytes >= min_bytes {
            items.push(ScanItem {
                id: format!("photos:{}", photos_lib.display()),
                name: "Photos Library.photoslibrary".to_string(),
                path: photos_lib.clone(),
                size_bytes,
                last_used: None,
                last_modified: get_modified_date(&photos_lib),
                module: ScanModule::Personal,
                category: ActionCategory::MoveToIcloud,
                usage_status: UsageStatus::Active,
                reason: "Aktifkan iCloud Photos + 'Optimize Mac Storage' di Photos Settings untuk menghemat ruang lokal.".to_string(),
                bundle_id: None,
                maintenance_cmd: None,
                is_directory: true,
            });
        }
    }

    // 3. Large individual files (> min_personal_file_mb) across personal folders
    let scan_roots: Vec<(&str, PathBuf)> = vec![
        ("Downloads", home.join("Downloads")),
        ("Desktop", home.join("Desktop")),
        ("Documents", home.join("Documents")),
        ("Movies", home.join("Movies")),
        ("Pictures", home.join("Pictures")),
    ];

    for (folder_label, root) in scan_roots {
        if cancel.load(Ordering::Relaxed) || !root.exists() {
            continue;
        }

        for entry in WalkDir::new(&root)
            .max_depth(4)
            .skip_hidden(true)
            .follow_links(false)
        {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let ent = match entry {
                Ok(e) => e,
                Err(err) => {
                    if let Some(io_err) = err.io_error() {
                        if is_permission_denied(io_err) {
                            let p = err.path().unwrap_or(&root);
                            record_restricted(restricted, p, ScanModule::Personal, &io_err.to_string());
                        }
                    }
                    continue;
                }
            };

            let path = ent.path();
            // Skip inside Photos Library bundle since we already measured it as a whole
            if path.to_string_lossy().contains(".photoslibrary") {
                continue;
            }
            if !ent.file_type().is_file() {
                continue;
            }

            let Ok(meta) = ent.metadata() else {
                continue;
            };
            let size_bytes = meta.len();
            if size_bytes < min_bytes {
                continue;
            }

            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();

            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Large File")
                .to_string();

            let last_used = get_last_used_date(&path);
            let last_modified = get_modified_date(&path);
            let days_old = last_used
                .or(last_modified)
                .map(|dt| (now - dt).num_days())
                .unwrap_or(0);

            let (category, usage_status, reason) =
                classify_personal_file(folder_label, &ext, days_old, options.dormancy_days);

            items.push(ScanItem {
                id: format!("personal:{}", path.display()),
                name: file_name,
                path,
                size_bytes,
                last_used,
                last_modified,
                module: ScanModule::Personal,
                category,
                usage_status,
                reason,
                bundle_id: None,
                maintenance_cmd: None,
                is_directory: false,
            });
        }
    }

    items
}

fn classify_personal_file(
    folder_label: &str,
    ext: &str,
    days_old: i64,
    dormancy_days: i64,
) -> (ActionCategory, UsageStatus, String) {
    let status = if days_old >= dormancy_days {
        UsageStatus::Dormant
    } else if days_old >= 30 {
        UsageStatus::RarelyUsed
    } else {
        UsageStatus::Active
    };

    // Old installers (.dmg, .pkg, .iso) in Downloads -> Safe to Delete
    if matches!(ext, "dmg" | "pkg" | "iso" | "ipsw") {
        return (
            ActionCategory::SafeToDelete,
            status,
            format!(
                "File installer `.{}` berukuran besar di {}; aman dihapus jika aplikasi sudah terpasang.",
                ext, folder_label
            ),
        );
    }

    // Raw videos / screen recordings / archives -> External / Google Drive
    if matches!(ext, "mov" | "mp4" | "mkv" | "avi" | "zip" | "tar" | "gz" | "7z" | "rar")
        || folder_label == "Movies"
    {
        return (
            ActionCategory::MoveToExternal,
            status,
            format!(
                "File media/arsip besar di {} ({} hari lalu); pindahkan ke Google Drive atau External Drive.",
                folder_label,
                days_old.max(0)
            ),
        );
    }

    // Work documents in Desktop/Documents -> iCloud Drive
    if folder_label == "Documents" || folder_label == "Desktop" {
        return (
            ActionCategory::MoveToIcloud,
            status,
            format!(
                "Dokumen besar di {}; cocok dipindah ke iCloud Drive (Optimize Mac Storage).",
                folder_label
            ),
        );
    }

    (
        ActionCategory::MoveToExternal,
        status,
        format!("File besar di {}; evaluasi untuk dipindah ke cloud/external atau dihapus.", folder_label),
    )
}

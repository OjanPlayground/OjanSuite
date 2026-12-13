use crate::macos_meta::{
    command_exists, dir_size_fast, get_modified_date, is_permission_denied, record_restricted,
};
use crate::models::{
    ActionCategory, MaintenanceCmdId, RestrictedPath, ScanItem, ScanModule, ScanOptions,
    UsageStatus,
};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const MIN_DEV_CACHE_BYTES: u64 = 50 * 1024 * 1024; // 50 MB
const MIN_DORMANT_ARTIFACT_BYTES: u64 = 100 * 1024 * 1024; // 100 MB

/// Scans Xcode, package manager caches, Docker, and dormant code repositories.
pub fn scan_developer_artifacts(
    options: &ScanOptions,
    restricted: &Mutex<Vec<RestrictedPath>>,
    cancel: &AtomicBool,
) -> Vec<ScanItem> {
    let mut items = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return items;
    };

    // 1. Known Xcode & Language/Package Manager Caches
    let known_caches: Vec<(&str, PathBuf, ActionCategory, Option<MaintenanceCmdId>, &str)> = vec![
        (
            "Xcode DerivedData",
            home.join("Library/Developer/Xcode/DerivedData"),
            ActionCategory::SafeToDelete,
            None,
            "Build cache Xcode yang aman dihapus dan akan otomatis dibuat ulang saat build.",
        ),
        (
            "Xcode Archives",
            home.join("Library/Developer/Xcode/Archives"),
            ActionCategory::MoveToExternal,
            None,
            "Arsip build rilis Xcode lama; simpan ke external/cloud jika masih dibutuhkan untuk symbolication.",
        ),
        (
            "Xcode iOS DeviceSupport",
            home.join("Library/Developer/Xcode/iOS DeviceSupport"),
            ActionCategory::SafeToDelete,
            None,
            "Simbol debug versi iOS lama yang tidak lagi dipakai; Xcode akan men-download ulang jika diperlukan.",
        ),
        (
            "CoreSimulator Devices",
            home.join("Library/Developer/CoreSimulator/Devices"),
            ActionCategory::SafeMaintenance,
            Some(MaintenanceCmdId::XcrunSimctlDeleteUnavailable),
            "Data & runtime Simulator iOS; gunakan `xcrun simctl delete unavailable` untuk bersih-bersih aman.",
        ),
        (
            "Homebrew Cache",
            home.join("Library/Caches/Homebrew"),
            ActionCategory::SafeMaintenance,
            Some(MaintenanceCmdId::BrewCleanup),
            "Cache download botol/formula Homebrew; aman dibersihkan dengan `brew cleanup --prune=all`.",
        ),
        (
            "Go Module Cache (go/pkg/mod)",
            home.join("go/pkg/mod"),
            ActionCategory::SafeMaintenance,
            Some(MaintenanceCmdId::GoCleanModcache),
            "Cache modul Go; aman dibersihkan via `go clean -modcache`.",
        ),
        (
            "npm Cache (~/.npm)",
            home.join(".npm"),
            ActionCategory::SafeMaintenance,
            Some(MaintenanceCmdId::NpmCacheVerify),
            "Cache paket lokal npm; aman dibersihkan dengan `npm cache clean --force`.",
        ),
        (
            "pnpm Global Store (~/.pnpm-store)",
            home.join(".pnpm-store"),
            ActionCategory::SafeToDelete,
            None,
            "Store cache pnpm; bisa dibersihkan jika jarang memakai pnpm (`pnpm store prune`).",
        ),
        (
            "Yarn Cache",
            home.join("Library/Caches/Yarn"),
            ActionCategory::SafeToDelete,
            None,
            "Cache paket Yarn regeneratif.",
        ),
        (
            "Python / uv / pip Cache (~/.cache)",
            home.join(".cache"),
            ActionCategory::SafeToDelete,
            None,
            "Cache CLI developer (pip, uv, huggingface, pre-commit); bersifat regeneratif.",
        ),
        (
            "Cargo Registry Cache (~/.cargo/registry)",
            home.join(".cargo/registry"),
            ActionCategory::SafeToDelete,
            None,
            "Cache crate Rust yang di-download Cargo; akan otomatis di-fetch ulang saat `cargo build`.",
        ),
        (
            "Gradle Cache (~/.gradle/caches)",
            home.join(".gradle/caches"),
            ActionCategory::SafeToDelete,
            None,
            "Cache dependensi & daemon Gradle regeneratif.",
        ),
        (
            "Maven Repository (~/.m2/repository)",
            home.join(".m2/repository"),
            ActionCategory::SafeToDelete,
            None,
            "Cache artefak lokal Maven; aman dihapus untuk project Java yang sudah tidak aktif.",
        ),
        (
            "CocoaPods Cache",
            home.join("Library/Caches/CocoaPods"),
            ActionCategory::SafeToDelete,
            None,
            "Cache spec & pod CocoaPods regeneratif.",
        ),
    ];

    for (name, path, category, maint_cmd, reason) in known_caches {
        if cancel.load(Ordering::Relaxed) || !path.exists() {
            continue;
        }
        let size_bytes = dir_size_fast(&path, ScanModule::Developer, restricted, cancel);
        if size_bytes < MIN_DEV_CACHE_BYTES {
            continue;
        }

        items.push(ScanItem {
            id: format!("dev:{}", path.display()),
            name: name.to_string(),
            path: path.clone(),
            size_bytes,
            last_used: None,
            last_modified: get_modified_date(&path),
            module: ScanModule::Developer,
            category,
            usage_status: UsageStatus::CacheRegenerative,
            reason: reason.to_string(),
            bundle_id: None,
            maintenance_cmd: maint_cmd,
            is_directory: true,
        });
    }

    // 2. Docker disk usage inspection (read-only `docker system df`)
    if !cancel.load(Ordering::Relaxed) && command_exists("docker") {
        if let Some(docker_item) = inspect_docker_df() {
            items.push(docker_item);
        }
    }

    // 3. Dormant Code Repositories (heavy node_modules, target, .venv, vendor, build)
    let mut repo_roots = vec![
        home.join("Projects"),
        home.join("Developer"),
        home.join("Workspace"),
        home.join("Code"),
    ];
    for extra in &options.custom_repo_roots {
        if !repo_roots.contains(extra) {
            repo_roots.push(extra.clone());
        }
    }

    let now = Utc::now();
    for root in repo_roots {
        if cancel.load(Ordering::Relaxed) || !root.exists() {
            continue;
        }
        scan_dormant_repos_in_root(&root, options, now, restricted, cancel, &mut items);
    }

    items
}

fn inspect_docker_df() -> Option<ScanItem> {
    let output = Command::new("docker")
        .args(["system", "df", "--format", "{{json .}}"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut total_reclaimable: u64 = 0;

    for line in stdout.lines() {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
            if let Some(rec) = val.get("Reclaimable").and_then(|v| v.as_str()) {
                total_reclaimable = total_reclaimable.saturating_add(parse_docker_size(rec));
            }
        }
    }

    if total_reclaimable < MIN_DEV_CACHE_BYTES {
        return None;
    }

    Some(ScanItem {
        id: "dev:docker-reclaimable".to_string(),
        name: "Docker Reclaimable Images / Containers / Build Cache".to_string(),
        path: PathBuf::from("/var/run/docker.sock"),
        size_bytes: total_reclaimable,
        last_used: None,
        last_modified: None,
        module: ScanModule::Developer,
        category: ActionCategory::SafeMaintenance,
        usage_status: UsageStatus::CacheRegenerative,
        reason: "Docker melaporkan ruang reclaimable dari image/container/cache tak terpakai. Jalankan `docker system prune -f`.".to_string(),
        bundle_id: None,
        maintenance_cmd: Some(MaintenanceCmdId::DockerSystemPrune),
        is_directory: false,
    })
}

/// Parses strings like "2.45GB (60%)" or "512MB" into bytes.
pub fn parse_docker_size(s: &str) -> u64 {
    let token = s.split_whitespace().next().unwrap_or("");
    let num_end = token
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(token.len());
    let num: f64 = token[..num_end].parse().unwrap_or(0.0);
    let unit = token[num_end..].to_uppercase();
    let mult = match unit.as_str() {
        "TB" | "T" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "GB" | "G" => 1024.0 * 1024.0 * 1024.0,
        "MB" | "M" => 1024.0 * 1024.0,
        "KB" | "K" => 1024.0,
        _ => 1.0,
    };
    (num * mult) as u64
}

fn scan_dormant_repos_in_root(
    root: &Path,
    options: &ScanOptions,
    now: chrono::DateTime<Utc>,
    restricted: &Mutex<Vec<RestrictedPath>>,
    cancel: &AtomicBool,
    out: &mut Vec<ScanItem>,
) {
    let entries = match fs::read_dir(root) {
        Ok(rd) => rd,
        Err(e) => {
            if is_permission_denied(&e) {
                record_restricted(restricted, root, ScanModule::Developer, &e.to_string());
            }
            return;
        }
    };

    let artifact_dirs = ["node_modules", "target", ".venv", "venv", "vendor", "build"];

    for entry in entries.flatten() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let repo_path = entry.path();
        if !repo_path.is_dir() {
            continue;
        }

        let repo_name = repo_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("repo")
            .to_string();

        let repo_modified = get_modified_date(&repo_path);
        let days_idle = repo_modified.map(|dt| (now - dt).num_days()).unwrap_or(0);

        for art in artifact_dirs {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let art_path = repo_path.join(art);
            if !art_path.is_dir() {
                continue;
            }
            let size_bytes = dir_size_fast(&art_path, ScanModule::Developer, restricted, cancel);
            if size_bytes < MIN_DORMANT_ARTIFACT_BYTES {
                continue;
            }

            let is_dormant = days_idle >= options.dormancy_days;
            let (category, usage_status, reason) = if is_dormant {
                (
                    ActionCategory::SafeToDelete,
                    UsageStatus::Dormant,
                    format!(
                        "Artefak build `{}` pada project dorman ({} hari tidak disentuh); aman dihapus dan di-install/build ulang nanti.",
                        art, days_idle
                    ),
                )
            } else {
                (
                    ActionCategory::KeepLocal,
                    UsageStatus::Active,
                    format!(
                        "Artefak `{}` dari project yang masih aktif ({} hari lalu).",
                        art,
                        days_idle.max(0)
                    ),
                )
            };

            out.push(ScanItem {
                id: format!("repo-art:{}", art_path.display()),
                name: format!("{}/{}", repo_name, art),
                path: art_path,
                size_bytes,
                last_used: None,
                last_modified: repo_modified,
                module: ScanModule::Developer,
                category,
                usage_status,
                reason,
                bundle_id: None,
                maintenance_cmd: None,
                is_directory: true,
            });
        }
    }
}

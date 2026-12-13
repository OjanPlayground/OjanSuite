use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The 6 actionable storage optimization categories (Indonesian UI labels + metadata).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionCategory {
    /// 🗑️ Baiknya Dihapus Permanen (Safe to Delete)
    SafeToDelete,
    /// 📱 Baiknya Uninstall / Reinstall Nanti (Unused Heavy Apps)
    UninstallReinstall,
    /// ☁️ Baiknya Dipindah ke iCloud Drive (Optimize Mac Storage)
    MoveToIcloud,
    /// 📁 Baiknya Dipindah ke Google Drive / External Drive
    MoveToExternal,
    /// 🧹 Baiknya Dibersihkan via Perintah Bawaan (Safe Maintenance Commands)
    SafeMaintenance,
    /// 🔒 Jangan Dihapus / Dipindah (Keep Local)
    KeepLocal,
}

impl ActionCategory {
    pub fn label_id(&self) -> &'static str {
        match self {
            Self::SafeToDelete => "Baiknya Dihapus Permanen (Safe to Delete)",
            Self::UninstallReinstall => "Baiknya Uninstall / Reinstall Nanti (Unused Heavy Apps)",
            Self::MoveToIcloud => "Baiknya Dipindah ke iCloud Drive (Optimize Mac Storage)",
            Self::MoveToExternal => "Baiknya Dipindah ke Google Drive / Cloud / External Drive",
            Self::SafeMaintenance => "Baiknya Dibersihkan via Perintah Bawaan (Safe Maintenance)",
            Self::KeepLocal => "Jangan Dihapus / Dipindah (Keep Local)",
        }
    }

    pub fn emoji(&self) -> &'static str {
        match self {
            Self::SafeToDelete => "🗑️",
            Self::UninstallReinstall => "📱",
            Self::MoveToIcloud => "☁️",
            Self::MoveToExternal => "📁",
            Self::SafeMaintenance => "🧹",
            Self::KeepLocal => "🔒",
        }
    }

    pub fn is_selectable_for_trash(&self) -> bool {
        matches!(self, Self::SafeToDelete | Self::UninstallReinstall)
    }

    pub fn all() -> [ActionCategory; 6] {
        [
            Self::SafeToDelete,
            Self::UninstallReinstall,
            Self::MoveToIcloud,
            Self::MoveToExternal,
            Self::SafeMaintenance,
            Self::KeepLocal,
        ]
    }
}

/// Which scanner module discovered an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanModule {
    Disk,
    Apps,
    Developer,
    Personal,
}

/// Usage status badge shown in the Indonesian audit table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageStatus {
    Active,
    RarelyUsed,
    Dormant,
    Orphaned,
    CacheRegenerative,
    Protected,
}

impl UsageStatus {
    pub fn label_id(&self) -> &'static str {
        match self {
            Self::Active => "Aktif Dipakai",
            Self::RarelyUsed => "Jarang Dipakai",
            Self::Dormant => "Tidak Aktif (>60 hari)",
            Self::Orphaned => "Sisa App Terhapus (Orphan)",
            Self::CacheRegenerative => "Cache Regeneratif",
            Self::Protected => "Dilindungi (Keep Local)",
        }
    }
}

/// Strongly-typed allowlist of official safe maintenance commands.
/// Never accepts arbitrary shell strings from the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaintenanceCmdId {
    BrewCleanup,
    GoCleanModcache,
    DockerSystemPrune,
    XcrunSimctlDeleteUnavailable,
    NpmCacheVerify,
}

impl MaintenanceCmdId {
    pub fn display_command(&self) -> &'static str {
        match self {
            Self::BrewCleanup => "brew cleanup --prune=all",
            Self::GoCleanModcache => "go clean -modcache",
            Self::DockerSystemPrune => "docker system prune -f",
            Self::XcrunSimctlDeleteUnavailable => "xcrun simctl delete unavailable",
            Self::NpmCacheVerify => "npm cache clean --force",
        }
    }

    pub fn program_and_args(&self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::BrewCleanup => ("brew", &["cleanup", "--prune=all"]),
            Self::GoCleanModcache => ("go", &["clean", "-modcache"]),
            Self::DockerSystemPrune => ("docker", &["system", "prune", "-f"]),
            Self::XcrunSimctlDeleteUnavailable => ("xcrun", &["simctl", "delete", "unavailable"]),
            Self::NpmCacheVerify => ("npm", &["cache", "clean", "--force"]),
        }
    }

    pub fn description_id(&self) -> &'static str {
        match self {
            Self::BrewCleanup => "Bersihkan versi lama & cache download Homebrew",
            Self::GoCleanModcache => "Bersihkan cache modul Go (akan di-download ulang saat build)",
            Self::DockerSystemPrune => "Hapus stopped containers, unused networks & dangling images",
            Self::XcrunSimctlDeleteUnavailable => "Hapus runtime/device Xcode Simulator yang sudah usang",
            Self::NpmCacheVerify => "Bersihkan cache lokal npm (~/.npm)",
        }
    }
}

/// A single discovered storage item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanItem {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub last_used: Option<DateTime<Utc>>,
    pub last_modified: Option<DateTime<Utc>>,
    pub module: ScanModule,
    pub category: ActionCategory,
    pub usage_status: UsageStatus,
    pub reason: String,
    pub bundle_id: Option<String>,
    pub maintenance_cmd: Option<MaintenanceCmdId>,
    pub is_directory: bool,
}

/// A folder or file skipped due to macOS 26 TCC / Full Disk Access boundaries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestrictedPath {
    pub path: PathBuf,
    pub module: ScanModule,
    pub error: String,
}

/// High-level disk stats + local Time Machine snapshots.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskOverview {
    pub mount_point: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub used_percent: f64,
    pub time_machine_snapshots: Vec<String>,
}

/// Reclaimable bytes aggregated per ActionCategory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategorySummary {
    pub category: ActionCategory,
    pub label_id: String,
    pub emoji: String,
    pub item_count: usize,
    pub total_bytes: u64,
}

/// Complete output of a scan run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub generated_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub disk: DiskOverview,
    pub items: Vec<ScanItem>,
    pub summaries: Vec<CategorySummary>,
    pub total_reclaimable_bytes: u64,
    pub restricted_paths: Vec<RestrictedPath>,
    pub cancelled: bool,
}

/// Options passed from UI to start a scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanOptions {
    pub scan_apps: bool,
    pub scan_developer: bool,
    pub scan_personal: bool,
    /// Days without use/modification before marking dormant (default: 60).
    pub dormancy_days: i64,
    /// Minimum app size in MB to flag (default: 500).
    pub min_app_mb: u64,
    /// Minimum personal file size in MB to flag (default: 300).
    pub min_personal_file_mb: u64,
    /// Additional roots to scan for dormant dev repos.
    pub custom_repo_roots: Vec<PathBuf>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            scan_apps: true,
            scan_developer: true,
            scan_personal: true,
            dormancy_days: 60,
            min_app_mb: 500,
            min_personal_file_mb: 300,
            custom_repo_roots: Vec::new(),
        }
    }
}

/// Streaming progress payload emitted during scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub module: ScanModule,
    pub phase_label: String,
    pub current_path: String,
    pub found_items: usize,
    pub found_bytes: u64,
    pub percent: u8,
}

/// Result of dry-run validation before any cleanup execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DryRunPreview {
    pub valid_paths: Vec<PathBuf>,
    pub rejected_paths: Vec<(PathBuf, String)>,
    pub total_bytes: u64,
    pub item_count: usize,
}

/// Result of moving items to macOS Finder Trash.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupResult {
    pub trashed_paths: Vec<PathBuf>,
    pub failed_paths: Vec<(PathBuf, String)>,
    pub freed_bytes: u64,
}

/// Streaming log line for allowlisted maintenance commands.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceLogLine {
    pub cmd_id: MaintenanceCmdId,
    pub stream: String,
    pub line: String,
}

/// Final outcome of running an allowlisted maintenance command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceResult {
    pub cmd_id: MaintenanceCmdId,
    pub command_display: String,
    pub exit_code: Option<i32>,
    pub success: bool,
    pub output_lines: Vec<String>,
}

/// Format bytes cleanly as human-readable string (e.g., "1.42 GB").
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

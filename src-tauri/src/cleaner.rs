//! Cleaner IPC (`cleaner_*`), ported from OjanCleaner. All safety checks live in cleaner-core.
use cleaner_core::cleaner::{execute_trash, preview_cleanup, run_maintenance_command};
use cleaner_core::macos_meta::get_disk_overview;
use cleaner_core::models::{
    CleanupResult, DiskOverview, DryRunPreview, MaintenanceCmdId, MaintenanceResult, ScanOptions,
    ScanReport,
};
use cleaner_core::report::render_markdown_report;
use cleaner_core::scanner::run_full_scan;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[derive(Default)]
pub struct CleanerState {
    pub cancel_flag: Arc<AtomicBool>,
}

#[tauri::command]
pub async fn cleaner_get_disk_overview() -> Result<DiskOverview, String> {
    tokio::task::spawn_blocking(get_disk_overview)
        .await
        .map_err(|e| format!("Gagal membaca info disk: {}", e))
}

#[tauri::command]
pub async fn cleaner_start_scan(
    app: AppHandle,
    state: State<'_, CleanerState>,
    options: ScanOptions,
) -> Result<ScanReport, String> {
    let cancel = state.cancel_flag.clone();
    cancel.store(false, Ordering::Relaxed);
    tokio::task::spawn_blocking(move || {
        run_full_scan(&options, &cancel, |progress| {
            let _ = app.emit("cleaner:scan_progress", progress);
        })
    })
    .await
    .map_err(|e| format!("Scan task gagal: {}", e))
}

#[tauri::command]
pub fn cleaner_cancel_scan(state: State<'_, CleanerState>) {
    state.cancel_flag.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub async fn cleaner_preview_cleanup(paths: Vec<PathBuf>) -> Result<DryRunPreview, String> {
    tokio::task::spawn_blocking(move || preview_cleanup(&paths))
        .await
        .map_err(|e| format!("Dry-run gagal: {}", e))
}

#[tauri::command]
pub async fn cleaner_execute_trash(paths: Vec<PathBuf>) -> Result<CleanupResult, String> {
    tokio::task::spawn_blocking(move || execute_trash(&paths))
        .await
        .map_err(|e| format!("Gagal memindahkan ke Trash: {}", e))
}

#[tauri::command]
pub async fn cleaner_run_maintenance(
    app: AppHandle,
    cmd_id: MaintenanceCmdId,
) -> Result<MaintenanceResult, String> {
    Ok(run_maintenance_command(cmd_id, |log_line| {
        let _ = app.emit("cleaner:maintenance_log", log_line);
    })
    .await)
}

#[tauri::command]
pub fn cleaner_export_markdown_report(report: ScanReport, target_path: PathBuf) -> Result<(), String> {
    let md = render_markdown_report(&report);
    fs::write(&target_path, md).map_err(|e| format!("Gagal menyimpan laporan Markdown: {}", e))
}

//! Shield IPC (`shield_*`), ported from OjanShield. Safety, quarantine and vault crypto live in shield-core.
use shield_core::models::{
    BreachCheckResult, MalwareScanReport, MediaAccessEvent, NetworkConnection, QuarantineRecord,
    RansomwareAlert, RansomwareStatus, ScamCheckResult, ScanKind, SecurityPostureReport,
    ShredResult, VaultEntry, VaultStatus,
};
use shield_core::network::{analyze_scam_or_url, list_active_connections};
use shield_core::privacy::inspect_webcam_and_mic_status;
use shield_core::quarantine::QuarantineVault;
use shield_core::ransomware::{default_protected_folders, RansomwareGuard};
use shield_core::report::render_security_report_md;
use shield_core::models::{PersistenceEntry, RestrictedPath};
use shield_core::scanner::{audit_macos_persistence, run_malware_scan};
use shield_core::shredder::shred_files;
use shield_core::vault::{check_password_breach_k_anonymity, generate_strong_password, PasswordVault};
use shield_core::vulnerability::run_vulnerability_audit;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

pub struct ShieldState {
    pub scan_cancel: Arc<AtomicBool>,
    pub whitelist: Mutex<HashSet<PathBuf>>,
    pub ransomware_guard: Mutex<RansomwareGuard>,
    pub password_vault: Mutex<PasswordVault>,
    pub quarantine: QuarantineVault,
}

impl Default for ShieldState {
    fn default() -> Self {
        Self {
            scan_cancel: Arc::new(AtomicBool::new(false)),
            whitelist: Mutex::new(HashSet::new()),
            ransomware_guard: Mutex::new(RansomwareGuard::default()),
            password_vault: Mutex::new(PasswordVault::default_location()),
            quarantine: QuarantineVault::default_location(),
        }
    }
}

#[tauri::command]
pub async fn shield_run_vulnerability_audit() -> Result<SecurityPostureReport, String> {
    tokio::task::spawn_blocking(run_vulnerability_audit)
        .await
        .map_err(|e| format!("Audit postur gagal: {}", e))
}

#[tauri::command]
pub async fn shield_start_malware_scan(
    app: AppHandle,
    state: State<'_, ShieldState>,
    kind: ScanKind,
    custom_path: Option<PathBuf>,
) -> Result<MalwareScanReport, String> {
    let cancel = state.scan_cancel.clone();
    cancel.store(false, Ordering::Relaxed);
    let wl = state
        .whitelist
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    tokio::task::spawn_blocking(move || {
        run_malware_scan(kind, custom_path, &wl, &cancel, |progress| {
            let _ = app.emit("shield:scan_progress", progress);
        })
    })
    .await
    .map_err(|e| format!("Malware scan gagal: {}", e))
}

#[tauri::command]
pub fn shield_cancel_malware_scan(state: State<'_, ShieldState>) {
    state.scan_cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn shield_whitelist_path(state: State<'_, ShieldState>, path: PathBuf) -> Result<(), String> {
    state
        .whitelist
        .lock()
        .map_err(|_| "Gagal mengunci whitelist".to_string())?
        .insert(path);
    Ok(())
}

#[tauri::command]
pub fn shield_toggle_ransomware_guard(
    app: AppHandle,
    state: State<'_, ShieldState>,
    enable: bool,
) -> Result<RansomwareStatus, String> {
    let mut guard = state
        .ransomware_guard
        .lock()
        .map_err(|_| "Gagal mengunci RansomwareGuard".to_string())?;

    if enable {
        let folders = default_protected_folders();
        guard.start(folders, move |alert| {
            let _ = app.emit("shield:ransomware_alert", alert);
        })
    } else {
        guard.stop();
        Ok(guard.status())
    }
}

#[tauri::command]
pub fn shield_get_ransomware_status(
    state: State<'_, ShieldState>,
) -> Result<(RansomwareStatus, Vec<RansomwareAlert>), String> {
    let guard = state
        .ransomware_guard
        .lock()
        .map_err(|_| "Gagal membaca RansomwareGuard".to_string())?;
    Ok((guard.status(), guard.recent_alerts()))
}

#[tauri::command]
pub async fn shield_list_network_connections() -> Result<Vec<NetworkConnection>, String> {
    tokio::task::spawn_blocking(list_active_connections)
        .await
        .map_err(|e| format!("Gagal membaca koneksi jaringan: {}", e))
}

#[tauri::command]
pub async fn shield_inspect_media_access() -> Result<Vec<MediaAccessEvent>, String> {
    tokio::task::spawn_blocking(inspect_webcam_and_mic_status)
        .await
        .map_err(|e| format!("Gagal memeriksa webcam/mikrofon: {}", e))
}

#[tauri::command]
pub fn shield_analyze_scam(input: String) -> ScamCheckResult {
    analyze_scam_or_url(&input)
}

#[tauri::command]
pub fn shield_quarantine_file(
    state: State<'_, ShieldState>,
    path: PathBuf,
    threat_name: String,
) -> Result<QuarantineRecord, String> {
    state.quarantine.quarantine_file(&path, &threat_name)
}

#[tauri::command]
pub fn shield_list_quarantine(state: State<'_, ShieldState>) -> Vec<QuarantineRecord> {
    state.quarantine.list()
}

#[tauri::command]
pub fn shield_restore_quarantine(state: State<'_, ShieldState>, id: String) -> Result<PathBuf, String> {
    state.quarantine.restore_file(&id)
}

#[tauri::command]
pub fn shield_delete_quarantine(state: State<'_, ShieldState>, id: String) -> Result<(), String> {
    state.quarantine.delete_permanently(&id)
}

#[tauri::command]
pub async fn shield_shred_files(paths: Vec<PathBuf>) -> Result<ShredResult, String> {
    tokio::task::spawn_blocking(move || shred_files(&paths))
        .await
        .map_err(|e| format!("File shredder gagal: {}", e))
}

#[tauri::command]
pub fn shield_vault_status(state: State<'_, ShieldState>) -> Result<VaultStatus, String> {
    Ok(state
        .password_vault
        .lock()
        .map_err(|_| "Vault lock error".to_string())?
        .status())
}

#[tauri::command]
pub fn shield_vault_unlock(
    state: State<'_, ShieldState>,
    master_password: String,
) -> Result<VaultStatus, String> {
    state
        .password_vault
        .lock()
        .map_err(|_| "Vault lock error".to_string())?
        .init_or_unlock(&master_password)
}

#[tauri::command]
pub fn shield_vault_lock(state: State<'_, ShieldState>) -> Result<VaultStatus, String> {
    let mut v = state
        .password_vault
        .lock()
        .map_err(|_| "Vault lock error".to_string())?;
    v.lock();
    Ok(v.status())
}

#[tauri::command]
pub fn shield_vault_list(state: State<'_, ShieldState>) -> Result<Vec<VaultEntry>, String> {
    state
        .password_vault
        .lock()
        .map_err(|_| "Vault lock error".to_string())?
        .list_entries()
}

#[tauri::command]
pub fn shield_vault_add(
    state: State<'_, ShieldState>,
    title: String,
    username: String,
    password: String,
    url: String,
    notes: String,
) -> Result<VaultEntry, String> {
    state
        .password_vault
        .lock()
        .map_err(|_| "Vault lock error".to_string())?
        .add_entry(title, username, password, url, notes)
}

#[tauri::command]
pub fn shield_vault_delete(state: State<'_, ShieldState>, id: String) -> Result<(), String> {
    state
        .password_vault
        .lock()
        .map_err(|_| "Vault lock error".to_string())?
        .delete_entry(&id)
}

#[tauri::command]
pub fn shield_generate_password(length: usize, include_symbols: bool) -> String {
    generate_strong_password(length, include_symbols)
}

#[tauri::command]
pub async fn shield_check_password_breach(password: String) -> Result<BreachCheckResult, String> {
    check_password_breach_k_anonymity(&password).await
}

#[tauri::command]
pub fn shield_export_security_report(
    posture: Option<SecurityPostureReport>,
    scan: Option<MalwareScanReport>,
    target_path: PathBuf,
) -> Result<(), String> {
    let md = render_security_report_md(posture.as_ref(), scan.as_ref());
    fs::write(&target_path, md).map_err(|e| format!("Gagal menyimpan laporan: {}", e))
}

#[tauri::command]
pub async fn shield_audit_persistence() -> Result<(Vec<PersistenceEntry>, Vec<RestrictedPath>), String> {
    tokio::task::spawn_blocking(|| {
        let mut restricted = Vec::new();
        let entries = audit_macos_persistence(&mut restricted);
        (entries, restricted)
    })
    .await
    .map_err(|e| format!("Audit persistence gagal: {}", e))
}

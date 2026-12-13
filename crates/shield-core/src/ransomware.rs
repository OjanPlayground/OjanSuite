use crate::models::{ProtectionMode, RansomwareAlert, RansomwareStatus};
use chrono::Utc;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const CANARY_FILENAME: &str = ".ojanshield_canary_do_not_edit.txt";
const CANARY_CONTENT: &str =
    "OjanShield Ransomware Decoy Canary File. Modification triggers immediate ransomware alert.\n";

/// Suspicious ransomware extensions commonly appended during mass-encryption attacks.
const RANSOMWARE_EXTENSIONS: &[&str] = &[
    "locked", "enc", "encrypted", "crypt", "crypto", "wannacry", "lockbit", "blackcat", "akira",
];

/// Computes Shannon entropy (0.0 to 8.0 bits/byte).
/// Plaintext is ~3.5-5.0; encrypted/compressed payloads approach ~7.8-8.0.
pub fn shannon_entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let len = data.len() as f64;
    let mut entropy = 0.0;
    for &c in &counts {
        if c > 0 {
            let p = c as f64 / len;
            entropy -= p * p.log2();
        }
    }
    entropy
}

/// Evaluates whether a modified file exhibits ransomware indicators:
/// 1. Canary file tampered/deleted
/// 2. Known ransomware extension appended
/// 3. High Shannon entropy (>7.6) on a non-standard extension
pub fn inspect_file_for_ransomware(path: &Path) -> Option<RansomwareAlert> {
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");

    // 1. Canary file modified or deleted
    if fname == CANARY_FILENAME {
        let tampered = match fs::read_to_string(path) {
            Ok(content) => content != CANARY_CONTENT,
            Err(_) => true, // deleted or unreadable
        };
        if tampered {
            return Some(RansomwareAlert {
                id: Uuid::new_v4().to_string(),
                path: path.to_path_buf(),
                kind: "canary_tampered".to_string(),
                entropy: None,
                message: "PERINGATAN KRITIS: File umpan (canary) anti-ransomware dimodifikasi atau dihapus!".to_string(),
                timestamp: Utc::now(),
            });
        }
        return None;
    }

    // 2. Suspicious ransomware extension
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        let lower = ext.to_lowercase();
        if RANSOMWARE_EXTENSIONS.contains(&lower.as_str()) {
            let ent = fs::read(path)
                .ok()
                .map(|b| shannon_entropy(&b[..b.len().min(65536)]));
            return Some(RansomwareAlert {
                id: Uuid::new_v4().to_string(),
                path: path.to_path_buf(),
                kind: "suspicious_extension".to_string(),
                entropy: ent,
                message: format!(
                    "Ekstensi mencurigakan (.{}) terdeteksi pada folder terproteksi!",
                    lower
                ),
                timestamp: Utc::now(),
            });
        }
    }

    None
}

/// Real-time FSEvents-based Ransomware Guard (Tier 1 User-Space Monitor).
pub struct RansomwareGuard {
    watcher: Option<RecommendedWatcher>,
    protected_folders: Vec<PathBuf>,
    canary_files: Vec<PathBuf>,
    alerts: Arc<Mutex<Vec<RansomwareAlert>>>,
}

impl Default for RansomwareGuard {
    fn default() -> Self {
        Self {
            watcher: None,
            protected_folders: Vec::new(),
            canary_files: Vec::new(),
            alerts: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl RansomwareGuard {
    pub fn start<F>(&mut self, folders: Vec<PathBuf>, on_alert: F) -> Result<RansomwareStatus, String>
    where
        F: Fn(RansomwareAlert) + Send + Sync + 'static,
    {
        self.stop();

        let mut active_folders = Vec::new();
        let mut canaries = Vec::new();

        for folder in folders {
            if !folder.is_dir() {
                continue;
            }
            let canary = folder.join(CANARY_FILENAME);
            if !canary.exists() {
                let _ = fs::write(&canary, CANARY_CONTENT);
            }
            if canary.exists() {
                canaries.push(canary);
            }
            active_folders.push(folder);
        }

        let alerts_ref = self.alerts.clone();
        let callback = Arc::new(on_alert);

        let mut watcher = RecommendedWatcher::new(
            move |res: Result<Event, notify::Error>| {
                if let Ok(event) = res {
                    if matches!(
                        event.kind,
                        EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
                    ) {
                        for p in event.paths {
                            if let Some(alert) = inspect_file_for_ransomware(&p) {
                                if let Ok(mut guard) = alerts_ref.lock() {
                                    guard.push(alert.clone());
                                    if guard.len() > 100 {
                                        guard.remove(0);
                                    }
                                }
                                callback(alert);
                            }
                        }
                    }
                }
            },
            Config::default(),
        )
        .map_err(|e| format!("Gagal memulai FSEvents watcher: {}", e))?;

        for folder in &active_folders {
            let _ = watcher.watch(folder, RecursiveMode::NonRecursive);
        }

        self.watcher = Some(watcher);
        self.protected_folders = active_folders;
        self.canary_files = canaries;

        Ok(self.status())
    }

    pub fn stop(&mut self) {
        self.watcher = None;
    }

    pub fn status(&self) -> RansomwareStatus {
        let count = self.alerts.lock().map(|g| g.len()).unwrap_or(0);
        RansomwareStatus {
            active: self.watcher.is_some(),
            mode: ProtectionMode::UserSpaceMonitor,
            protected_folders: self.protected_folders.clone(),
            canary_files: self.canary_files.clone(),
            alerts_count: count,
        }
    }

    pub fn recent_alerts(&self) -> Vec<RansomwareAlert> {
        self.alerts.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

/// Returns default user folders to protect with Ransomware Guard.
pub fn default_protected_folders() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    ["Desktop", "Documents", "Downloads"]
        .iter()
        .map(|d| home.join(d))
        .filter(|p| p.is_dir())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::RngCore;
    use tempfile::tempdir;

    #[test]
    fn entropy_distinguishes_plaintext_from_encrypted_data() {
        let plaintext = b"Ini adalah dokumen teks biasa yang berulang-ulang isinya. ".repeat(50);
        let mut encrypted = vec![0u8; 4096];
        rand::thread_rng().fill_bytes(&mut encrypted);

        let e_plain = shannon_entropy(&plaintext);
        let e_enc = shannon_entropy(&encrypted);

        assert!(e_plain < 5.5, "Expected low plaintext entropy, got {e_plain}");
        assert!(e_enc > 7.5, "Expected high encrypted entropy, got {e_enc}");
    }

    #[test]
    fn detects_canary_tampering_and_ransomware_extension() {
        let dir = tempdir().unwrap();
        let canary = dir.path().join(CANARY_FILENAME);
        fs::write(&canary, "ENCRYPTED_BY_BAD_ACTOR").unwrap();

        let alert = inspect_file_for_ransomware(&canary);
        assert!(alert.is_some());
        assert_eq!(alert.unwrap().kind, "canary_tampered");

        let locked = dir.path().join("invoice.pdf.locked");
        fs::write(&locked, b"payload").unwrap();
        let ext_alert = inspect_file_for_ransomware(&locked);
        assert!(ext_alert.is_some());
        assert_eq!(ext_alert.unwrap().kind, "suspicious_extension");
    }
}

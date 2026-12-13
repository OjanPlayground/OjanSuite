use crate::models::{
    MalwareScanReport, PersistenceEntry, RestrictedPath, ScanKind, ScanProgress, ThreatFinding,
    ThreatSeverity, ThreatSource,
};
use crate::safety::{is_permission_denied, is_protected_system_path};
use aho_corasick::AhoCorasick;
use chrono::Utc;
use jwalk::WalkDir;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use uuid::Uuid;

/// Max file size read into memory for signature scanning (25 MB) so scans stay fast.
const MAX_SCAN_FILE_BYTES: u64 = 25 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct SignatureRule {
    pub name: &'static str,
    pub title: &'static str,
    pub severity: ThreatSeverity,
    pub patterns: &'static [&'static str],
    pub require_all: bool,
    pub description: &'static str,
}

/// Built-in YARA-style signature rules covering EICAR test string and real macOS threat indicators.
pub fn builtin_rules() -> Vec<SignatureRule> {
    vec![
        SignatureRule {
            name: "EICAR_Standard_Test_File",
            title: "EICAR Anti-Malware Test File",
            severity: ThreatSeverity::Critical,
            patterns: &[
                "X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*",
            ],
            require_all: true,
            description: "Standar file uji antivirus EICAR terdeteksi (aman untuk verifikasi mesin scanner).",
        },
        SignatureRule {
            name: "MacOS_AMOS_Keychain_Stealer",
            title: "Indikator Pencuri Keychain / Browser macOS (Stealer)",
            severity: ThreatSeverity::Critical,
            patterns: &[
                "osascript",
                "display dialog",
                "with hidden answer",
                "login.keychain-db",
            ],
            require_all: true,
            description: "Skrip mencurigakan meminta password via osascript dan menargetkan Keychain macOS.",
        },
        SignatureRule {
            name: "MacOS_Reverse_Shell_Bash",
            title: "Indikator Reverse Shell (/dev/tcp)",
            severity: ThreatSeverity::High,
            patterns: &["/dev/tcp/", "bash -i"],
            require_all: true,
            description: "Pola perintah reverse shell interaktif terdeteksi di dalam skrip/file.",
        },
        SignatureRule {
            name: "MacOS_Curl_Pipe_Hidden_Exec",
            title: "Dropper Eksekusi Skrip Tersembunyi (curl | sh + xattr)",
            severity: ThreatSeverity::High,
            patterns: &["xattr -c", "chmod +x", "curl -fsSL"],
            require_all: true,
            description: "Pola dropper yang menghapus macOS quarantine flag (xattr) dan mengeksekusi payload unduhan.",
        },
        SignatureRule {
            name: "CryptoMiner_Stratum_Config",
            title: "Indikator Cryptominer (Stratum Pool / XMRig)",
            severity: ThreatSeverity::High,
            patterns: &["stratum+tcp://", "donate-level", "randomx"],
            require_all: false,
            description: "Konfigurasi atau biner cryptominer (XMRig / Stratum mining pool) terdeteksi.",
        },
    ]
}

/// Known malicious SHA-256 hashes (includes EICAR SHA-256 for deterministic verification).
fn builtin_malicious_hashes() -> HashSet<&'static str> {
    HashSet::from([
        // Standard EICAR test file SHA-256
        "275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f",
    ])
}

/// Computes SHA-256 hex digest of a file.
pub fn compute_sha256(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Scans a single file against SHA-256 hash DB and YARA-style multi-pattern rules.
pub fn scan_single_file(path: &Path, rules: &[SignatureRule]) -> Result<Option<ThreatFinding>, std::io::Error> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SCAN_FILE_BYTES {
        return Ok(None);
    }

    let data = fs::read(path)?;
    let sha = hex::encode(Sha256::digest(&data));

    // 1. Exact SHA-256 match
    if builtin_malicious_hashes().contains(sha.as_str()) {
        return Ok(Some(ThreatFinding {
            id: Uuid::new_v4().to_string(),
            title: "Kecocokan Hash Malware (SHA-256)".to_string(),
            path: path.to_path_buf(),
            severity: ThreatSeverity::Critical,
            source: ThreatSource::HashMatch,
            rule_name: "SHA256_Known_Threat".to_string(),
            sha256: Some(sha),
            description: "Hash SHA-256 file cocok dengan database ancaman berbahaya.".to_string(),
            detected_at: Utc::now(),
        }));
    }

    // 2. YARA-style multi-pattern matching via Aho-Corasick
    for rule in rules {
        let ac = match AhoCorasick::new(rule.patterns) {
            Ok(a) => a,
            Err(_) => continue,
        };
        let mut matched_indices = HashSet::new();
        for mat in ac.find_iter(&data) {
            matched_indices.insert(mat.pattern().as_usize());
            if !rule.require_all {
                break;
            }
        }

        let triggered = if rule.require_all {
            matched_indices.len() == rule.patterns.len()
        } else {
            !matched_indices.is_empty()
        };

        if triggered {
            return Ok(Some(ThreatFinding {
                id: Uuid::new_v4().to_string(),
                title: rule.title.to_string(),
                path: path.to_path_buf(),
                severity: rule.severity,
                source: ThreatSource::SignatureRule,
                rule_name: rule.name.to_string(),
                sha256: Some(sha),
                description: rule.description.to_string(),
                detected_at: Utc::now(),
            }));
        }
    }

    Ok(None)
}

/// Checks macOS code signature validity via `codesign --verify`.
pub fn is_codesigned_valid(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    Command::new("codesign")
        .args(["--verify", "--quiet"])
        .arg(path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Audits macOS persistence locations (`~/Library/LaunchAgents`, `/Library/LaunchAgents`, `/Library/LaunchDaemons`).
pub fn audit_macos_persistence(restricted: &mut Vec<RestrictedPath>) -> Vec<PersistenceEntry> {
    let mut dirs_to_check = vec![
        PathBuf::from("/Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchDaemons"),
    ];
    if let Some(home) = dirs::home_dir() {
        dirs_to_check.push(home.join("Library/LaunchAgents"));
    }

    let mut entries = Vec::new();
    for dir in dirs_to_check {
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(e) => {
                if is_permission_denied(&e) {
                    restricted.push(RestrictedPath {
                        path: dir,
                        error: e.to_string(),
                    });
                }
                continue;
            }
        };

        for item in rd.flatten() {
            let path = item.path();
            if path.extension().and_then(|s| s.to_str()) != Some("plist") {
                continue;
            }

            let val = match plist::Value::from_file(&path) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let Some(dict) = val.as_dictionary() else {
                continue;
            };

            let label = dict
                .get("Label")
                .and_then(|v| v.as_string())
                .unwrap_or("unknown.label")
                .to_string();

            let run_at_load = dict
                .get("RunAtLoad")
                .and_then(|v| v.as_boolean())
                .unwrap_or(false);

            let program = dict
                .get("Program")
                .and_then(|v| v.as_string())
                .map(ToOwned::to_owned)
                .or_else(|| {
                    dict.get("ProgramArguments")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.first())
                        .and_then(|v| v.as_string())
                        .map(ToOwned::to_owned)
                });

            let mut suspicious = false;
            let mut reason = "Item startup normal.".to_string();
            let mut code_signed = true;

            if let Some(ref prog) = program {
                let prog_path = Path::new(prog);
                let in_temp = prog.starts_with("/tmp/")
                    || prog.starts_with("/private/tmp/")
                    || prog.starts_with("/Users/Shared/")
                    || prog.contains("/.");

                if prog_path.exists() {
                    code_signed = is_codesigned_valid(prog_path);
                } else {
                    code_signed = false;
                }

                if in_temp {
                    suspicious = true;
                    reason = format!("Menjalankan biner dari folder temp/tersembunyi: {}", prog);
                } else if !code_signed && !label.starts_with("com.apple.") && prog_path.exists() {
                    suspicious = true;
                    reason = "Biner persistence tidak memiliki tanda tangan digital (unsigned) yang valid.".to_string();
                }
            }

            entries.push(PersistenceEntry {
                label,
                plist_path: path,
                program,
                run_at_load,
                code_signed,
                suspicious,
                reason,
            });
        }
    }

    entries
}

/// Runs a Quick, Full, Persistence, or CustomPath malware scan with streaming progress.
pub fn run_malware_scan<F>(
    kind: ScanKind,
    custom_path: Option<PathBuf>,
    whitelisted_paths: &HashSet<PathBuf>,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> MalwareScanReport
where
    F: FnMut(ScanProgress),
{
    let started_at = Utc::now();
    let timer = Instant::now();
    let rules = builtin_rules();

    let mut threats = Vec::new();
    let mut restricted_paths = Vec::new();
    let mut files_scanned = 0usize;

    // Step 1: Persistence audit (always included in Quick, Full, Persistence)
    if matches!(kind, ScanKind::Quick | ScanKind::Full | ScanKind::Persistence)
        && !cancel.load(Ordering::Relaxed)
    {
        on_progress(ScanProgress {
            phase_label: "Mengaudit LaunchAgents & LaunchDaemons macOS...".to_string(),
            current_path: "~/Library/LaunchAgents".to_string(),
            files_scanned,
            threats_found: threats.len(),
            percent: 15,
        });

        let persistence = audit_macos_persistence(&mut restricted_paths);
        for p in persistence {
            files_scanned += 1;
            if p.suspicious && !whitelisted_paths.contains(&p.plist_path) {
                threats.push(ThreatFinding {
                    id: Uuid::new_v4().to_string(),
                    title: format!("Persistence Mencurigakan: {}", p.label),
                    path: p.plist_path,
                    severity: ThreatSeverity::Medium,
                    source: ThreatSource::PersistenceAudit,
                    rule_name: "MacOS_Suspicious_LaunchItem".to_string(),
                    sha256: None,
                    description: p.reason,
                    detected_at: Utc::now(),
                });
            }
        }
    }

    // Step 2: Determine target roots for file signature scan
    let roots: Vec<PathBuf> = match kind {
        ScanKind::Persistence => Vec::new(),
        ScanKind::CustomPath => custom_path.into_iter().collect(),
        ScanKind::Quick => {
            let mut r = Vec::new();
            if let Some(home) = dirs::home_dir() {
                r.push(home.join("Downloads"));
                r.push(home.join("Desktop"));
                r.push(home.join("Library/LaunchAgents"));
            }
            r.push(PathBuf::from("/tmp"));
            r
        }
        ScanKind::Full => {
            let mut r = Vec::new();
            if let Some(home) = dirs::home_dir() {
                r.push(home.join("Downloads"));
                r.push(home.join("Desktop"));
                r.push(home.join("Documents"));
                r.push(home.join("Applications"));
            }
            r.push(PathBuf::from("/Applications"));
            r
        }
    };

    let max_depth = match kind {
        ScanKind::Quick => 4,
        ScanKind::Full => 6,
        ScanKind::CustomPath => 8,
        ScanKind::Persistence => 1,
    };

    let total_roots = roots.len().max(1);
    for (idx, root) in roots.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) || !root.exists() || is_protected_system_path(&root) {
            continue;
        }

        let base_pct = 20 + ((idx * 75) / total_roots) as u8;
        on_progress(ScanProgress {
            phase_label: format!("Memindai {}...", root.display()),
            current_path: root.display().to_string(),
            files_scanned,
            threats_found: threats.len(),
            percent: base_pct.min(95),
        });

        for entry in WalkDir::new(&root)
            .max_depth(max_depth)
            .skip_hidden(false)
            .follow_links(false)
        {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let ent = match entry {
                Ok(e) => e,
                Err(err) => {
                    if let Some(io_err) = err.io_error() {
                        if is_permission_denied(io_err) && restricted_paths.len() < 150 {
                            let p = err.path().unwrap_or(&root).to_path_buf();
                            if !restricted_paths.iter().any(|r| r.path == p) {
                                restricted_paths.push(RestrictedPath {
                                    path: p,
                                    error: io_err.to_string(),
                                });
                            }
                        }
                    }
                    continue;
                }
            };

            if !ent.file_type().is_file() {
                continue;
            }

            let path = ent.path();
            if whitelisted_paths.contains(&path) {
                continue;
            }

            files_scanned += 1;
            if files_scanned % 150 == 0 {
                on_progress(ScanProgress {
                    phase_label: format!("Memindai {} file...", files_scanned),
                    current_path: path.display().to_string(),
                    files_scanned,
                    threats_found: threats.len(),
                    percent: base_pct.min(95),
                });
            }

            match scan_single_file(&path, &rules) {
                Ok(Some(finding)) => threats.push(finding),
                Err(e) if is_permission_denied(&e) && restricted_paths.len() < 150 => {
                    if !restricted_paths.iter().any(|r| r.path == path) {
                        restricted_paths.push(RestrictedPath {
                            path,
                            error: e.to_string(),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    let cancelled = cancel.load(Ordering::Relaxed);
    on_progress(ScanProgress {
        phase_label: if cancelled {
            "Pemindaian dibatalkan.".to_string()
        } else {
            "Pemindaian selesai!".to_string()
        },
        current_path: String::new(),
        files_scanned,
        threats_found: threats.len(),
        percent: 100,
    });

    MalwareScanReport {
        scan_kind: kind,
        started_at,
        duration_ms: timer.elapsed().as_millis() as u64,
        files_scanned,
        threats,
        restricted_paths,
        cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn detects_eicar_test_file() {
        let dir = tempdir().unwrap();
        let eicar_path = dir.path().join("eicar.com");
        let eicar = "X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";
        fs::write(&eicar_path, eicar).unwrap();

        let rules = builtin_rules();
        let res = scan_single_file(&eicar_path, &rules).unwrap();
        assert!(res.is_some(), "Expected EICAR to be detected");
        assert_eq!(res.unwrap().severity, ThreatSeverity::Critical);
    }

    #[test]
    fn clean_text_file_has_zero_false_positives() {
        let dir = tempdir().unwrap();
        let clean_path = dir.path().join("notes.txt");
        fs::write(&clean_path, "Catatan kerja harian normal di macOS.").unwrap();

        let rules = builtin_rules();
        let res = scan_single_file(&clean_path, &rules).unwrap();
        assert!(res.is_none());
    }
}

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Honest capability mode indicator (Tier 1 User-Space vs Tier 2 Apple System Extension).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtectionMode {
    UserSpaceMonitor,
    SystemExtension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreatSeverity {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreatSource {
    SignatureRule,
    HashMatch,
    PersistenceAudit,
    UnsignedBinary,
    RansomwareHeuristic,
    Cryptominer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreatFinding {
    pub id: String,
    pub title: String,
    pub path: PathBuf,
    pub severity: ThreatSeverity,
    pub source: ThreatSource,
    pub rule_name: String,
    pub sha256: Option<String>,
    pub description: String,
    pub detected_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestrictedPath {
    pub path: PathBuf,
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanKind {
    Quick,
    Full,
    Persistence,
    CustomPath,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub phase_label: String,
    pub current_path: String,
    pub files_scanned: usize,
    pub threats_found: usize,
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MalwareScanReport {
    pub scan_kind: ScanKind,
    pub started_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub files_scanned: usize,
    pub threats: Vec<ThreatFinding>,
    pub restricted_paths: Vec<RestrictedPath>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistenceEntry {
    pub label: String,
    pub plist_path: PathBuf,
    pub program: Option<String>,
    pub run_at_load: bool,
    pub code_signed: bool,
    pub suspicious: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RansomwareAlert {
    pub id: String,
    pub path: PathBuf,
    pub kind: String,
    pub entropy: Option<f64>,
    pub message: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RansomwareStatus {
    pub active: bool,
    pub mode: ProtectionMode,
    pub protected_folders: Vec<PathBuf>,
    pub canary_files: Vec<PathBuf>,
    pub alerts_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkConnection {
    pub pid: u32,
    pub process_name: String,
    pub protocol: String,
    pub local_addr: String,
    pub remote_addr: String,
    pub state: String,
    pub suspicious: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaAccessEvent {
    pub device: String, // "webcam" | "microphone"
    pub active: bool,
    pub processes: Vec<String>,
    pub checked_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostureStatus {
    Secure,
    Warning,
    Critical,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VulnerabilityCheck {
    pub id: String,
    pub name: String,
    pub status: PostureStatus,
    pub detail: String,
    pub remediation: String,
    pub weight: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityPostureReport {
    pub score: u8,
    pub checked_at: DateTime<Utc>,
    pub checks: Vec<VulnerabilityCheck>,
    pub protection_mode: ProtectionMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScamCheckResult {
    pub input: String,
    pub risk_level: ThreatSeverity,
    pub is_suspicious: bool,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineRecord {
    pub id: String,
    pub original_path: PathBuf,
    pub encrypted_file: PathBuf,
    pub threat_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub quarantined_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShredResult {
    pub shredded_paths: Vec<PathBuf>,
    pub rejected_paths: Vec<(PathBuf, String)>,
    pub failed_paths: Vec<(PathBuf, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEntry {
    pub id: String,
    pub title: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultStatus {
    pub initialized: bool,
    pub unlocked: bool,
    pub entry_count: usize,
    pub vault_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BreachCheckResult {
    pub checked_prefix: String,
    pub pwned: bool,
    pub breach_count: u64,
    pub note: String,
}

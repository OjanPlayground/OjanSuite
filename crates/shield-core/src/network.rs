use crate::models::{NetworkConnection, ScamCheckResult, ThreatSeverity};
use regex::Regex;
use std::process::Command;

/// Well-known Stratum cryptomining pool ports.
const MINING_PORTS: &[&str] = &["3333", "4444", "5555", "7777", "9999", "14433", "14444", "45700"];

/// Known cryptominer process names.
const MINER_PROCESSES: &[&str] = &["xmrig", "minerd", "cpuminer", "ethminer", "nbminer", "t-rex", "lolminer"];

/// Inspects active network sockets via read-only `lsof -i -n -P`.
pub fn list_active_connections() -> Vec<NetworkConnection> {
    let output = Command::new("lsof")
        .args(["-i", "-n", "-P"])
        .output();

    let Ok(out) = output else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut conns = Vec::new();

    for line in stdout.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let process_name = cols[0].to_string();
        let pid: u32 = cols[1].parse().unwrap_or(0);
        let protocol = cols[7].to_string();
        let name_field = cols[8];
        let state = cols
            .get(9)
            .map(|s| s.trim_matches(|c| c == '(' || c == ')').to_string())
            .unwrap_or_else(|| "OPEN".to_string());

        let (local_addr, remote_addr) = if let Some((l, r)) = name_field.split_once("->") {
            (l.to_string(), r.to_string())
        } else {
            (name_field.to_string(), "*".to_string())
        };

        let proc_lower = process_name.to_lowercase();
        let mut suspicious = false;
        let mut reason = None;

        if MINER_PROCESSES.iter().any(|m| proc_lower.contains(m)) {
            suspicious = true;
            reason = Some(format!(
                "Proses dikenal sebagai cryptominer: {}",
                process_name
            ));
        } else if let Some((_, port)) = remote_addr.rsplit_once(':') {
            if MINING_PORTS.contains(&port) {
                suspicious = true;
                reason = Some(format!(
                    "Koneksi keluar ke port umum Stratum mining pool (:{})",
                    port
                ));
            }
        }

        conns.push(NetworkConnection {
            pid,
            process_name,
            protocol,
            local_addr,
            remote_addr,
            state,
            suspicious,
            reason,
        });

        if conns.len() >= 150 {
            break;
        }
    }

    // Put suspicious connections first
    conns.sort_by(|a, b| b.suspicious.cmp(&a.suspicious).then(a.process_name.cmp(&b.process_name)));
    conns
}

/// Offline heuristic Phishing, Scam URL & SMS/Email analyzer (zero external telemetry).
pub fn analyze_scam_or_url(input: &str) -> ScamCheckResult {
    let trimmed = input.trim();
    let lower = trimmed.to_lowercase();
    let mut reasons = Vec::new();
    let mut score = 0u8;

    // 1. Punycode / IDN homograph attack
    if lower.contains("xn--") {
        score += 3;
        reasons.push("Domain menggunakan Punycode (xn--) yang sering dipakai untuk serangan homograph/typosquatting.".to_string());
    }

    // 2. Raw IP address URL
    let ip_re = Regex::new(r"https?://\d{1,3}(\.\d{1,3}){3}").unwrap();
    if ip_re.is_match(&lower) {
        score += 3;
        reasons.push("URL mengarah langsung ke alamat IP mentah, bukan domain resmi.".to_string());
    }

    // 3. Credential @ trick in URL
    if lower.contains("http") && lower.contains('@') {
        score += 3;
        reasons.push("URL mengandung simbol '@' yang sering dipakai menyamarkan host tujuan asli.".to_string());
    }

    // 4. Suspicious TLDs commonly abused in phishing
    let bad_tlds = [".xyz/", ".top/", ".tk/", ".ml/", ".gq/", ".cf/", ".zip/", ".mov/", ".click/", ".work/"];
    if bad_tlds.iter().any(|tld| lower.contains(tld) || lower.ends_with(tld.trim_end_matches('/'))) {
        score += 2;
        reasons.push("Menggunakan TLD berisiko tinggi yang sering disalahgunakan untuk phishing.".to_string());
    }

    // 5. Brand impersonation + credential/urgency keywords (ID & EN)
    let brand_keywords = ["bca", "bri", "mandiri", "bni", "dana", "ovo", "gopay", "apple", "icloud", "paypal", "google", "microsoft", "djp", "pajak"];
    let urgency_keywords = [
        "verifikasi", "blokir", "suspend", "hadiah", "undian", "otp", "pin", "password",
        "login-secure", "update-account", "claim", "urgent", "apk", "tarif baru",
    ];
    let has_brand = brand_keywords.iter().any(|b| lower.contains(b));
    let has_urgency = urgency_keywords.iter().any(|u| lower.contains(u));

    if has_brand && has_urgency {
        score += 3;
        reasons.push("Kombinasi nama brand/bank dengan kata pemicu urgensi/verifikasi/OTP (pola khas phishing).".to_string());
    } else if has_urgency {
        score += 1;
        reasons.push("Mengandung kata kunci urgensi atau permintaan kredensial/OTP/APK.".to_string());
    }

    // 6. APK file distribution in message/URL (very common Indonesian scam vector)
    if lower.contains(".apk") {
        score += 4;
        reasons.push("Mengandung tautan/lampiran file `.apk` (modus umum penipuan undangan/kurir).".to_string());
    }

    let risk_level = if score >= 5 {
        ThreatSeverity::Critical
    } else if score >= 3 {
        ThreatSeverity::High
    } else if score >= 1 {
        ThreatSeverity::Medium
    } else {
        ThreatSeverity::Low
    };

    let is_suspicious = score >= 2;
    if reasons.is_empty() {
        reasons.push("Tidak ditemukan indikator phishing/scam umum pada analisis heuristik lokal.".to_string());
    }

    ScamCheckResult {
        input: trimmed.to_string(),
        risk_level,
        is_suspicious,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_phishing_url_and_apk_scam() {
        let res = analyze_scam_or_url("http://192.168.1.50/bca-verifikasi-otp.apk");
        assert!(res.is_suspicious);
        assert_eq!(res.risk_level, ThreatSeverity::Critical);
    }

    #[test]
    fn allows_clean_domain() {
        let res = analyze_scam_or_url("https://www.rust-lang.org/learn");
        assert!(!res.is_suspicious);
        assert_eq!(res.risk_level, ThreatSeverity::Low);
    }
}

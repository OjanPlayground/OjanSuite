use crate::models::{MalwareScanReport, SecurityPostureReport};

/// Exports a structured Indonesian Security Audit Report in Markdown.
pub fn render_security_report_md(
    posture: Option<&SecurityPostureReport>,
    scan: Option<&MalwareScanReport>,
) -> String {
    let mut out = String::new();
    out.push_str("# Laporan Audit Keamanan macOS — OjanShield\n\n");

    if let Some(p) = posture {
        out.push_str("## 1. Skor & Postur Keamanan macOS\n\n");
        out.push_str(&format!("- **Security Score**: **{}/100**\n", p.score));
        out.push_str(&format!(
            "- **Waktu Pemeriksaan**: {}\n\n",
            p.checked_at.format("%Y-%m-%d %H:%M:%S UTC")
        ));
        out.push_str("| Komponen | Status | Detail | Rekomendasi |\n");
        out.push_str("| :--- | :--- | :--- | :--- |\n");
        for c in &p.checks {
            out.push_str(&format!(
                "| {} | {:?} | {} | {} |\n",
                c.name,
                c.status,
                c.detail.replace('|', "\\|"),
                c.remediation.replace('|', "\\|")
            ));
        }
        out.push('\n');
    }

    if let Some(s) = scan {
        out.push_str("## 2. Hasil Pemindaian Malware & Persistence\n\n");
        out.push_str(&format!(
            "- **Jenis Scan**: {:?}\n- **File Dipindai**: {}\n- **Ancaman Ditemukan**: {}\n- **Durasi**: {:.2} detik\n\n",
            s.scan_kind,
            s.files_scanned,
            s.threats.len(),
            s.duration_ms as f64 / 1000.0
        ));

        if s.threats.is_empty() {
            out.push_str("_Tidak ditemukan ancaman malware atau persistence mencurigakan._\n\n");
        } else {
            out.push_str("| Ancaman | Tingkat | Rule | Path |\n");
            out.push_str("| :--- | :--- | :--- | :--- |\n");
            for t in &s.threats {
                out.push_str(&format!(
                    "| {} | {:?} | `{}` | `{}` |\n",
                    t.title.replace('|', "\\|"),
                    t.severity,
                    t.rule_name,
                    t.path.display()
                ));
            }
            out.push('\n');
        }

        if !s.restricted_paths.is_empty() {
            out.push_str("### Folder Dilewati (macOS TCC / Full Disk Access)\n\n");
            for rp in &s.restricted_paths {
                out.push_str(&format!("- `{}` — {}\n", rp.path.display(), rp.error));
            }
            out.push('\n');
        }
    }

    out
}

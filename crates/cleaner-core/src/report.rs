use crate::models::{format_bytes, ActionCategory, ScanReport};

/// Renders a structured Indonesian Storage Optimization Plan in Markdown.
pub fn render_markdown_report(report: &ScanReport) -> String {
    let mut out = String::new();

    out.push_str("# Rencana Optimasi Penyimpanan macOS — OjanCleaner\n\n");
    out.push_str(&format!(
        "- **Waktu Audit**: {}\n- **Durasi Scan**: {:.2} detik\n\n",
        report.generated_at.format("%Y-%m-%d %H:%M:%S UTC"),
        report.duration_ms as f64 / 1000.0
    ));

    // 1. Ringkasan Kapasitas Disk
    out.push_str("## 1. Ringkasan Kapasitas Disk\n\n");
    out.push_str(&format!(
        "| Metrik | Nilai |\n| :--- | :--- |\n| Mount Point | `{}` |\n| Total Kapasitas | **{}** |\n| Ruang Terpakai | **{}** ({:.1}%) |\n| Sisa Ruang Tersedia | **{}** |\n| Estimasi Total Ruang Bisa Dibebaskan | **{}** |\n\n",
        report.disk.mount_point,
        format_bytes(report.disk.total_bytes),
        format_bytes(report.disk.used_bytes),
        report.disk.used_percent,
        format_bytes(report.disk.available_bytes),
        format_bytes(report.total_reclaimable_bytes),
    ));

    if !report.disk.time_machine_snapshots.is_empty() {
        out.push_str(&format!(
            "> **Local Time Machine Snapshots**: Ditemukan {} snapshot lokal (`tmutil listlocalsnapshots /`).\n\n",
            report.disk.time_machine_snapshots.len()
        ));
    }

    // 2. Audit Aplikasi & Library
    out.push_str("## 2. Audit Aplikasi, Library & File Besar\n\n");
    out.push_str("| Nama App/Library/Folder | Path Lengkap | Ukuran | Terakhir Dipakai/Dimodifikasi | Status Penggunaan |\n");
    out.push_str("| :--- | :--- | ---: | :--- | :--- |\n");

    for item in &report.items {
        let dt_str = item
            .last_used
            .or(item.last_modified)
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| "-".to_string());
        out.push_str(&format!(
            "| {} | `{}` | {} | {} | {} |\n",
            item.name.replace('|', "\\|"),
            item.path.display(),
            format_bytes(item.size_bytes),
            dt_str,
            item.usage_status.label_id()
        ));
    }
    out.push('\n');

    // 3. Rekomendasi Langkah Pembersihan & Pemindahan (6 Kategori)
    out.push_str("## 3. Rekomendasi Langkah Pembersihan & Pemindahan (Action Plan)\n\n");
    for cat in ActionCategory::all() {
        let cat_items: Vec<_> = report.items.iter().filter(|i| i.category == cat).collect();
        out.push_str(&format!("### {} {}\n\n", cat.emoji(), cat.label_id()));
        if cat_items.is_empty() {
            out.push_str("_Tidak ada temuan pada kategori ini._\n\n");
            continue;
        }
        for item in cat_items {
            if let Some(cmd) = item.maintenance_cmd {
                out.push_str(&format!(
                    "- **{}** ({}) — `{}`\n  - Perintah aman: `{}`\n  - Catatan: {}\n",
                    item.name,
                    format_bytes(item.size_bytes),
                    item.path.display(),
                    cmd.display_command(),
                    item.reason
                ));
            } else {
                out.push_str(&format!(
                    "- **{}** ({}) — `{}`\n  - Catatan: {}\n",
                    item.name,
                    format_bytes(item.size_bytes),
                    item.path.display(),
                    item.reason
                ));
            }
        }
        out.push('\n');
    }

    // 4. Estimasi Total Ruang yang Bisa Dibebaskan
    out.push_str("## 4. Estimasi Total Ruang yang Bisa Dibebaskan\n\n");
    out.push_str("| Kategori Aksi | Jumlah Item | Estimasi Ruang |\n");
    out.push_str("| :--- | ---: | ---: |\n");
    for sum in &report.summaries {
        out.push_str(&format!(
            "| {} {} | {} | **{}** |\n",
            sum.emoji,
            sum.label_id,
            sum.item_count,
            format_bytes(sum.total_bytes)
        ));
    }
    out.push_str(&format!(
        "| **Total Reclaimable (Non-Keep Local)** | **{}** | **{}** |\n\n",
        report
            .items
            .iter()
            .filter(|i| i.category != ActionCategory::KeepLocal)
            .count(),
        format_bytes(report.total_reclaimable_bytes)
    ));

    // 5. Folder yang Dilewati karena Batasan Privasi macOS (TCC)
    if !report.restricted_paths.is_empty() {
        out.push_str("## 5. Folder Dilewati (Memerlukan Full Disk Access)\n\n");
        out.push_str(
            "Folder berikut dilewati secara aman tanpa error karena batasan privasi macOS:\n\n",
        );
        for rp in &report.restricted_paths {
            out.push_str(&format!("- `{}` — {}\n", rp.path.display(), rp.error));
        }
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classifier::build_summaries;
    use crate::models::{DiskOverview, ScanItem, ScanModule, UsageStatus};
    use chrono::Utc;
    use std::path::PathBuf;

    #[test]
    fn generates_structured_indonesian_markdown() {
        let items = vec![ScanItem {
            id: "dev:derived".to_string(),
            name: "Xcode DerivedData".to_string(),
            path: PathBuf::from("/Users/test/Library/Developer/Xcode/DerivedData"),
            size_bytes: 2 * 1024 * 1024 * 1024,
            last_used: None,
            last_modified: Some(Utc::now()),
            module: ScanModule::Developer,
            category: ActionCategory::SafeToDelete,
            usage_status: UsageStatus::CacheRegenerative,
            reason: "Cache build Xcode".to_string(),
            bundle_id: None,
            maintenance_cmd: None,
            is_directory: true,
        }];
        let summaries = build_summaries(&items);
        let report = ScanReport {
            generated_at: Utc::now(),
            duration_ms: 1200,
            disk: DiskOverview {
                mount_point: "/".to_string(),
                total_bytes: 500 * 1024 * 1024 * 1024,
                used_bytes: 300 * 1024 * 1024 * 1024,
                available_bytes: 200 * 1024 * 1024 * 1024,
                used_percent: 60.0,
                time_machine_snapshots: vec![],
            },
            items,
            summaries,
            total_reclaimable_bytes: 2 * 1024 * 1024 * 1024,
            restricted_paths: vec![],
            cancelled: false,
        };

        let md = render_markdown_report(&report);
        assert!(md.contains("## 1. Ringkasan Kapasitas Disk"));
        assert!(md.contains("Xcode DerivedData"));
        assert!(md.contains("2.00 GB"));
    }
}

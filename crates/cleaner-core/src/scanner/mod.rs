pub mod apps;
pub mod dev;
pub mod personal;

use crate::classifier::build_summaries;
use crate::macos_meta::get_disk_overview;
use crate::models::{
    ActionCategory, RestrictedPath, ScanItem, ScanModule, ScanOptions, ScanProgress, ScanReport,
};
use chrono::Utc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// Runs all enabled read-only scanners and streams progress via `on_progress`.
pub fn run_full_scan<F>(
    options: &ScanOptions,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> ScanReport
where
    F: FnMut(ScanProgress),
{
    let start = Instant::now();
    let restricted = Mutex::new(Vec::<RestrictedPath>::new());
    let mut items: Vec<ScanItem> = Vec::new();

    on_progress(ScanProgress {
        module: ScanModule::Disk,
        phase_label: "Memeriksa kapasitas disk & snapshot Time Machine...".to_string(),
        current_path: "/".to_string(),
        found_items: 0,
        found_bytes: 0,
        percent: 10,
    });

    let disk = get_disk_overview();

    if options.scan_apps && !cancel.load(Ordering::Relaxed) {
        on_progress(ScanProgress {
            module: ScanModule::Apps,
            phase_label: "Memindai aplikasi besar & sisa data Library (orphan)...".to_string(),
            current_path: "/Applications".to_string(),
            found_items: items.len(),
            found_bytes: sum_bytes(&items),
            percent: 30,
        });
        let found = apps::scan_apps_and_orphans(options, &restricted, cancel);
        items.extend(found);
    }

    if options.scan_developer && !cancel.load(Ordering::Relaxed) {
        on_progress(ScanProgress {
            module: ScanModule::Developer,
            phase_label: "Memindai cache developer (Xcode, Brew, Cargo, Node, Docker, repo dorman)...".to_string(),
            current_path: "~/Library/Developer".to_string(),
            found_items: items.len(),
            found_bytes: sum_bytes(&items),
            percent: 60,
        });
        let found = dev::scan_developer_artifacts(options, &restricted, cancel);
        items.extend(found);
    }

    if options.scan_personal && !cancel.load(Ordering::Relaxed) {
        on_progress(ScanProgress {
            module: ScanModule::Personal,
            phase_label: "Memindai file personal besar (>300 MB), media & backup iOS...".to_string(),
            current_path: "~/Downloads".to_string(),
            found_items: items.len(),
            found_bytes: sum_bytes(&items),
            percent: 85,
        });
        let found = personal::scan_personal_files(options, &restricted, cancel);
        items.extend(found);
    }

    // Sort all items descending by size
    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));

    let summaries = build_summaries(&items);
    let total_reclaimable_bytes = items
        .iter()
        .filter(|i| i.category != ActionCategory::KeepLocal)
        .map(|i| i.size_bytes)
        .sum();

    let restricted_paths = restricted.into_inner().unwrap_or_default();
    let cancelled = cancel.load(Ordering::Relaxed);

    on_progress(ScanProgress {
        module: ScanModule::Disk,
        phase_label: if cancelled {
            "Pemindaian dibatalkan.".to_string()
        } else {
            "Pemindaian selesai!".to_string()
        },
        current_path: String::new(),
        found_items: items.len(),
        found_bytes: total_reclaimable_bytes,
        percent: 100,
    });

    ScanReport {
        generated_at: Utc::now(),
        duration_ms: start.elapsed().as_millis() as u64,
        disk,
        items,
        summaries,
        total_reclaimable_bytes,
        restricted_paths,
        cancelled,
    }
}

fn sum_bytes(items: &[ScanItem]) -> u64 {
    items.iter().map(|i| i.size_bytes).sum()
}

use crate::models::{ActionCategory, CategorySummary, ScanItem};

/// Aggregates discovered items into the 6 Indonesian ActionCategory summaries.
pub fn build_summaries(items: &[ScanItem]) -> Vec<CategorySummary> {
    ActionCategory::all()
        .into_iter()
        .map(|category| {
            let mut item_count = 0usize;
            let mut total_bytes = 0u64;
            for item in items.iter().filter(|i| i.category == category) {
                item_count += 1;
                total_bytes = total_bytes.saturating_add(item.size_bytes);
            }
            CategorySummary {
                category,
                label_id: category.label_id().to_string(),
                emoji: category.emoji().to_string(),
                item_count,
                total_bytes,
            }
        })
        .collect()
}

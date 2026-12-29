//! Search query, filters, sort, result row getters, and keyboard row selection.

use nsh_core::prelude::*;

use super::actions;
use super::prefs::persist_prefs;
use super::state::{
    ElapsedMs, MatchCase, MetadataPending, QueryError, QueryText, ResultsState, ScopeFilter,
    SearchRow, SelectedCategory, SelectedIndex, SortState, SyntaxHelpOpen, TotalMatches, TotalSize,
    TruncatedState, VolumesIncomplete, category_sig, current_generation, elapsed_ms_sig,
    is_test_seeded, match_case_sig, metadata_pending_sig, query_error_sig, query_sig, results_sig,
    scope_sig, selected_index_sig, sort_sig, syntax_help_open_sig, take_generation_elapsed_ms,
    total_matches_sig, total_size_sig, truncated_sig, volumes_incomplete_sig,
};
use super::test_seed::refresh_seeded_results;
use crate::goz::{FileCategory, QueryOutcome, SortDir, SortKey, SortSpec, compose_query};

pub(super) fn apply_search_outcome(generation: u64, outcome: QueryOutcome) {
    if generation != current_generation() && current_generation() != 0 {
        return;
    }
    let elapsed = take_generation_elapsed_ms(generation);
    let prev_selected_path = selected_index_sig().get_untracked().0.and_then(|idx| {
        results_sig().with_untracked(|r| r.0.get(idx).map(|row| row.item.path.clone()))
    });

    let rows: Vec<SearchRow> = outcome
        .items
        .into_iter()
        .map(SearchRow::from_item)
        .collect();
    let total_size = outcome.total_size.or_else(|| {
        let has_any = rows.iter().any(|r| r.item.size.is_some());
        has_any.then(|| rows.iter().filter_map(|r| r.item.size).sum())
    });

    let next_selected =
        prev_selected_path.and_then(|path| rows.iter().position(|r| r.item.path == path));

    batch(|| {
        results_sig().set(ResultsState(rows));
        super::state::set_results_generation(generation);
        total_matches_sig().set(TotalMatches(outcome.total));
        total_size_sig().set(TotalSize(total_size));
        truncated_sig().set(TruncatedState(outcome.truncated));
        elapsed_ms_sig().set(ElapsedMs(elapsed));
        volumes_incomplete_sig().set(VolumesIncomplete(outcome.volumes_incomplete));
        metadata_pending_sig().set(MetadataPending(outcome.metadata_pending));
        query_error_sig().set(QueryError(None));
        selected_index_sig().set(SelectedIndex(next_selected));
    });
}

pub(super) fn set_query_error(generation: u64, message: String) {
    if generation != current_generation() && current_generation() != 0 {
        return;
    }
    query_error_sig().set(QueryError(Some(message)));
}

fn trigger_search(debounced: bool) {
    if is_test_seeded() {
        refresh_seeded_results();
    } else if debounced {
        actions::schedule_search();
    } else {
        actions::submit_search_immediate();
    }
}

pub fn query() -> String {
    query_sig().get().0
}

pub fn query_untracked() -> String {
    query_sig().get_untracked().0
}

pub fn set_query(next: impl Into<String>) {
    let next = next.into();
    if query_sig().get_untracked().0 == next {
        return;
    }
    query_sig().set(QueryText(next));
    trigger_search(true);
}

/// Fills the query from the syntax help modal, closes the modal, and triggers an
/// immediate search without typing debounce.
pub fn apply_syntax_example(sample: impl Into<String>) {
    let next = sample.into();
    batch(|| {
        query_sig().set(QueryText(next));
        syntax_help_open_sig().set(SyntaxHelpOpen(false));
    });
    trigger_search(false);
}

pub fn clear_query() {
    if query_sig().get_untracked().0.is_empty() {
        return;
    }
    query_sig().set(QueryText(String::new()));
    trigger_search(false);
}

pub fn composed_query_preview() -> String {
    compose_query(&query_sig().get().0, category_sig().get().0)
}

pub fn category() -> FileCategory {
    category_sig().get().0
}

pub fn set_category(cat: FileCategory) {
    let current = category_sig().get_untracked().0;
    let next = if current == cat && cat != FileCategory::All {
        FileCategory::All
    } else {
        cat
    };
    if next == current {
        return;
    }
    category_sig().set(SelectedCategory(next));
    trigger_search(false);
}

pub fn scope() -> Option<String> {
    scope_sig().get().0
}

pub fn set_scope(next: Option<String>) {
    let cleaned = next.and_then(|s| {
        let trimmed = s.trim().to_owned();
        (!trimmed.is_empty()).then_some(trimmed)
    });
    if scope_sig().get_untracked().0 == cleaned {
        return;
    }
    scope_sig().set(ScopeFilter(cleaned));
    trigger_search(false);
}

pub fn match_case() -> bool {
    match_case_sig().get().0
}

pub fn toggle_match_case() {
    let next = !match_case_sig().get_untracked().0;
    match_case_sig().set(MatchCase(next));
    persist_prefs();
    trigger_search(false);
}

pub fn sort() -> SortSpec {
    sort_sig().get().0
}

pub fn toggle_sort(key: SortKey) {
    let current = sort_sig().get_untracked().0;
    let next = if current.key == key {
        SortSpec {
            key,
            dir: match current.dir {
                SortDir::Asc => SortDir::Desc,
                SortDir::Desc => SortDir::Asc,
            },
        }
    } else {
        SortSpec::default_for(key)
    };
    sort_sig().set(SortState(next));
    trigger_search(false);
}

pub fn result_count() -> usize {
    results_sig().with(|r| r.0.len())
}

pub fn result_keys() -> Vec<SharedString> {
    results_sig().with(|r| r.0.iter().map(|row| row.path_key.clone()).collect())
}

pub fn result_at(index: usize) -> Option<SearchRow> {
    results_sig().with(|r| r.0.get(index).cloned())
}

pub fn result_at_untracked(index: usize) -> Option<SearchRow> {
    results_sig().with_untracked(|r| r.0.get(index).cloned())
}

pub fn total_matches() -> u64 {
    total_matches_sig().get().0
}

pub fn total_size() -> Option<u64> {
    total_size_sig().get().0
}

pub fn is_truncated() -> bool {
    truncated_sig().get().0
}

pub fn elapsed_ms() -> Option<u64> {
    elapsed_ms_sig().get().0
}

pub fn volumes_incomplete() -> bool {
    volumes_incomplete_sig().get().0
        || super::state::daemon_status_sig()
            .with(|s| s.0.as_ref().is_some_and(|st| st.volumes_incomplete))
}

pub fn metadata_pending() -> bool {
    metadata_pending_sig().get().0
}

pub fn query_error() -> Option<String> {
    query_error_sig().get().0
}

pub fn selected_index() -> Option<usize> {
    selected_index_sig().get().0
}

pub fn selected_index_untracked() -> Option<usize> {
    selected_index_sig().get_untracked().0
}

pub fn set_selected_index(idx: Option<usize>) {
    let len = results_sig().with_untracked(|r| r.0.len());
    let clamped = idx.filter(|&i| i < len);
    selected_index_sig().set(SelectedIndex(clamped));
}

/// Moves the selected row by `delta` (`-1`, `+1`, `-12`, `+12`), returning the new index.
pub fn move_selection(delta: isize) -> Option<usize> {
    let len = results_sig().with_untracked(|r| r.0.len());
    if len == 0 {
        selected_index_sig().set(SelectedIndex(None));
        return None;
    }
    let next = match selected_index_sig().get_untracked().0 {
        None => {
            if delta >= 0 {
                0
            } else {
                len - 1
            }
        }
        Some(cur) => {
            let max = (len - 1) as isize;
            (cur as isize + delta).clamp(0, max) as usize
        }
    };
    selected_index_sig().set(SelectedIndex(Some(next)));
    Some(next)
}

/// Selects the first result row when results are non-empty.
pub fn select_first() -> Option<usize> {
    let len = results_sig().with_untracked(|r| r.0.len());
    if len == 0 {
        selected_index_sig().set(SelectedIndex(None));
        return None;
    }
    selected_index_sig().set(SelectedIndex(Some(0)));
    Some(0)
}

/// Selects the last result row when results are non-empty.
pub fn select_last() -> Option<usize> {
    let len = results_sig().with_untracked(|r| r.0.len());
    if len == 0 {
        selected_index_sig().set(SelectedIndex(None));
        return None;
    }
    let last = len - 1;
    selected_index_sig().set(SelectedIndex(Some(last)));
    Some(last)
}

pub fn selected_or_first_row() -> Option<SearchRow> {
    let idx = selected_index_sig().get_untracked().0.unwrap_or(0);
    result_at_untracked(idx)
}

pub fn selected_row() -> Option<SearchRow> {
    let idx = selected_index_sig().get_untracked().0?;
    result_at_untracked(idx)
}

/// Handles search-box Enter submission safely: flushes any pending debounce timer and
/// avoids launching a stale previous result while the active query is still in flight.
pub fn submit_or_open_selected() {
    let had_pending = actions::has_pending_search_timer();
    if had_pending {
        actions::submit_search_immediate();
        if !is_test_seeded() {
            return;
        }
    }
    if !is_test_seeded()
        && super::state::current_results_generation() != super::state::current_generation()
    {
        return;
    }
    if let Some(row) = selected_or_first_row() {
        actions::open_entry(&row);
    }
}

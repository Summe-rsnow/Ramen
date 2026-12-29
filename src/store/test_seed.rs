//! Deterministic test seeding and local query/sort emulation for `tests/screen.rs`.

use nsh_core::prelude::*;

use super::daemon::set_daemon_status;
use super::state::{
    DaemonConnState, DaemonStatusState, DaemonUiState, ElapsedMs, MetadataPending, QueryError,
    ResultsState, SearchRow, SeededDatasetState, SelectedIndex, SuppressDaemonProbeState,
    TestSeededState, TotalMatches, TotalSize, TruncatedState, VolumesIncomplete, category_sig,
    daemon_conn_sig, daemon_status_sig, elapsed_ms_sig, match_case_sig, metadata_pending_sig,
    query_error_sig, query_sig, results_sig, scope_sig, search_gen_sig, seeded_dataset_sig,
    selected_index_sig, sort_sig, suppress_daemon_probe_sig, test_seeded_sig, total_matches_sig,
    total_size_sig, truncated_sig, volumes_incomplete_sig,
};
use crate::goz::{
    DaemonServiceState, DaemonStatus, FileCategory, FileIconKind, ResultItem, SortDir, SortKey,
    SortSpec, detect_file_kind, split_path,
};

/// Seeds connected search results and daemon status for deterministic headless UI tests.
#[doc(hidden)]
pub fn seed_results_for_test(
    items: Vec<ResultItem>,
    status: DaemonStatus,
    version_matches: bool,
    volumes_incomplete: bool,
    metadata_pending: bool,
) {
    let rows: Vec<SearchRow> = items.iter().cloned().map(SearchRow::from_item).collect();
    let total = rows.len() as u64;
    let total_size = {
        let has_any = rows.iter().any(|r| r.item.size.is_some());
        has_any.then(|| rows.iter().filter_map(|r| r.item.size).sum())
    };
    let server = if version_matches {
        "gozd 0.7.2".to_owned()
    } else {
        "gozd 0.6.0".to_owned()
    };

    bento::shell::init_autostart_for_test(false);
    batch(|| {
        test_seeded_sig().set(TestSeededState(true));
        suppress_daemon_probe_sig().set(SuppressDaemonProbeState(false));
        seeded_dataset_sig().set(SeededDatasetState(Some(items)));
        daemon_conn_sig().set(DaemonConnState(DaemonUiState::Connected {
            server,
            ready: !volumes_incomplete,
            version_matches,
            supports_watch: true,
            features: vec!["watch".to_owned()],
        }));
        daemon_status_sig().set(DaemonStatusState(Some(status)));
        results_sig().set(ResultsState(rows));
        total_matches_sig().set(TotalMatches(total));
        total_size_sig().set(TotalSize(total_size));
        truncated_sig().set(TruncatedState(false));
        elapsed_ms_sig().set(ElapsedMs(Some(2)));
        volumes_incomplete_sig().set(VolumesIncomplete(volumes_incomplete));
        metadata_pending_sig().set(MetadataPending(metadata_pending));
        query_error_sig().set(QueryError(None));
        selected_index_sig().set(SelectedIndex(None));
    });
}

/// Seeds an offline/service-missing daemon state for testing service onboarding without touching SCM.
#[doc(hidden)]
pub fn seed_offline_for_test(service_state: DaemonServiceState) {
    bento::shell::init_autostart_for_test(false);
    batch(|| {
        test_seeded_sig().set(TestSeededState(true));
        suppress_daemon_probe_sig().set(SuppressDaemonProbeState(false));
        seeded_dataset_sig().set(SeededDatasetState(None));
        daemon_conn_sig().set(DaemonConnState(DaemonUiState::Offline(service_state)));
        daemon_status_sig().set(DaemonStatusState(None));
        results_sig().set(ResultsState(Vec::new()));
        total_matches_sig().set(TotalMatches(0));
        total_size_sig().set(TotalSize(None));
        truncated_sig().set(TruncatedState(false));
        elapsed_ms_sig().set(ElapsedMs(None));
        volumes_incomplete_sig().set(VolumesIncomplete(false));
        metadata_pending_sig().set(MetadataPending(false));
        query_error_sig().set(QueryError(None));
        selected_index_sig().set(SelectedIndex(None));
    });
}

/// Pushes a live [`DaemonStatus`] tick in tests (simulating USN watch updates).
#[doc(hidden)]
pub fn update_daemon_status_for_test(status: DaemonStatus) {
    set_daemon_status(status);
}

/// Seeds a connected non-seeded daemon state so headless tests can exercise the real
/// [`SearchEngine`](crate::goz::SearchEngine) dispatch & debounce pipeline without host SCM/pipe probes.
#[doc(hidden)]
pub fn seed_connected_live_engine_for_test() {
    bento::shell::init_autostart_for_test(false);
    batch(|| {
        test_seeded_sig().set(TestSeededState(false));
        suppress_daemon_probe_sig().set(SuppressDaemonProbeState(true));
        seeded_dataset_sig().set(SeededDatasetState(None));
        daemon_conn_sig().set(DaemonConnState(DaemonUiState::Connected {
            server: "gozd 0.7.2".to_owned(),
            ready: true,
            version_matches: true,
            supports_watch: true,
            features: vec!["watch".to_owned()],
        }));
        daemon_status_sig().set(DaemonStatusState(None));
        results_sig().set(ResultsState(Vec::new()));
        total_matches_sig().set(TotalMatches(0));
        total_size_sig().set(TotalSize(None));
        truncated_sig().set(TruncatedState(false));
        elapsed_ms_sig().set(ElapsedMs(None));
        volumes_incomplete_sig().set(VolumesIncomplete(false));
        metadata_pending_sig().set(MetadataPending(false));
        query_error_sig().set(QueryError(None));
        selected_index_sig().set(SelectedIndex(None));
    });
}

/// Returns the latest recorded search generation ID reactively for headless assertions.
#[doc(hidden)]
pub fn search_generation_for_test() -> u64 {
    search_gen_sig().get().0
}

pub(super) fn refresh_seeded_results() {
    let Some(dataset) = seeded_dataset_sig().get_untracked().0 else {
        return;
    };
    let raw_query = query_sig().get_untracked().0;
    let category = category_sig().get_untracked().0;
    let scope = scope_sig().get_untracked().0;
    let match_case = match_case_sig().get_untracked().0;
    let sort = sort_sig().get_untracked().0;

    let mut filtered: Vec<ResultItem> = dataset
        .into_iter()
        .filter(|item| matches_category(item, category))
        .filter(|item| match scope.as_deref() {
            Some(prefix) if !prefix.is_empty() => item
                .path
                .to_ascii_lowercase()
                .starts_with(&prefix.to_ascii_lowercase()),
            _ => true,
        })
        .filter(|item| matches_seeded_query(item, &raw_query, match_case))
        .collect();

    sort_seeded_items(&mut filtered, sort);

    let rows: Vec<SearchRow> = filtered.into_iter().map(SearchRow::from_item).collect();
    let total = rows.len() as u64;
    let total_size = {
        let has_any = rows.iter().any(|r| r.item.size.is_some());
        has_any.then(|| rows.iter().filter_map(|r| r.item.size).sum())
    };
    batch(|| {
        results_sig().set(ResultsState(rows));
        super::state::set_results_generation(super::state::current_generation());
        total_matches_sig().set(TotalMatches(total));
        total_size_sig().set(TotalSize(total_size));
        selected_index_sig().set(SelectedIndex(None));
        query_error_sig().set(QueryError(None));
    });
}

fn matches_category(item: &ResultItem, category: FileCategory) -> bool {
    let (_, name) = split_path(&item.path);
    let kind = detect_file_kind(name, item.is_dir);
    match category {
        FileCategory::All => true,
        FileCategory::Folders => item.is_dir,
        FileCategory::Documents => kind == FileIconKind::Document,
        FileCategory::Images => kind == FileIconKind::Image,
        FileCategory::Videos => kind == FileIconKind::Video,
        FileCategory::Audio => kind == FileIconKind::Audio,
        FileCategory::Archives => kind == FileIconKind::Archive,
        FileCategory::Code => kind == FileIconKind::Code,
    }
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star_p, mut star_t) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn matches_seeded_query(item: &ResultItem, query: &str, match_case: bool) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    let (_, name) = split_path(&item.path);
    for token in trimmed.split_whitespace() {
        if token.eq_ignore_ascii_case("folder:") {
            if !item.is_dir {
                return false;
            }
            continue;
        }
        if token.eq_ignore_ascii_case("regex:") {
            continue;
        }
        if let Some(ext_spec) = token.strip_prefix("ext:") {
            let exts: Vec<&str> = ext_spec.split(';').filter(|s| !s.is_empty()).collect();
            let file_ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
            if !exts.iter().any(|e| file_ext.eq_ignore_ascii_case(e)) {
                return false;
            }
            continue;
        }
        if let Some(neg) = token.strip_prefix('!') {
            if !neg.is_empty() {
                let hit = if match_case {
                    item.path.contains(neg)
                } else {
                    item.path
                        .to_ascii_lowercase()
                        .contains(&neg.to_ascii_lowercase())
                };
                if hit {
                    return false;
                }
            }
            continue;
        }
        let needle = token.trim_matches('"');
        if needle.contains('*') || needle.contains('?') {
            let target = if needle.contains('\\') || needle.contains('/') {
                item.path.as_str()
            } else {
                name
            };
            let hit = if match_case {
                glob_match(needle, target)
            } else {
                glob_match(&needle.to_ascii_lowercase(), &target.to_ascii_lowercase())
            };
            if !hit {
                return false;
            }
            continue;
        }
        let hit = if match_case {
            item.path.contains(needle)
        } else {
            item.path
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
        };
        if !hit {
            return false;
        }
    }
    true
}

fn sort_seeded_items(items: &mut [ResultItem], sort: SortSpec) {
    items.sort_by(|a, b| {
        let (pa, na) = split_path(&a.path);
        let (pb, nb) = split_path(&b.path);
        let cmp = match sort.key {
            SortKey::Name => na.to_ascii_lowercase().cmp(&nb.to_ascii_lowercase()),
            SortKey::Path => pa
                .to_ascii_lowercase()
                .cmp(&pb.to_ascii_lowercase())
                .then_with(|| na.to_ascii_lowercase().cmp(&nb.to_ascii_lowercase())),
            SortKey::Size => a.size.unwrap_or(0).cmp(&b.size.unwrap_or(0)),
            SortKey::DateModified => a.mtime_ft.unwrap_or(0).cmp(&b.mtime_ft.unwrap_or(0)),
            _ => na.to_ascii_lowercase().cmp(&nb.to_ascii_lowercase()),
        };
        match sort.dir {
            SortDir::Asc => cmp,
            SortDir::Desc => cmp.reverse(),
        }
    });
}

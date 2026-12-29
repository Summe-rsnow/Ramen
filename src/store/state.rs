//! Private reactive state definitions and internal `SearchEngine` handle helpers for Ramen's store.
//!
//! All [`Signal`] accessors are strictly `pub(super)` — never `pub`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use bento::hotkey::{HotkeyBinding, HotkeyStatus};
use bento::shell::{CloseBehavior, ThemeMode};
use bento::updater::UpdateStatus;
use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};

pub(super) fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

use crate::goz::{
    DaemonConnectionState, DaemonServiceState, DaemonStatus, FileCategory, FileIconKind,
    ResultItem, SearchEngine, SearchParams, SortSpec, detect_file_kind, split_path,
};

/// UI-facing connection state for the `gozd` daemon (including initial [`Self::Connecting`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DaemonUiState {
    #[default]
    Connecting,
    Connected {
        server: String,
        ready: bool,
        version_matches: bool,
        supports_watch: bool,
        features: Vec<String>,
    },
    Offline(DaemonServiceState),
    Untrusted,
    Error(String),
}

impl DaemonUiState {
    /// Converts a backend [`DaemonConnectionState`] into [`DaemonUiState`].
    pub fn from_connection(conn: DaemonConnectionState) -> Self {
        match conn {
            DaemonConnectionState::Connected {
                server,
                ready,
                version_matches,
                supports_watch,
                features,
            } => Self::Connected {
                server,
                ready,
                version_matches,
                supports_watch,
                features,
            },
            DaemonConnectionState::Offline(svc) => Self::Offline(svc),
            DaemonConnectionState::Untrusted => Self::Untrusted,
            DaemonConnectionState::Error(msg) => Self::Error(msg),
        }
    }

    /// Returns `true` when connected to `gozd`.
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }

    /// Returns `Some(server)` when connected to a `gozd` binary whose version differs from `0.7.2`.
    pub fn mismatched_server(&self) -> Option<&str> {
        match self {
            Self::Connected {
                server,
                version_matches: false,
                ..
            } => Some(server.as_str()),
            _ => None,
        }
    }
}

/// Pre-processed row model for `list` rendering without per-frame string splitting.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchRow {
    pub item: ResultItem,
    pub path_key: SharedString,
    pub parent_dir: SharedString,
    pub file_name: SharedString,
    pub icon_kind: FileIconKind,
    pub size_label: SharedString,
    pub mtime_label: SharedString,
}

impl SearchRow {
    /// Builds a [`SearchRow`] from a `goz` [`ResultItem`], splitting path and formatting size/time once.
    pub fn from_item(item: ResultItem) -> Self {
        let (parent, name) = split_path(&item.path);
        let icon_kind = detect_file_kind(name, item.is_dir);
        let size_label: SharedString = match item.size {
            Some(bytes) => bento::format::format_bytes(bytes).into(),
            None => "—".into(),
        };
        let mtime_label: SharedString = item
            .mtime_ft
            .and_then(bento::format::format_filetime_local)
            .map(SharedString::from)
            .unwrap_or_else(|| "—".into());

        Self {
            path_key: SharedString::from(item.path.clone()),
            parent_dir: SharedString::from(parent.to_owned()),
            file_name: SharedString::from(name.to_owned()),
            icon_kind,
            size_label,
            mtime_label,
            item,
        }
    }
}

/// Persisted user preferences stored under `ramen.prefs.v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RamenPrefs {
    pub theme_mode: ThemeMode,
    pub close_behavior: CloseBehavior,
    pub global_hotkey: HotkeyBinding,
    pub match_case: bool,
    pub auto_refresh: bool,
}

impl Default for RamenPrefs {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
            close_behavior: CloseBehavior::Ask,
            global_hotkey: HotkeyBinding::new(true, "alt+space"),
            match_case: false,
            auto_refresh: true,
        }
    }
}

// --- Private signal wrapper types ---

#[derive(Default, Clone, PartialEq)]
pub(super) struct QueryText(pub(super) String);

#[derive(Default, Clone, PartialEq)]
pub(super) struct SelectedCategory(pub(super) FileCategory);

#[derive(Default, Clone, PartialEq)]
pub(super) struct ScopeFilter(pub(super) Option<String>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct MatchCase(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct SortState(pub(super) SortSpec);

#[derive(Default, Clone, PartialEq)]
pub(super) struct ResultsState(pub(super) Vec<SearchRow>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct TotalMatches(pub(super) u64);

#[derive(Default, Clone, PartialEq)]
pub(super) struct TotalSize(pub(super) Option<u64>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct TruncatedState(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct ElapsedMs(pub(super) Option<u64>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct VolumesIncomplete(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct MetadataPending(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct QueryError(pub(super) Option<String>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct SelectedIndex(pub(super) Option<usize>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct DaemonConnState(pub(super) DaemonUiState);

#[derive(Default, Clone, PartialEq)]
pub(super) struct DaemonStatusState(pub(super) Option<DaemonStatus>);

#[derive(Clone, PartialEq)]
pub(super) struct AutoRefreshState(pub(super) bool);

impl Default for AutoRefreshState {
    fn default() -> Self {
        Self(true)
    }
}

#[derive(Default, Clone, PartialEq)]
pub(super) struct ServiceActionBusy(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct ServiceActionLabel(pub(super) Option<String>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct ServiceActionError(pub(super) Option<String>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct ThemeModeState(pub(super) ThemeMode);

#[derive(Default, Clone, PartialEq)]
pub(super) struct CloseBehaviorState(pub(super) CloseBehavior);

#[derive(Clone, PartialEq)]
pub(super) struct GlobalHotkeyState(pub(super) HotkeyBinding);

impl Default for GlobalHotkeyState {
    fn default() -> Self {
        Self(RamenPrefs::default().global_hotkey)
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct HotkeyStatusState(pub(super) HotkeyStatus);

impl Default for HotkeyStatusState {
    fn default() -> Self {
        Self(HotkeyStatus::Disabled)
    }
}

#[derive(Default, Clone, PartialEq)]
pub(super) struct SettingsOpen(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct AboutOpen(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct SyntaxHelpOpen(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct UninstallConfirmOpen(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct TrashConfirmTarget(pub(super) Option<SearchRow>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct TestSeededState(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct SuppressDaemonProbeState(pub(super) bool);

#[derive(Default, Clone, PartialEq)]
pub(super) struct SeededDatasetState(pub(super) Option<Vec<ResultItem>>);

#[derive(Default, Clone, PartialEq)]
pub(super) struct SearchGenState(pub(super) u64);

#[derive(Default, Clone, PartialEq)]
pub(super) struct ResultsGenState(pub(super) u64);

#[derive(Default, Clone, PartialEq)]
pub(super) struct HasSearchedInitial(pub(super) bool);

#[derive(Default, Clone)]
pub(super) struct QueryTimersMap(pub(super) Arc<Mutex<HashMap<u64, std::time::Instant>>>);

impl PartialEq for QueryTimersMap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Default)]
pub(super) struct EngineHandle(pub(super) Option<Arc<Mutex<SearchEngine>>>);

impl PartialEq for EngineHandle {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

// --- Private signal accessors (`pub(super)` only) ---

pub(super) fn query_sig() -> Signal<QueryText> {
    global::<QueryText>()
}
pub(super) fn category_sig() -> Signal<SelectedCategory> {
    global::<SelectedCategory>()
}
pub(super) fn scope_sig() -> Signal<ScopeFilter> {
    global::<ScopeFilter>()
}
pub(super) fn match_case_sig() -> Signal<MatchCase> {
    global::<MatchCase>()
}
pub(super) fn sort_sig() -> Signal<SortState> {
    global::<SortState>()
}
pub(super) fn results_sig() -> Signal<ResultsState> {
    global::<ResultsState>()
}
pub(super) fn total_matches_sig() -> Signal<TotalMatches> {
    global::<TotalMatches>()
}
pub(super) fn total_size_sig() -> Signal<TotalSize> {
    global::<TotalSize>()
}
pub(super) fn truncated_sig() -> Signal<TruncatedState> {
    global::<TruncatedState>()
}
pub(super) fn elapsed_ms_sig() -> Signal<ElapsedMs> {
    global::<ElapsedMs>()
}
pub(super) fn volumes_incomplete_sig() -> Signal<VolumesIncomplete> {
    global::<VolumesIncomplete>()
}
pub(super) fn metadata_pending_sig() -> Signal<MetadataPending> {
    global::<MetadataPending>()
}
pub(super) fn query_error_sig() -> Signal<QueryError> {
    global::<QueryError>()
}
pub(super) fn selected_index_sig() -> Signal<SelectedIndex> {
    global::<SelectedIndex>()
}
pub(super) fn daemon_conn_sig() -> Signal<DaemonConnState> {
    global::<DaemonConnState>()
}
pub(super) fn daemon_status_sig() -> Signal<DaemonStatusState> {
    global::<DaemonStatusState>()
}
pub(super) fn auto_refresh_sig() -> Signal<AutoRefreshState> {
    global::<AutoRefreshState>()
}
pub(super) fn service_busy_sig() -> Signal<ServiceActionBusy> {
    global::<ServiceActionBusy>()
}
pub(super) fn service_label_sig() -> Signal<ServiceActionLabel> {
    global::<ServiceActionLabel>()
}
pub(super) fn service_error_sig() -> Signal<ServiceActionError> {
    global::<ServiceActionError>()
}
pub(super) fn theme_mode_sig() -> Signal<ThemeModeState> {
    global::<ThemeModeState>()
}
pub(super) fn close_behavior_sig() -> Signal<CloseBehaviorState> {
    global::<CloseBehaviorState>()
}
pub(super) fn global_hotkey_sig() -> Signal<GlobalHotkeyState> {
    global::<GlobalHotkeyState>()
}
pub(super) fn hotkey_status_sig() -> Signal<HotkeyStatusState> {
    global::<HotkeyStatusState>()
}
pub(super) fn settings_open_sig() -> Signal<SettingsOpen> {
    global::<SettingsOpen>()
}
pub(super) fn about_open_sig() -> Signal<AboutOpen> {
    global::<AboutOpen>()
}
pub(super) fn syntax_help_open_sig() -> Signal<SyntaxHelpOpen> {
    global::<SyntaxHelpOpen>()
}
pub(super) fn uninstall_confirm_open_sig() -> Signal<UninstallConfirmOpen> {
    global::<UninstallConfirmOpen>()
}
pub(super) fn trash_confirm_target_sig() -> Signal<TrashConfirmTarget> {
    global::<TrashConfirmTarget>()
}
pub(super) fn update_status_sig() -> Signal<UpdateStatus> {
    global::<UpdateStatus>()
}
pub(super) fn test_seeded_sig() -> Signal<TestSeededState> {
    global::<TestSeededState>()
}
pub(super) fn suppress_daemon_probe_sig() -> Signal<SuppressDaemonProbeState> {
    global::<SuppressDaemonProbeState>()
}
pub(super) fn seeded_dataset_sig() -> Signal<SeededDatasetState> {
    global::<SeededDatasetState>()
}
pub(super) fn search_gen_sig() -> Signal<SearchGenState> {
    global::<SearchGenState>()
}
pub(super) fn results_gen_sig() -> Signal<ResultsGenState> {
    global::<ResultsGenState>()
}
pub(super) fn has_searched_initial_sig() -> Signal<HasSearchedInitial> {
    global::<HasSearchedInitial>()
}
pub(super) fn query_timers_sig() -> Signal<QueryTimersMap> {
    global::<QueryTimersMap>()
}
pub(super) fn engine_sig() -> Signal<EngineHandle> {
    global::<EngineHandle>()
}

// --- Internal helpers shared across store submodules ---

pub(super) fn ensure_engine() -> Arc<Mutex<SearchEngine>> {
    if let Some(handle) = engine_sig().with_untracked(|h| h.0.clone()) {
        return handle;
    }
    let engine = SearchEngine::new();
    engine.set_auto_refresh(auto_refresh_sig().get_untracked().0);
    let handle = Arc::new(Mutex::new(engine));
    engine_sig().set(EngineHandle(Some(Arc::clone(&handle))));
    handle
}

pub(super) fn current_engine() -> Option<Arc<Mutex<SearchEngine>>> {
    engine_sig().with_untracked(|h| h.0.clone())
}

pub(super) fn take_engine() -> Option<Arc<Mutex<SearchEngine>>> {
    let existing = current_engine();
    if existing.is_some() {
        engine_sig().set(EngineHandle(None));
    }
    existing
}

pub(super) fn is_test_seeded() -> bool {
    test_seeded_sig().get_untracked().0
}

pub(super) fn is_daemon_probe_suppressed() -> bool {
    suppress_daemon_probe_sig().get_untracked().0
}

pub(super) fn current_search_params() -> SearchParams {
    SearchParams {
        raw_query: query_sig().get_untracked().0,
        category: category_sig().get_untracked().0,
        scope: scope_sig().get_untracked().0,
        sort: sort_sig().get_untracked().0,
        match_case: match_case_sig().get_untracked().0,
        max_items: 2000,
        want_size: true,
        want_mtime: true,
    }
}

pub(super) fn record_generation(generation: u64) {
    search_gen_sig().set(SearchGenState(generation));
    let timers = query_timers_sig().with_untracked(|m| Arc::clone(&m.0));
    let mut guard = lock_unpoisoned(&timers);
    guard.retain(|g, _| generation.saturating_sub(*g) < 32);
    guard.insert(generation, std::time::Instant::now());
}

pub(super) fn take_generation_elapsed_ms(generation: u64) -> Option<u64> {
    let timers = query_timers_sig().with_untracked(|m| Arc::clone(&m.0));
    let started = lock_unpoisoned(&timers).remove(&generation)?;
    Some(started.elapsed().as_millis() as u64)
}

pub(super) fn current_generation() -> u64 {
    search_gen_sig().get_untracked().0
}

pub(super) fn current_results_generation() -> u64 {
    results_gen_sig().get_untracked().0
}

pub(super) fn set_results_generation(generation: u64) {
    results_gen_sig().set(ResultsGenState(generation));
}

pub(super) fn set_service_busy(busy: bool, label: Option<String>, error: Option<String>) {
    batch(|| {
        service_busy_sig().set(ServiceActionBusy(busy));
        service_label_sig().set(ServiceActionLabel(label));
        service_error_sig().set(ServiceActionError(error));
    });
}

pub(super) fn is_service_busy() -> bool {
    service_busy_sig().get_untracked().0
}

//! Daemon connection, volume status, and service management getters/updaters.

use nsh_core::prelude::*;

use super::actions;
use super::prefs::persist_prefs;
use super::state::{
    AutoRefreshState, DaemonConnState, DaemonStatusState, DaemonUiState, HasSearchedInitial,
    auto_refresh_sig, current_engine, daemon_conn_sig, daemon_status_sig,
    has_searched_initial_sig, service_busy_sig, service_error_sig, service_label_sig,
};
use crate::goz::{DaemonConnectionState, DaemonStatus};

pub(super) fn set_daemon_connection(conn: DaemonConnectionState) {
    let ui_state = DaemonUiState::from_connection(conn);
    let connected = ui_state.is_connected();
    let should_kick_initial = connected && !has_searched_initial_sig().get_untracked().0;

    batch(|| {
        daemon_conn_sig().set(DaemonConnState(ui_state));
        if !connected {
            daemon_status_sig().set(DaemonStatusState(None));
        }
        if should_kick_initial {
            has_searched_initial_sig().set(HasSearchedInitial(true));
        }
    });

    if should_kick_initial {
        actions::submit_search_immediate();
    }
}

pub(super) fn set_daemon_status(status: DaemonStatus) {
    daemon_status_sig().set(DaemonStatusState(Some(status)));
}

pub fn daemon_state() -> DaemonUiState {
    daemon_conn_sig().get().0
}

pub fn daemon_state_untracked() -> DaemonUiState {
    daemon_conn_sig().get_untracked().0
}

pub fn is_connected() -> bool {
    daemon_conn_sig().with(|s| s.0.is_connected())
}

pub fn daemon_status() -> Option<DaemonStatus> {
    daemon_status_sig().get().0
}

pub fn total_indexed_entries() -> u64 {
    daemon_status_sig().with(|s| {
        s.0.as_ref()
            .map(|st| st.volumes.iter().map(|v| v.entries).sum())
            .unwrap_or(0)
    })
}

pub fn service_action_busy() -> bool {
    service_busy_sig().get().0
}

pub fn service_action_label() -> Option<String> {
    service_label_sig().get().0
}

pub fn service_action_error() -> Option<String> {
    service_error_sig().get().0
}

pub fn auto_refresh() -> bool {
    auto_refresh_sig().get().0
}

pub fn set_auto_refresh(enabled: bool) {
    auto_refresh_sig().set(AutoRefreshState(enabled));
    if let Some(engine) = current_engine() {
        engine.lock().set_auto_refresh(enabled);
    }
    persist_prefs();
}

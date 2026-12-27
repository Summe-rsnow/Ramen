//! Daemon connection, volume status, and service management getters/updaters.

use nsh_core::prelude::*;

use super::actions;
use super::prefs::persist_prefs;
use super::state::{
    AutoRefreshState, DaemonConnState, DaemonStatusState, DaemonUiState, HasSearchedInitial,
    VolumesIncomplete, auto_refresh_sig, current_engine, daemon_conn_sig, daemon_status_sig,
    has_searched_initial_sig, lock_unpoisoned, service_busy_sig, service_error_sig,
    service_label_sig, volumes_incomplete_sig,
};
use crate::goz::{DaemonConnectionState, DaemonStatus, VolumePhase};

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
    let incomplete = status.volumes_incomplete;
    batch(|| {
        daemon_status_sig().set(DaemonStatusState(Some(status)));
        volumes_incomplete_sig().set(VolumesIncomplete(incomplete));
        // Keep `DaemonUiState::Connected { ready, .. }` synchronized when indexing completes (`ISSUE-010`).
        daemon_conn_sig().update(|conn| {
            if let DaemonUiState::Connected { ready, .. } = &mut conn.0 {
                *ready = !incomplete;
            }
        });
    });
}

/// Returns a concise per-volume indexing progress summary while volumes are bootstrapping,
/// rescanning, or offline/failed (`ISSUE-010`).
pub fn indexing_progress_summary() -> Option<String> {
    daemon_status_sig().with(|s| {
        let st = s.0.as_ref()?;
        let total = st.volumes.len();
        if total == 0 {
            return None;
        }
        let mut ready_count = 0usize;
        let mut active_mounts = Vec::new();
        let mut failed_mounts = Vec::new();
        for vol in &st.volumes {
            let label = vol
                .mounts
                .first()
                .cloned()
                .unwrap_or_else(|| vol.guid.clone());
            match vol.phase {
                VolumePhase::Live | VolumePhase::Snapshot => ready_count += 1,
                VolumePhase::Bootstrapping | VolumePhase::Rescanning => active_mounts.push(label),
                VolumePhase::Offline | VolumePhase::Failed { .. } => failed_mounts.push(label),
            }
        }
        if !active_mounts.is_empty() {
            Some(format!(
                "索引构建中 {ready_count}/{total} 卷 ({})",
                active_mounts.join(" ")
            ))
        } else if !failed_mounts.is_empty() && st.volumes_incomplete {
            Some(format!(
                "索引不完整 {ready_count}/{total} 卷 ({} 异常)",
                failed_mounts.join(" ")
            ))
        } else {
            None
        }
    })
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
        lock_unpoisoned(&engine).set_auto_refresh(enabled);
    }
    persist_prefs();
}

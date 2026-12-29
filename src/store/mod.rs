//! Centralized reactive store for Ramen.
//!
//! All signals are strictly private to this module (zero `pub Signal` exposure).
//! Views and dialogs read state via tracked getters and dispatch mutations via
//! semantic actions across submodules.

mod actions;
mod daemon;
mod keymap;
mod prefs;
mod search;
mod state;
mod test_seed;
#[cfg(test)]
mod tests;

pub use actions::{
    check_for_updates, copy_path, install_or_upgrade_service_action, open_entry,
    reconnect_or_refresh, reveal_entry, shutdown_engine, start_engine_poller,
    start_engine_poller_with_visibility, start_service_action, submit_search_immediate,
    trash_entry, uninstall_service_action,
};
pub use daemon::{
    auto_refresh, daemon_state, daemon_state_untracked, daemon_status, indexing_progress_summary,
    is_connected, service_action_busy, service_action_error, service_action_label,
    set_auto_refresh, total_indexed_entries,
};
pub use keymap::{
    ACTION_SYNTAX_HELP, build_ramen_keymap_registry, desktop_keymap, desktop_keymap_label,
    is_keymap_recording, persist_desktop_keymap, rebind_desktop_shortcut,
    replace_desktop_shortcut_conflicts, reset_all_desktop_shortcuts, reset_desktop_shortcut,
    set_keymap_recording, unbind_desktop_shortcut,
};
pub use prefs::{
    about_open, available_update_version, close_behavior, close_behavior_untracked,
    close_trash_confirm, dismiss_top_dialog, global_hotkey, hotkey_status, load, notices,
    request_trash_entry, set_about_open, set_close_behavior, set_global_hotkey, set_hotkey_status,
    set_settings_open, set_syntax_help_open, set_theme_mode, set_uninstall_confirm_open,
    settings_open, syntax_help_open, theme_mode, trash_confirm_target, uninstall_confirm_open,
    update_status,
};
pub use search::{
    apply_syntax_example, category, clear_query, composed_query_preview, elapsed_ms, is_truncated,
    match_case, metadata_pending, move_selection, query, query_error, query_untracked, result_at,
    result_at_untracked, result_count, result_keys, scope, select_first, select_last,
    selected_index, selected_index_untracked, selected_or_first_row, selected_row, set_category,
    set_query, set_scope, set_selected_index, sort, submit_or_open_selected, toggle_match_case,
    toggle_sort, total_matches, total_size, volumes_incomplete,
};
pub use state::{DaemonUiState, RamenPrefs, SearchRow};
pub use test_seed::{
    search_generation_for_test, seed_connected_live_engine_for_test, seed_offline_for_test,
    seed_results_for_test, update_daemon_status_for_test,
};

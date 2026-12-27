//! Persisted user preferences, notices, updater status, and modal dialog visibility.

use bento::hotkey::{HotkeyBinding, HotkeyStatus};
use bento::shell::{CloseBehavior, NoticeCenter, ThemeMode};
use bento::updater::UpdateStatus;
use nsh_core::prelude::*;
use nsh_core::storage::Storage;

use super::state::{
    AboutOpen, AutoRefreshState, CloseBehaviorState, DaemonConnState, DaemonUiState,
    GlobalHotkeyState, HotkeyStatusState, MatchCase, RamenPrefs, SearchRow, SettingsOpen,
    SyntaxHelpOpen, ThemeModeState, TrashConfirmTarget, UninstallConfirmOpen, about_open_sig,
    auto_refresh_sig, close_behavior_sig, daemon_conn_sig, global_hotkey_sig, hotkey_status_sig,
    is_test_seeded, match_case_sig, settings_open_sig, syntax_help_open_sig, theme_mode_sig,
    trash_confirm_target_sig, uninstall_confirm_open_sig, update_status_sig,
};

const PREFS_STORAGE_KEY: &str = "ramen.prefs.v1";

pub(super) fn persist_prefs() {
    let prefs = RamenPrefs {
        theme_mode: theme_mode_sig().get_untracked().0,
        close_behavior: close_behavior_sig().get_untracked().0,
        global_hotkey: global_hotkey_sig().get_untracked().0,
        match_case: match_case_sig().get_untracked().0,
        auto_refresh: auto_refresh_sig().get_untracked().0,
    };
    if let Ok(json) = serde_json::to_string(&prefs)
        && let Err(err) = Storage::set_item(PREFS_STORAGE_KEY, json)
    {
        log::warn!("Failed to persist Ramen prefs: {err}");
    }
}

/// Initializes store state on app startup from `Storage` without blocking the UI thread.
pub fn load() {
    if is_test_seeded() {
        return;
    }
    let prefs = Storage::get_item(PREFS_STORAGE_KEY)
        .and_then(|raw| serde_json::from_str::<RamenPrefs>(&raw).ok())
        .unwrap_or_default();

    batch(|| {
        theme_mode_sig().set(ThemeModeState(prefs.theme_mode));
        close_behavior_sig().set(CloseBehaviorState(prefs.close_behavior));
        global_hotkey_sig().set(GlobalHotkeyState(prefs.global_hotkey));
        match_case_sig().set(MatchCase(prefs.match_case));
        auto_refresh_sig().set(AutoRefreshState(prefs.auto_refresh));
        daemon_conn_sig().set(DaemonConnState(DaemonUiState::Connecting));
    });

    bento::shell::init_autostart("com.xcmm.ramen", Some("Ramen"));
    super::keymap::load_persisted_keymap();
    prefs.theme_mode.apply();
}

// --- Preferences: Theme, CloseBehavior, Global Hotkey ---

pub fn theme_mode() -> ThemeMode {
    theme_mode_sig().get().0
}

pub fn set_theme_mode(mode: ThemeMode) {
    theme_mode_sig().set(ThemeModeState(mode));
    mode.apply();
    persist_prefs();
}

pub fn close_behavior() -> CloseBehavior {
    close_behavior_sig().get().0
}

pub fn close_behavior_untracked() -> CloseBehavior {
    close_behavior_sig().get_untracked().0
}

pub fn set_close_behavior(behavior: CloseBehavior) {
    close_behavior_sig().set(CloseBehaviorState(behavior));
    persist_prefs();
}

pub fn global_hotkey() -> HotkeyBinding {
    global_hotkey_sig().get().0
}

pub fn set_global_hotkey(binding: HotkeyBinding) {
    global_hotkey_sig().set(GlobalHotkeyState(binding));
    persist_prefs();
}

pub fn hotkey_status() -> HotkeyStatus {
    hotkey_status_sig().get().0
}

pub fn set_hotkey_status(status: HotkeyStatus) {
    hotkey_status_sig().set(HotkeyStatusState(status));
}

// --- Notices, Updater, & Modal Dialogs ---

pub fn notices() -> NoticeCenter {
    NoticeCenter::global()
}

pub fn update_status() -> UpdateStatus {
    update_status_sig().get()
}

pub fn available_update_version() -> Option<String> {
    match update_status_sig().get() {
        UpdateStatus::Available(info) => Some(info.version),
        _ => None,
    }
}

pub fn settings_open() -> bool {
    settings_open_sig().get().0
}

pub fn set_settings_open(open: bool) {
    if !open {
        super::keymap::set_keymap_recording(false);
    }
    settings_open_sig().set(SettingsOpen(open));
}

pub fn about_open() -> bool {
    about_open_sig().get().0
}

pub fn set_about_open(open: bool) {
    about_open_sig().set(AboutOpen(open));
}

pub fn syntax_help_open() -> bool {
    syntax_help_open_sig().get().0
}

pub fn set_syntax_help_open(open: bool) {
    syntax_help_open_sig().set(SyntaxHelpOpen(open));
}

pub fn uninstall_confirm_open() -> bool {
    uninstall_confirm_open_sig().get().0
}

pub fn set_uninstall_confirm_open(open: bool) {
    uninstall_confirm_open_sig().set(UninstallConfirmOpen(open));
}

pub fn trash_confirm_target() -> Option<SearchRow> {
    trash_confirm_target_sig().get().0
}

pub fn request_trash_entry(row: SearchRow) {
    trash_confirm_target_sig().set(TrashConfirmTarget(Some(row)));
}

pub fn close_trash_confirm() {
    trash_confirm_target_sig().set(TrashConfirmTarget(None));
}

/// Closes whichever modal dialog is topmost (returns `true` if a dialog was closed).
pub fn dismiss_top_dialog() -> bool {
    if trash_confirm_target_sig().get_untracked().0.is_some() {
        close_trash_confirm();
        return true;
    }
    if uninstall_confirm_open_sig().get_untracked().0 {
        set_uninstall_confirm_open(false);
        return true;
    }
    if syntax_help_open_sig().get_untracked().0 {
        set_syntax_help_open(false);
        return true;
    }
    if settings_open_sig().get_untracked().0 {
        set_settings_open(false);
        return true;
    }
    if about_open_sig().get_untracked().0 {
        set_about_open(false);
        return true;
    }
    false
}

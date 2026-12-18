//! Unit tests for Ramen's store models, preferences, selection, and dialog state.

use bento::hotkey::HotkeyBinding;
use bento::keymap::{
    KeymapRebindError, PersistedKeymap, ShortcutValidationError, actions as keymap_actions,
    validate_desktop_shortcut,
};
use bento::shell::{CloseBehavior, ThemeMode};
use nsh_core::platform::Os;

use super::keymap::{ACTION_SYNTAX_HELP, build_ramen_keymap_registry};
use super::state::{DaemonUiState, RamenPrefs, SearchRow};
use crate::goz::{DaemonConnectionState, FileIconKind, ResultItem};

#[test]
fn ramen_prefs_default_and_json_round_trip() {
    let def = RamenPrefs::default();
    assert_eq!(def.theme_mode, ThemeMode::System);
    assert_eq!(def.close_behavior, CloseBehavior::Ask);
    assert!(def.global_hotkey.enabled);
    assert_eq!(def.global_hotkey.keystroke, "alt+space");
    assert!(!def.match_case);
    assert!(def.auto_refresh);

    let custom = RamenPrefs {
        theme_mode: ThemeMode::Dark,
        close_behavior: CloseBehavior::Tray,
        global_hotkey: HotkeyBinding::new(false, "ctrl+shift+space"),
        match_case: true,
        auto_refresh: false,
    };
    let json = serde_json::to_string(&custom).unwrap();
    let back: RamenPrefs = serde_json::from_str(&json).unwrap();
    assert_eq!(back, custom);

    // Partial JSON falls back cleanly for missing fields.
    let partial: RamenPrefs = serde_json::from_str(r#"{"match_case":true}"#).unwrap();
    assert!(partial.match_case);
    assert!(partial.global_hotkey.enabled);
    assert_eq!(partial.global_hotkey.keystroke, "alt+space");
}

#[test]
fn search_row_splits_path_detects_icon_and_formats_metadata() {
    let file = SearchRow::from_item(ResultItem {
        path: r"C:\Projects\Ramen\src\main.rs".to_owned(),
        size: Some(2048),
        mtime_ft: Some(133_500_000_000_000_000),
        is_dir: false,
        ..Default::default()
    });
    assert_eq!(file.file_name.as_str(), "main.rs");
    assert_eq!(file.parent_dir.as_str(), r"C:\Projects\Ramen\src");
    assert_eq!(file.icon_kind, FileIconKind::Code);
    assert_eq!(file.size_label.as_str(), "2.0 KB");
    assert_eq!(file.mtime_label.len(), 16);

    let dir = SearchRow::from_item(ResultItem {
        path: r"C:\Projects\Ramen".to_owned(),
        size: None,
        mtime_ft: None,
        is_dir: true,
        ..Default::default()
    });
    assert_eq!(dir.file_name.as_str(), "Ramen");
    assert_eq!(dir.parent_dir.as_str(), r"C:\Projects");
    assert_eq!(dir.icon_kind, FileIconKind::Folder);
    assert_eq!(dir.size_label.as_str(), "—");
    assert_eq!(dir.mtime_label.as_str(), "—");
}

#[test]
fn daemon_ui_state_tracks_connection_and_version_mismatch() {
    assert!(!DaemonUiState::Connecting.is_connected());
    assert_eq!(DaemonUiState::Connecting.mismatched_server(), None);

    let ok = DaemonUiState::from_connection(DaemonConnectionState::Connected {
        server: "gozd 0.7.2".to_owned(),
        ready: true,
        version_matches: true,
        supports_watch: true,
        features: vec!["watch".to_owned()],
    });
    assert!(ok.is_connected());
    assert_eq!(ok.mismatched_server(), None);

    let old = DaemonUiState::from_connection(DaemonConnectionState::Connected {
        server: "gozd 0.6.0".to_owned(),
        ready: true,
        version_matches: false,
        supports_watch: false,
        features: vec![],
    });
    assert!(old.is_connected());
    assert_eq!(old.mismatched_server(), Some("gozd 0.6.0"));

    assert!(!DaemonUiState::from_connection(DaemonConnectionState::Untrusted).is_connected());
    assert!(
        !DaemonUiState::from_connection(DaemonConnectionState::Offline(
            crate::goz::DaemonServiceState::Stopped
        ))
        .is_connected()
    );
    assert!(
        !DaemonUiState::from_connection(DaemonConnectionState::Error("pipe timeout".into()))
            .is_connected()
    );
}

#[test]
fn search_row_handles_drive_roots_unicode_and_special_filenames() {
    let unicode_pdf = SearchRow::from_item(ResultItem {
        path: r"D:\资料\项目规划.pdf".to_owned(),
        size: Some(1_536),
        mtime_ft: None,
        is_dir: false,
        ..Default::default()
    });
    assert_eq!(unicode_pdf.file_name.as_str(), "项目规划.pdf");
    assert_eq!(unicode_pdf.parent_dir.as_str(), r"D:\资料");
    assert_eq!(unicode_pdf.icon_kind, FileIconKind::Document);

    let makefile = SearchRow::from_item(ResultItem {
        path: r"C:\Makefile".to_owned(),
        size: Some(512),
        mtime_ft: None,
        is_dir: false,
        ..Default::default()
    });
    assert_eq!(makefile.file_name.as_str(), "Makefile");
    assert_eq!(makefile.parent_dir.as_str(), r"C:\");
    assert_eq!(makefile.icon_kind, FileIconKind::Code);

    let drive_root = SearchRow::from_item(ResultItem {
        path: r"C:\".to_owned(),
        size: None,
        mtime_ft: None,
        is_dir: true,
        ..Default::default()
    });
    assert_eq!(drive_root.file_name.as_str(), r"C:\");
    assert_eq!(drive_root.parent_dir.as_str(), "");
    assert_eq!(drive_root.icon_kind, FileIconKind::Folder);
}

#[test]
fn ramen_keymap_registry_defaults_reject_f11_detect_conflicts_and_roundtrip_json() {
    let mut reg = build_ramen_keymap_registry();
    let os = Os::Windows;

    assert_eq!(
        reg.effective_shortcut(keymap_actions::APP_SETTINGS),
        Some("mod+,")
    );
    assert_eq!(
        reg.effective_shortcut(keymap_actions::SEARCH_FOCUS),
        Some("mod+f")
    );
    assert_eq!(
        reg.effective_shortcut(keymap_actions::APP_REFRESH),
        Some("mod+r")
    );
    assert_eq!(
        reg.effective_shortcut(keymap_actions::NAVIGATION_BACK),
        Some("alt+left")
    );
    assert_eq!(
        reg.effective_shortcut(keymap_actions::WINDOW_FULLSCREEN),
        Some("alt+enter")
    );
    assert_eq!(reg.effective_shortcut(ACTION_SYNTAX_HELP), Some("mod+/"));

    for action in reg.actions() {
        let raw = reg.effective_shortcut(&action.id).unwrap();
        assert!(
            validate_desktop_shortcut(raw, os).is_ok(),
            "default shortcut for {} must be non-reserved",
            action.id
        );
    }

    assert!(matches!(
        reg.rebind(keymap_actions::WINDOW_FULLSCREEN, "F11", os),
        Err(KeymapRebindError::Validation(
            ShortcutValidationError::Reserved { .. }
        ))
    ));

    assert!(matches!(
        reg.rebind(keymap_actions::SEARCH_FOCUS, "ctrl+,", os),
        Err(KeymapRebindError::Conflict { ref existing_action_id, .. })
            if existing_action_id == keymap_actions::APP_SETTINGS
    ));

    reg.rebind(keymap_actions::SEARCH_FOCUS, "ctrl+shift+k", os)
        .unwrap();
    let json = reg.to_persisted().to_json_string().unwrap();
    let parsed = PersistedKeymap::from_json_str(&json).unwrap();
    let mut restored = build_ramen_keymap_registry();
    restored.apply_persisted(&parsed, os);
    assert_eq!(
        restored.effective_shortcut(keymap_actions::SEARCH_FOCUS),
        Some("ctrl+shift+k")
    );
}

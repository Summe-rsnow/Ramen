//! Headless UI integration tests covering Ramen's shell, onboarding flow,
//! seeded search workspace, filtering, sorting, keyboard navigation, context menu,
//! virtualized scrolling, and modal dialogs.

use std::time::Duration;

use nsh_app_ramen::goz::{
    DaemonServiceState, DaemonStatus, ResultItem, VolumePhase, VolumeStatus,
};
use nsh_app_ramen::{shell, store};
use nsh_base::theme;
use nsh_core::Checked;
use nsh_core::platform::{Idiom, Os};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::Headless;

fn start_desktop<C: Component>(width: f32, height: f32) -> Result<Headless, String>
where
    C::Props: Default,
{
    let mut cfg = EngineConfig::new(Root::of::<C>());
    cfg.viewport = Size::new(Points(width), Points(height));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    Headless::start(cfg).map_err(|e| e.to_string())
}

fn sample_status(volumes_incomplete: bool, metadata_pending: bool) -> DaemonStatus {
    DaemonStatus {
        volumes: vec![VolumeStatus {
            guid: r"\\?\Volume{00000000-0000-0000-0000-000000000001}\".to_owned(),
            mounts: vec![r"C:\".to_owned()],
            phase: if volumes_incomplete {
                VolumePhase::Rescanning
            } else {
                VolumePhase::Live
            },
            entries: 420_000,
            generation: 42,
            metadata_pending,
            journal_max_bytes: Some(32 * 1024 * 1024),
            has_orphans: false,
            has_parent_cycle: false,
            names_waiting: 0,
            placeholders_created: 0,
            delete_of_unknown: 0,
            stale_slots: 0,
            link_reconciles_dropped: 0,
            memory: None,
            columns: Vec::new(),
        }],
        volumes_incomplete,
        process_working_set: 24 * 1024 * 1024,
        process_private_bytes: 16 * 1024 * 1024,
    }
}

fn sample_items() -> Vec<ResultItem> {
    const FT: i64 = 133_500_000_000_000_000;
    vec![
        ResultItem {
            path: r"C:\repo\src\main.rs".to_owned(),
            size: Some(4096),
            mtime_ft: Some(FT),
            is_dir: false,
            ..Default::default()
        },
        ResultItem {
            path: r"C:\repo\src\lib.rs".to_owned(),
            size: Some(2048),
            mtime_ft: Some(FT + 10_000_000),
            is_dir: false,
            ..Default::default()
        },
        ResultItem {
            path: r"C:\repo\docs\README.md".to_owned(),
            size: Some(1536),
            mtime_ft: Some(FT + 20_000_000),
            is_dir: false,
            ..Default::default()
        },
        ResultItem {
            path: r"C:\repo\assets\logo.png".to_owned(),
            size: Some(8192),
            mtime_ft: Some(FT + 30_000_000),
            is_dir: false,
            ..Default::default()
        },
        ResultItem {
            path: r"C:\repo\UpperCaseFile.RS".to_owned(),
            size: Some(512),
            mtime_ft: Some(FT + 40_000_000),
            is_dir: false,
            ..Default::default()
        },
        ResultItem {
            path: r"C:\repo\src".to_owned(),
            size: None,
            mtime_ft: None,
            is_dir: true,
            ..Default::default()
        },
    ]
}

fn seeded_shell_wrapper() -> impl IntoElement {
    bento::shell::desktop_window("Ramen", 820.0, 540.0, 48.0, || {
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
    })
}

#[component]
fn OnboardingNotInstalledApp() -> impl IntoElement {
    store::seed_offline_for_test(DaemonServiceState::NotInstalled);
    seeded_shell_wrapper()
}

#[component]
fn OnboardingStoppedApp() -> impl IntoElement {
    store::seed_offline_for_test(DaemonServiceState::Stopped);
    seeded_shell_wrapper()
}

#[component]
fn SeededWorkspaceApp() -> impl IntoElement {
    store::seed_results_for_test(
        sample_items(),
        sample_status(true, true),
        false,
        true,
        true,
    );
    seeded_shell_wrapper()
}

#[component]
fn LargeResultsApp() -> impl IntoElement {
    let items = (0..120)
        .map(|i| ResultItem {
            path: format!(r"C:\bulk\item_{i:03}.txt"),
            size: Some((i as u64 + 1) * 1024),
            mtime_ft: Some(133_500_000_000_000_000 + (i as i64) * 10_000_000),
            is_dir: false,
            ..Default::default()
        })
        .collect();
    store::seed_results_for_test(items, sample_status(false, false), true, false, false);
    seeded_shell_wrapper()
}

#[test]
fn app_shell_renders_titlebar_order_theme_and_dialogs() -> Result<(), String> {
    let mut app = start_desktop::<nsh_app_ramen::App>(1040.0, 680.0)?;
    app.wait_for("Ramen")?;
    assert!(app.screen().shows(concat!("v", env!("CARGO_PKG_VERSION"))));

    // Verify title-bar right-hand controls place autostart + action icons left of the theme switcher
    let layout = app.screen().layout_nodes();
    let autostart_id = app.screen().id("label:开机自启")?;
    let refresh_id = app.screen().id("role:button[刷新或重新连接]")?;
    let settings_id = app.screen().id("role:button[设置与快捷键]")?;
    let about_id = app.screen().id("role:button[关于]")?;
    let theme_id = app.screen().id("role:button[跟随系统]")?;
    let x_of = |id| -> Result<f32, String> {
        layout
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.bounds.origin.x.0)
            .ok_or_else(|| format!("missing layout bounds for {id:?}"))
    };
    assert!(x_of(autostart_id)? < x_of(refresh_id)?);
    assert!(x_of(refresh_id)? < x_of(settings_id)?);
    assert!(x_of(settings_id)? < x_of(about_id)?);
    assert!(x_of(about_id)? < x_of(theme_id)?);

    // Open Settings & Service dialog from title bar, inspect controls, then close
    app.press("label:设置与快捷键")?;
    app.wait_for("设置与服务")?;
    assert!(app.screen().shows("全局召唤快捷键"));
    assert!(app.screen().shows("Alt+Space"));
    assert!(app.screen().shows("Ctrl+Shift+Space"));
    assert!(app.screen().shows("Ctrl+Alt+F"));
    assert!(app.screen().shows("每次询问"));
    assert!(app.screen().shows("最小化到托盘"));
    assert!(app.screen().shows("直接退出应用"));
    assert!(app.screen().shows("文件变化时自动刷新搜索结果"));
    assert!(app.screen().shows("后台索引服务 (gozd v0.7.2)"));
    assert!(app.screen().shows("安装 / 升级 goz v0.7.2"));

    // Verify close_behavior_selector and auto_refresh toggle update cleanly
    app.press("最小化到托盘")?;
    app.press("直接退出应用")?;
    app.press("每次询问")?;
    app.press("label:文件变化时自动刷新")?;
    app.press("label:文件变化时自动刷新")?;

    app.press("关闭")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;

    // Open Settings via Mod+, and dismiss via Escape
    app.press_key("mod+,")?;
    app.wait_for("设置与服务")?;
    app.press_key("escape")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;

    // Open About dialog from brand pill
    app.press("label:关于 Ramen")?;
    app.wait_for("版本更新")?;
    assert!(app.screen().shows("Summe-rsnow/Ramen"));
    assert!(app.screen().shows(concat!("v", env!("CARGO_PKG_VERSION"))));
    app.press("关闭")?;
    app.wait_for_gone("版本更新", Duration::from_secs(2))?;

    // Open Search Syntax quick reference dialog
    app.press("label:搜索语法")?;
    app.wait_for("goz 搜索语法速查")?;
    assert!(app.screen().shows("*.rs"));
    assert!(app.screen().shows("folder:"));
    assert!(app.screen().shows("ext:pdf;docx"));
    assert!(app.screen().shows("size:>10mb"));
    assert!(app.screen().shows("dm:today"));
    assert!(app.screen().shows("regex:"));
    assert!(app.screen().shows("!exclude"));
    app.press("关闭")?;
    app.wait_for_gone("goz 搜索语法速查", Duration::from_secs(2))?;

    // Switch themes cleanly
    app.press("label:深色模式")?;
    assert!(app.screen().shows("Ramen"));
    app.press("label:浅色模式")?;
    assert!(app.screen().shows("Ramen"));

    Ok(())
}

#[test]
fn offline_onboarding_shows_not_installed_and_stopped_actions() -> Result<(), String> {
    let mut not_installed = start_desktop::<OnboardingNotInstalledApp>(1040.0, 680.0)?;
    not_installed.wait_for("安装并启用全盘高速索引服务")?;
    assert!(not_installed
        .screen()
        .shows("一键安装并启动服务 (goz v0.7.2)"));
    assert!(not_installed.screen().shows("重新检测"));
    assert!(not_installed.screen().shows("打开服务设置…"));

    let mut stopped = start_desktop::<OnboardingStoppedApp>(1040.0, 680.0)?;
    stopped.wait_for("索引服务当前已停止")?;
    assert!(stopped.screen().shows("启动服务"));
    assert!(stopped.screen().shows("重新检测"));

    Ok(())
}

#[test]
fn seeded_search_filter_sort_mismatch_selection_and_context_menu() -> Result<(), String> {
    let mut app = start_desktop::<SeededWorkspaceApp>(1040.0, 680.0)?;
    app.wait_for("main.rs")?;

    // Version mismatch banner + status bar indicators
    assert!(app.screen().shows("升级到 goz v0.7.2"));
    assert!(app.screen().shows("索引构建中（结果可能不完整）"));
    assert!(app.screen().shows("正在补充大小与时间…"));
    assert!(app.screen().shows("6 项"));
    assert!(app.screen().shows("Alt+Space"));

    // Filter chips: Folders -> Code -> All
    app.press("id:category-filters >> 文件夹")?;
    app.wait_for("1 项")?;
    assert!(!app.screen().shows("main.rs"));

    app.press("id:category-filters >> 代码")?;
    app.wait_for("3 项")?;
    assert!(app.screen().shows("main.rs"));
    assert!(app.screen().shows("lib.rs"));
    assert!(app.screen().shows("UpperCaseFile.RS"));
    assert!(!app.screen().shows("README.md"));

    app.press("id:category-filters >> 全部")?;
    app.wait_for("6 项")?;

    // Search query + Aa match-case toggle
    app.type_text("label:搜索全盘文件", "uppercase")?;
    app.wait_for("1 项")?;
    assert!(app.screen().shows("UpperCaseFile.RS"));

    app.press("label:区分大小写")?;
    app.wait_for("没有匹配的文件或目录")?;
    assert!(app.screen().shows("0 项"));

    app.press("label:区分大小写")?;
    app.wait_for("UpperCaseFile.RS")?;

    app.press("label:清空搜索")?;
    app.wait_for("6 项")?;

    // Sortable headers keep result count intact and toggle cleanly
    app.press("按大小排序")?;
    app.press("按名称排序")?;
    assert!(app.screen().shows("6 项"));

    // Select a row directly and copy full path via Mod+C (verifies ClipboardWrite toast)
    app.press(r"label:C:\repo\src\main.rs")?;
    app.press_key("mod+c")?;
    assert_eq!(app.screen().clipboard(), Some(r"C:\repo\src\main.rs"));
    app.wait_for(r"已复制路径：C:\repo\src\main.rs")?;

    // Keyboard down navigation advances selection to the next sorted row
    app.press_key("down")?;
    app.press_key("mod+c")?;
    assert_eq!(app.screen().clipboard(), Some(r"C:\repo\docs\README.md"));

    // Right-click context menu: verify actions, Copy Name, and Scope Directory
    app.right_click(r"label:C:\repo\src\main.rs")?;
    let menu = app.menu().ok_or("expected row context menu")?;
    let labels: Vec<&str> = menu.iter().map(|entry| entry.label.as_str()).collect();
    for expected in [
        "打开",
        "在资源管理器中显示",
        "复制完整路径",
        "复制文件名",
        "复制所在目录",
        "仅在此目录搜索",
    ] {
        assert!(
            labels.contains(&expected),
            "missing context menu item {expected:?} in {labels:?}"
        );
    }

    app.choose_menu_item("复制文件名")?;
    assert_eq!(app.screen().clipboard(), Some("main.rs"));

    app.right_click(r"label:C:\repo\src\main.rs")?;
    app.choose_menu_item("仅在此目录搜索")?;
    app.wait_for(r"目录: C:\repo\src")?;
    app.wait_for("3 项")?;
    assert!(!app.screen().shows("README.md"));

    app.press("label:清除目录范围")?;
    app.wait_for_gone(r"目录: C:\repo\src", Duration::from_secs(2))?;
    app.wait_for("6 项")?;

    // Status bar clickable hotkey badge opens Settings with connected daemon telemetry + uninstall confirm
    app.press("label:配置全局快捷键")?;
    app.wait_for("设置与服务")?;
    assert!(app.screen().shows("进程内存占用"));
    assert!(app.screen().shows("工作集 24.0 MB · 私有提交 16.0 MB"));
    app.press("卸载服务…")?;
    app.wait_for("确认卸载 goz 索引服务")?;
    app.press("取消")?;
    app.wait_for_gone("确认卸载 goz 索引服务", Duration::from_secs(2))?;
    app.press("关闭")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;

    Ok(())
}

#[test]
fn virtual_list_scrolls_and_recycles_many_results() -> Result<(), String> {
    let mut app = start_desktop::<LargeResultsApp>(1040.0, 680.0)?;
    app.wait_for("120 项")?;
    app.wait_for("item_000.txt")?;

    app.scroll("id:results-list", Points(4500.0))?;
    app.wait_for("item_119.txt")?;

    Ok(())
}

#[component]
fn LongVolumePathApp() -> impl IntoElement {
    let mut status = sample_status(false, false);
    status.volumes.push(VolumeStatus {
        guid: r"\\?\Volume{99c34014-e422-4361-8f7a-5e02e6a4d391}\".to_owned(),
        mounts: Vec::new(),
        phase: VolumePhase::Live,
        entries: 39,
        generation: 1,
        metadata_pending: false,
        journal_max_bytes: None,
        has_orphans: false,
        has_parent_cycle: false,
        names_waiting: 0,
        placeholders_created: 0,
        delete_of_unknown: 0,
        stale_slots: 0,
        link_reconciles_dropped: 0,
        memory: None,
        columns: Vec::new(),
    });
    store::seed_results_for_test(sample_items(), status, false, false, false);
    seeded_shell_wrapper()
}

#[test]
fn settings_volume_long_path_truncates_without_clipping_stats_and_hovers() -> Result<(), String> {
    let mut app = start_desktop::<LongVolumePathApp>(1040.0, 680.0)?;
    app.wait_for("main.rs")?;

    app.press("label:设置与快捷键")?;
    app.wait_for("设置与服务")?;

    let long_guid = r"\\?\Volume{99c34014-e422-4361-8f7a-5e02e6a4d391}\";
    assert!(app.screen().shows(long_guid));
    assert!(app.screen().shows("39 项"));

    let layout = app.screen().layout_nodes();
    let guid_id = app.screen().id(long_guid)?;
    let stats_id = app.screen().id("39 项")?;
    let bounds_of = |id| {
        layout
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.bounds)
            .ok_or_else(|| format!("missing layout bounds for {id:?}"))
    };
    let guid_bounds = bounds_of(guid_id)?;
    let stats_bounds = bounds_of(stats_id)?;

    // Long volume path must be constrained (<= 200pt) so it never pushes stats off-screen.
    assert!(
        guid_bounds.size.width.0 <= 200.5,
        "expected volume path width <= 200pt, got {}",
        guid_bounds.size.width.0
    );
    assert!(
        guid_bounds.origin.x.0 + guid_bounds.size.width.0 < stats_bounds.origin.x.0,
        "expected volume path right edge ({}) < stats left edge ({})",
        guid_bounds.origin.x.0 + guid_bounds.size.width.0,
        stats_bounds.origin.x.0
    );
    assert!(
        stats_bounds.size.width.0 > 0.0,
        "expected stats text to have positive width"
    );

    // Font consistency: volume path and target service version use the default UI font (not monospace).
    assert!(
        app.screen().span_style(long_guid)?.font_family.is_none(),
        "expected volume path to use default UI font"
    );
    for idx in 0..3 {
        assert!(
            app.screen()
                .span_style(&format!("gozd v0.7.2 >> nth={idx}"))?
                .font_family
                .is_none(),
            "expected gozd v0.7.2 span #{idx} to use default UI font"
        );
    }

    // Hovering over the truncated volume path should succeed cleanly.
    app.hover(long_guid)?;

    app.press("关闭")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;

    // Unified title-bar autostart switch toggles cleanly in test mode without touching the live registry.
    assert_eq!(
        app.screen().accessibility_state("label:开机自启")?.checked,
        Some(Checked::False)
    );
    app.press("label:开机自启")?;
    assert_eq!(
        app.screen().accessibility_state("label:开机自启")?.checked,
        Some(Checked::True)
    );
    app.press("label:开机自启")?;
    assert_eq!(
        app.screen().accessibility_state("label:开机自启")?.checked,
        Some(Checked::False)
    );

    Ok(())
}

fn find_tray_autostart_action(
    batch: &nsh_core::MountBatch,
) -> Option<(u32, Option<bool>)> {
    use nsh_core::desktop::{DesktopCommand, MenuItem as DesktopMenuItem};
    use nsh_core::{Command, MountItem, ROOT_ID};

    batch.items.iter().rev().find_map(|item| match item {
        MountItem::Command {
            id: ROOT_ID,
            command: Command::Desktop(cmd),
        } => match cmd.as_ref() {
            DesktopCommand::SetTray(Some(tray)) => tray.menu.iter().find_map(|entry| match entry {
                DesktopMenuItem::Action(action) if action.label == "开机自启" => {
                    Some((action.id, action.checked))
                }
                _ => None,
            }),
            _ => None,
        },
        _ => None,
    })
}

#[component]
fn TrayStatusChurnApp() -> impl IntoElement {
    store::seed_results_for_test(
        sample_items(),
        sample_status(false, false),
        true,
        false,
        false,
    );
    bento::shell::desktop_window("Ramen", 820.0, 540.0, 48.0, || {
        let tick = signal(0_u64);
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
            .child(view().test_id("trigger-status-churn").on_press(move || {
                let n = tick.get_untracked() + 1;
                tick.set(n);
                let mut next = sample_status(false, false);
                next.volumes[0].entries += n * 17;
                next.volumes[0].generation += n;
                next.process_working_set += n * 4096;
                next.process_private_bytes += n * 2048;
                store::update_daemon_status_for_test(next);
            }))
    })
}

#[test]
fn tray_menu_autostart_toggle_survives_daemon_status_updates() {
    use nsh_core::desktop::DesktopCommand;
    use nsh_core::element::{Environment, Root as CoreRoot};
    use nsh_core::{
        ApproxTextEngine, Command, Core, EventKind, EventPayload, MountItem, PayloadValue,
        PressEvent, ROOT_ID,
    };

    let mut env = Environment::default();
    env.os = Os::Windows;
    env.idiom = Idiom::Desktop;
    env.window = Size::new(Points(1040.0), Points(680.0));

    let mut core = Core::new(ApproxTextEngine, Size::new(Points(1040.0), Points(680.0)));
    core.set_components(nsh_base::registry());
    core.set_environment(env);

    core.mount_root(&CoreRoot::of::<TrayStatusChurnApp>());
    let initial = core.commit().unwrap();
    let (initial_id, initial_checked) =
        find_tray_autostart_action(&initial).expect("expected initial tray autostart menu item");
    assert_ne!(initial_id, 0);
    assert_eq!(initial_checked, Some(false));

    let churn_driver_id = initial
        .items
        .iter()
        .find_map(|item| match item {
            MountItem::ViewProps { id, props }
                if props.test_id.as_deref() == Some("trigger-status-churn") =>
            {
                Some(*id)
            }
            _ => None,
        })
        .expect("expected trigger-status-churn driver node");

    // Simulate live background `StatusUpdated` ticks (entry count + generation + memory changed)
    // while the user's Windows tray right-click menu is open holding `initial_id`.
    for _ in 0..3 {
        let _ = core.component_event(
            churn_driver_id,
            EventKind::Press,
            &EventPayload::Press(PressEvent::default()),
        );
        let after_status_tick = core.commit().unwrap();
        let tray_replaced_on_status_tick = after_status_tick.items.iter().any(|item| {
            matches!(
                item,
                MountItem::Command {
                    id: ROOT_ID,
                    command: Command::Desktop(cmd),
                } if matches!(cmd.as_ref(), DesktopCommand::SetTray(_))
            )
        });
        assert!(
            !tray_replaced_on_status_tick,
            "DaemonStatus updates must not re-emit SetTray and invalidate open tray menu item IDs"
        );
    }

    // Click the snapshotted tray menu item ("开机自启") -> should enable autostart and check the item.
    assert!(core.component_event(
        ROOT_ID,
        EventKind::Menu,
        &EventPayload::Map(vec![("id", PayloadValue::Number(f64::from(initial_id)))]),
    ));
    let after_enable = core.commit().unwrap();
    let (enabled_id, enabled_checked) = find_tray_autostart_action(&after_enable)
        .expect("expected updated tray menu after enabling autostart");
    assert_eq!(enabled_checked, Some(true));

    // Simulate another background `StatusUpdated` tick before toggling back off.
    let _ = core.component_event(
        churn_driver_id,
        EventKind::Press,
        &EventPayload::Press(PressEvent::default()),
    );
    let _ = core.commit().unwrap();

    // Click the updated tray menu item again -> should disable autostart and uncheck the item.
    assert!(core.component_event(
        ROOT_ID,
        EventKind::Menu,
        &EventPayload::Map(vec![("id", PayloadValue::Number(f64::from(enabled_id)))]),
    ));
    let after_disable = core.commit().unwrap();
    let (_, disabled_checked) = find_tray_autostart_action(&after_disable)
        .expect("expected updated tray menu after disabling autostart");
    assert_eq!(disabled_checked, Some(false));
}

#[component]
fn SyntaxHelpSeededApp() -> impl IntoElement {
    const FT: i64 = 133_500_000_000_000_000;
    let mut items = sample_items();
    items.push(ResultItem {
        path: r"C:\repo\docs\report.pdf".to_owned(),
        size: Some(12_288),
        mtime_ft: Some(FT + 50_000_000),
        is_dir: false,
        ..Default::default()
    });
    items.push(ResultItem {
        path: r"C:\repo\docs\notes.docx".to_owned(),
        size: Some(6_144),
        mtime_ft: Some(FT + 60_000_000),
        is_dir: false,
        ..Default::default()
    });
    store::seed_results_for_test(items, sample_status(false, false), true, false, false);
    seeded_shell_wrapper()
}

#[test]
fn syntax_help_click_fills_input_triggers_seeded_search_and_focuses_end() -> Result<(), String> {
    let mut app = start_desktop::<SyntaxHelpSeededApp>(1040.0, 680.0)?;
    app.wait_for("8 项")?;

    // Clicking `*.rs` in syntax help must close the modal, fill the input, trigger search, and focus end.
    app.press("label:搜索语法")?;
    app.wait_for("goz 搜索语法速查")?;
    app.clear_commands();
    app.press("*.rs")?;
    app.wait_for_gone("goz 搜索语法速查", Duration::from_secs(2))?;
    assert_eq!(
        app.screen().input_text("label:搜索全盘文件")?,
        Some("*.rs")
    );
    app.wait_for("3 项")?;
    assert!(app.screen().shows("main.rs"));
    assert!(app.screen().shows("lib.rs"));
    assert!(app.screen().shows("UpperCaseFile.RS"));
    assert!(!app.screen().shows("report.pdf"));

    let search_input_id = app.screen().id("label:搜索全盘文件")?;
    let cmds = app.screen().commands();
    assert!(
        cmds.iter()
            .any(|(id, cmd)| *id == search_input_id && matches!(cmd, nsh_core::Command::Focus)),
        "expected clicking syntax help example to focus search input"
    );
    assert!(
        cmds.iter().any(|(id, cmd)| {
            *id == search_input_id
                && matches!(cmd, nsh_core::Command::SetSelection { start: 4, end: 4 })
        }),
        "expected caret selection at end of '*.rs' (4, 4)"
    );

    // Clicking `ext:pdf;docx` updates input and filters to PDF/DOCX rows.
    app.press("label:搜索语法")?;
    app.wait_for("goz 搜索语法速查")?;
    app.press("text:ext:pdf;docx")?;
    app.wait_for_gone("goz 搜索语法速查", Duration::from_secs(2))?;
    assert_eq!(
        app.screen().input_text("label:搜索全盘文件")?,
        Some("ext:pdf;docx")
    );
    app.wait_for("2 项")?;
    assert!(app.screen().shows("report.pdf"));
    assert!(app.screen().shows("notes.docx"));
    assert!(!app.screen().shows("main.rs"));

    // Clicking `folder:` updates input and filters to folder entries.
    app.press("label:搜索语法")?;
    app.wait_for("goz 搜索语法速查")?;
    app.press("text:folder:")?;
    app.wait_for_gone("goz 搜索语法速查", Duration::from_secs(2))?;
    assert_eq!(
        app.screen().input_text("label:搜索全盘文件")?,
        Some("folder:")
    );
    app.wait_for("1 项")?;
    assert!(!app.screen().shows("report.pdf"));

    Ok(())
}

#[component]
fn LiveSyntaxDispatchApp() -> impl IntoElement {
    store::seed_connected_live_engine_for_test();
    bento::shell::desktop_window("Ramen", 820.0, 540.0, 48.0, || {
        let transient_open = signal(false);
        view()
            .flex_1()
            .relative()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
            .child(
                view()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text(move || format!("__search_gen={}", store::search_generation_for_test()))
                            .text_xs(),
                    )
                    .child(
                        view()
                            .test_id("open-transient-query-modal")
                            .size(px(24.0))
                            .on_press(move || transient_open.set(true)),
                    )
                    .child(when(
                        move || transient_open.get(),
                        move || {
                            view()
                                .test_id("trigger-debounced-and-close")
                                .size(px(24.0))
                                .on_press(move || {
                                    store::set_query("from-closing-modal");
                                    transient_open.set(false);
                                })
                        },
                    )),
            )
    })
}

#[test]
fn syntax_help_click_and_closing_modal_debounce_dispatch_live_search_engine() -> Result<(), String> {
    let mut app = start_desktop::<LiveSyntaxDispatchApp>(1040.0, 680.0)?;
    app.wait_for("__search_gen=0")?;

    app.press("label:搜索语法")?;
    app.wait_for("goz 搜索语法速查")?;
    app.press("*.rs")?;
    app.wait_for_gone("goz 搜索语法速查", Duration::from_secs(2))?;
    assert_eq!(
        app.screen().input_text("label:搜索全盘文件")?,
        Some("*.rs")
    );
    app.wait_for("__search_gen=1")?;

    // Even when `store::set_query` (35ms debounce) is called from inside a `when(...)` owner
    // that closes immediately, the debounce timer must NOT be cancelled.
    app.press("id:open-transient-query-modal")?;
    app.wait_for("id:trigger-debounced-and-close")?;
    app.press("id:trigger-debounced-and-close")?;
    app.wait_for_gone("id:trigger-debounced-and-close", Duration::from_secs(2))?;
    app.wait_for("__search_gen=2")?;
    assert_eq!(
        app.screen().input_text("label:搜索全盘文件")?,
        Some("from-closing-modal")
    );

    Ok(())
}

fn setup_ramen_core(
    storage: std::sync::Arc<bento::testing::MemoryStorage>,
) -> nsh_core::Core<nsh_core::ApproxTextEngine> {
    use nsh_core::element::Environment;
    use nsh_core::{ApproxTextEngine, Core};

    let mut env = Environment::default();
    env.os = Os::Windows;
    env.idiom = Idiom::Desktop;
    env.window = Size::new(Points(1040.0), Points(680.0));

    let mut core = Core::new(ApproxTextEngine, Size::new(Points(1040.0), Points(680.0)));
    core.set_components(nsh_base::registry());
    if let Some(tokens) = core.theme_tokens().of(include_str!("../theme.json")) {
        core.set_tokens(tokens);
    }
    core.set_storage(Some(storage));
    core.set_environment(env);
    core
}

fn ramen_shell_window(silent: bool) -> nsh_core::element::desktop::Window {
    store::seed_connected_live_engine_for_test();
    bento::shell::set_silent_launch_for_test(silent);
    bento::shell::desktop_window("Ramen", 820.0, 540.0, 48.0, || {
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
    })
}

#[component]
fn SilentStartupRamenApp() -> impl IntoElement {
    ramen_shell_window(true)
}

#[component]
fn NormalStartupRamenApp() -> impl IntoElement {
    ramen_shell_window(false)
}

fn find_main_window_id(batch: &nsh_core::MountBatch) -> nsh_core::NodeId {
    use nsh_core::desktop::DesktopCommand;
    use nsh_core::{Command, MountItem};

    batch
        .items
        .iter()
        .find_map(|item| match item {
            MountItem::Command {
                id,
                command: Command::Desktop(cmd),
            } => match cmd.as_ref() {
                DesktopCommand::OpenWindow(open) if open.options.id == "main" => Some(*id),
                _ => None,
            },
            _ => None,
        })
        .expect("expected OpenWindow for `main`")
}

fn collect_window_requests(
    batch: &nsh_core::MountBatch,
    win_id: nsh_core::NodeId,
) -> Vec<nsh_core::desktop::WindowRequest> {
    use nsh_core::desktop::DesktopCommand;
    use nsh_core::{Command, MountItem};

    batch
        .items
        .iter()
        .filter_map(|item| match item {
            MountItem::Command {
                id,
                command: Command::Desktop(cmd),
            } if *id == win_id => match cmd.as_ref() {
                DesktopCommand::Request(req) => Some(req.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn has_tray_install(batch: &nsh_core::MountBatch) -> bool {
    use nsh_core::desktop::DesktopCommand;
    use nsh_core::{Command, MountItem, ROOT_ID};

    batch.items.iter().any(|item| {
        matches!(
            item,
            MountItem::Command {
                id: ROOT_ID,
                command: Command::Desktop(cmd),
            } if matches!(cmd.as_ref(), DesktopCommand::SetTray(Some(_)))
        )
    })
}

#[test]
fn silent_autostart_starts_hidden_in_tray_preserves_placement_and_reopen_focuses_search() {
    use bento::autostart::{has_silent_launch_arg, AUTOSTART_SILENT_ARG};
    use bento::shell::DEFAULT_WINDOW_PLACEMENT_KEY;
    use nsh_core::desktop::{WindowEvent, WindowMode, WindowPlacement, WindowRequest, WindowState};
    use nsh_core::element::Root as CoreRoot;
    use nsh_core::{Bounds, Command, EventKind, EventPayload, MountItem, Point};

    assert!(has_silent_launch_arg(["ramen.exe", AUTOSTART_SILENT_ARG]));
    assert!(!has_silent_launch_arg(["ramen.exe"]));

    let saved = WindowPlacement::new(
        WindowMode::Normal,
        Bounds::new(Point::new(px(140.0), px(90.0)), Size::new(px(1080.0), px(700.0))),
    );
    let saved_json = serde_json::to_string(&saved).unwrap();
    let storage =
        bento::testing::MemoryStorage::seeded([(DEFAULT_WINDOW_PLACEMENT_KEY, saved_json.clone())]);

    let mut core = setup_ramen_core(storage.clone());
    core.mount_root(&CoreRoot::of::<SilentStartupRamenApp>());
    let initial = core.commit().unwrap();
    let win_id = find_main_window_id(&initial);
    let initial_reqs = collect_window_requests(&initial, win_id);

    assert!(
        initial_reqs.contains(&WindowRequest::Hide),
        "expected silent launch to hide main window on mount, got {initial_reqs:?}"
    );
    assert!(
        initial_reqs.contains(&WindowRequest::SetPlacement(saved)),
        "expected saved placement to still be restored before showing, got {initial_reqs:?}"
    );
    assert!(
        has_tray_install(&initial),
        "expected system tray icon & menu to install during silent launch"
    );

    // Hidden window state reported by the OS must not overwrite saved placement.
    let hidden_state_placement = WindowPlacement::new(
        WindowMode::Normal,
        Bounds::new(Point::new(px(0.0), px(0.0)), Size::new(px(820.0), px(540.0))),
    );
    let mut hidden_state = WindowState::new(hidden_state_placement.bounds, hidden_state_placement);
    hidden_state.visible = false;
    hidden_state.minimized = false;
    hidden_state.focused = false;
    let _ = core.component_event(
        win_id,
        EventKind::Window,
        &EventPayload::Window(Box::new(WindowEvent::State(Box::new(hidden_state)))),
    );
    let _ = core.commit();
    assert_eq!(
        storage.get(DEFAULT_WINDOW_PLACEMENT_KEY).as_deref(),
        Some(saved_json.as_str())
    );

    // singleInstance relaunch restores, shows, focuses the window AND focuses the search input.
    core.reopened();
    let reopen_batch = core.commit().unwrap();
    assert_eq!(
        collect_window_requests(&reopen_batch, win_id),
        vec![
            WindowRequest::Restore,
            WindowRequest::Show,
            WindowRequest::Focus,
        ]
    );
    assert!(
        reopen_batch.items.iter().any(|item| matches!(
            item,
            MountItem::Command {
                command: Command::Focus,
                ..
            }
        )),
        "expected reopen to focus the search input"
    );
}

#[test]
fn normal_launch_does_not_hide_main_window() {
    use nsh_core::desktop::WindowRequest;
    use nsh_core::element::Root as CoreRoot;

    let storage = bento::testing::MemoryStorage::new();
    let mut core = setup_ramen_core(storage);
    core.mount_root(&CoreRoot::of::<NormalStartupRamenApp>());
    let initial = core.commit().unwrap();
    let win_id = find_main_window_id(&initial);
    let initial_reqs = collect_window_requests(&initial, win_id);

    assert!(
        !initial_reqs.contains(&WindowRequest::Hide),
        "normal launch must not hide the main window, got {initial_reqs:?}"
    );
    assert!(
        has_tray_install(&initial),
        "normal launch must still install the system tray"
    );
}

#[test]
fn escape_dismisses_nested_confirm_before_settings_and_supports_reduce_motion() -> Result<(), String>
{
    let mut cfg = EngineConfig::new(Root::of::<SeededWorkspaceApp>());
    cfg.viewport = Size::new(Points(1040.0), Points(680.0));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    cfg.environment.reduce_motion = true;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("main.rs")?;

    // Verify filter chip & modal lifecycle under reduce_motion = true
    app.press("id:category-filters >> 代码")?;
    app.wait_for("3 项")?;
    app.press("id:category-filters >> 代码")?; // toggle active non-All chip back to All
    app.wait_for("6 项")?;

    // Open Settings -> open Confirm Uninstall -> Escape dismisses Confirm Uninstall first
    app.press_key("mod+,")?;
    app.wait_for("设置与服务")?;
    app.press("卸载服务…")?;
    app.wait_for("确认卸载 goz 索引服务")?;
    app.press_key("escape")?;
    app.wait_for_gone("确认卸载 goz 索引服务", Duration::from_secs(2))?;
    assert!(app.screen().shows("设置与服务"));

    // Second Escape closes Settings dialog
    app.press_key("escape")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;

    Ok(())
}

#[component]
fn LargeBulkDatasetApp() -> impl IntoElement {
    let items: Vec<ResultItem> = (0..1000)
        .map(|i| {
            let ext = if i % 2 == 0 { "rs" } else { "txt" };
            let prefix = if i % 2 == 0 { "alpha" } else { "beta" };
            ResultItem {
                path: format!(r"C:\bulk\{prefix}_{i:04}.{ext}"),
                size: Some((i as u64 + 1) * 512),
                mtime_ft: Some(133_500_000_000_000_000 + (i as i64) * 10_000_000),
                is_dir: false,
                ..Default::default()
            }
        })
        .collect();
    store::seed_results_for_test(items, sample_status(false, false), true, false, false);
    seeded_shell_wrapper()
}

#[test]
fn large_dataset_fast_typing_sort_keyboard_jump_and_copy() -> Result<(), String> {
    let mut app = start_desktop::<LargeBulkDatasetApp>(1040.0, 680.0)?;
    app.wait_for("1,000 项")?;
    app.wait_for("alpha_0000.rs")?;

    // Rapid typing narrows 1,000 items to 500 `alpha_*.rs` rows without stale entries.
    app.type_text("label:搜索全盘文件", "alpha")?;
    app.wait_for("500 项")?;
    assert!(!app.screen().shows("beta_0001.txt"));

    // Toggle Size sort (descending first: largest `alpha_0998.rs` at top, then ascending).
    app.press("按大小排序")?;
    app.wait_for("alpha_0998.rs")?;
    app.press("按大小排序")?;
    app.wait_for("alpha_0000.rs")?;

    // Select first row (moves focus off text input), jump to end via `End`, and copy via `Mod+C`.
    app.press(r"label:C:\bulk\alpha_0000.rs")?;
    app.press_key("end")?;
    app.wait_for("alpha_0998.rs")?;
    app.press_key("mod+c")?;
    assert_eq!(app.screen().clipboard(), Some(r"C:\bulk\alpha_0998.rs"));
    app.wait_for(r"已复制路径：C:\bulk\alpha_0998.rs")?;

    // Jump back to top via `Home` and copy first row.
    app.press_key("home")?;
    app.wait_for("alpha_0000.rs")?;
    app.press_key("mod+c")?;
    assert_eq!(app.screen().clipboard(), Some(r"C:\bulk\alpha_0000.rs"));

    Ok(())
}

#[test]
fn desktop_keymap_shortcuts_ime_modal_isolation_rebind_conflict_and_reset() -> Result<(), String> {
    let mut app = start_desktop::<SeededWorkspaceApp>(1040.0, 680.0)?;
    app.wait_for("main.rs")?;

    // Click a row to move focus off input, then use `Mod+F` (`search.focus`) to focus & select input.
    app.press(r"label:C:\repo\src\main.rs")?;
    app.clear_commands();
    app.press_key("mod+f")?;
    let search_id = app.screen().id("label:搜索全盘文件")?;
    assert!(
        app.screen()
            .commands()
            .iter()
            .any(|(id, cmd)| *id == search_id && matches!(cmd, nsh_core::Command::Focus)),
        "expected Mod+F to focus search input"
    );

    // IME composition protection (`When::Auto`): compose + typing must not be hijacked.
    app.compose("label:搜索全盘文件", "项目")?;
    app.type_text("label:搜索全盘文件", "*.rs")?;
    assert_eq!(
        app.screen().input_text("label:搜索全盘文件")?,
        Some("*.rs")
    );
    app.wait_for("3 项")?;
    app.press("label:清空搜索")?;
    app.wait_for("6 项")?;

    // `Alt+Enter` (`window.fullscreen`, non-F11) emits FullScreen request without panicking.
    app.press(r"label:C:\repo\src\main.rs")?;
    app.clear_commands();
    app.press_key("alt+enter")?;
    assert!(
        app.screen().commands().iter().any(|(_, cmd)| matches!(
            cmd,
            nsh_core::Command::Desktop(d)
                if matches!(
                    d.as_ref(),
                    nsh_core::desktop::DesktopCommand::Request(
                        nsh_core::desktop::WindowRequest::SetMode(
                            nsh_core::desktop::WindowMode::FullScreen
                        )
                    )
                )
        )),
        "expected Alt+Enter to request WindowMode::FullScreen"
    );

    // `Mod+R` (`app.refresh`) and `Mod+/` (`search.syntax_help`) work on main workspace.
    app.press_key("mod+r")?;
    assert!(app.screen().shows("6 项"));
    app.press_key("mod+/")?;
    app.wait_for("goz 搜索语法速查")?;
    app.press_key("escape")?;
    app.wait_for_gone("goz 搜索语法速查", Duration::from_secs(2))?;

    // Scope to `C:\repo\src`, then open Settings (`mod+,`) and verify modal isolates `Alt+Left`.
    app.right_click(r"label:C:\repo\src\main.rs")?;
    app.choose_menu_item("仅在此目录搜索")?;
    app.wait_for(r"目录: C:\repo\src")?;
    app.wait_for("3 项")?;

    app.press_key("mod+,")?;
    app.wait_for("设置与服务")?;
    app.wait_for("应用内快捷键 (Keymap)")?;
    app.press_key("alt+left")?;
    assert!(app.screen().shows("设置与服务"));
    assert!(app.screen().shows(r"目录: C:\repo\src"));

    // Start recording `search.focus`, press Escape -> cancels recording without closing Settings.
    app.press("id:keymap-row-search.focus >> 改绑")?;
    app.wait_for("label:输入 聚焦搜索框 快捷键")?;
    app.press_key("escape")?;
    app.wait_for_gone("label:输入 聚焦搜索框 快捷键", Duration::from_secs(2))?;
    assert!(app.screen().shows("设置与服务"));

    // Rebind validation: reject reserved `F11`, report conflict on `ctrl+,`, then succeed with `ctrl+shift+k`.
    app.press("id:keymap-row-search.focus >> 改绑")?;
    app.clear("label:输入 聚焦搜索框 快捷键")?;
    app.type_text("label:输入 聚焦搜索框 快捷键", "f11")?;
    app.press("id:keymap-row-search.focus >> 应用")?;
    app.wait_for("无效或系统保留快捷键：reserved OS shortcut `f11` (it toggles full screen)")?;

    app.clear("label:输入 聚焦搜索框 快捷键")?;
    app.type_text("label:输入 聚焦搜索框 快捷键", "ctrl+,")?;
    app.press("id:keymap-row-search.focus >> 应用")?;
    app.wait_for("替换冲突")?;

    app.clear("label:输入 聚焦搜索框 快捷键")?;
    app.type_text("label:输入 聚焦搜索框 快捷键", "ctrl+shift+k")?;
    app.press("id:keymap-row-search.focus >> 应用")?;
    app.wait_for_gone("label:输入 聚焦搜索框 快捷键", Duration::from_secs(2))?;
    assert!(app.screen().shows("Ctrl+Shift+K"));

    // Close Settings, verify rebound `ctrl+shift+k` focuses search & `alt+left` clears scope.
    app.press("关闭")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;
    app.press(r"label:C:\repo\src\main.rs")?;
    app.clear_commands();
    app.press_key("ctrl+shift+k")?;
    assert!(
        app.screen()
            .commands()
            .iter()
            .any(|(id, cmd)| *id == search_id && matches!(cmd, nsh_core::Command::Focus)),
        "expected rebound Ctrl+Shift+K to focus search input"
    );

    // Move focus off input and press `alt+left` (`navigation.back`) to clear active scope.
    app.press(r"label:C:\repo\src\main.rs")?;
    app.press_key("alt+left")?;
    app.wait_for_gone(r"目录: C:\repo\src", Duration::from_secs(2))?;
    app.wait_for("6 项")?;

    // Reset all keymap bindings back to defaults.
    app.press_key("mod+,")?;
    app.wait_for("设置与服务")?;
    app.press("恢复全部默认")?;
    app.wait_for("Ctrl+F")?;
    app.press("关闭")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;

    Ok(())
}

#[component]
fn RuntimeMotionThemeLongCopyApp() -> impl IntoElement {
    let mut items = sample_items();
    items.push(ResultItem {
        path: r"C:\very\deeply\nested\workspace\directory\structure\for\overflow\verification\ultra_long_configuration_manifest_filename_for_ramen_m4_audit.json".to_owned(),
        size: Some(9_876_543),
        mtime_ft: Some(133_500_000_000_000_000),
        is_dir: false,
        ..Default::default()
    });
    store::seed_results_for_test(items, sample_status(false, false), true, false, false);
    bento::shell::desktop_window("Ramen", 820.0, 540.0, 48.0, || {
        view()
            .flex_1()
            .relative()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
            .child(
                view()
                    .test_id("toggle-runtime-reduced")
                    .size(px(20.0))
                    .on_press(|| {
                        let next = !bento::motion::simulated_reduce_motion();
                        bento::motion::set_simulated_reduce_motion(next);
                    }),
            )
    })
}

#[test]
fn runtime_reduce_motion_toggle_theme_and_long_copy_stress() -> Result<(), String> {
    let mut app = start_desktop::<RuntimeMotionThemeLongCopyApp>(1040.0, 680.0)?;
    app.wait_for("ultra_long_configuration_manifest_filename_for_ramen_m4_audit.json")?;
    assert!(app.screen().shows("7 项"));

    // Toggle reduce_motion ON at runtime and exercise overlays + theme + filter chips.
    app.press("id:toggle-runtime-reduced")?;
    app.press("label:深色模式")?;
    app.press_key("mod+,")?;
    app.wait_for("设置与服务")?;
    app.press("关闭")?;
    app.wait_for_gone("设置与服务", Duration::from_secs(2))?;

    app.press("id:category-filters >> 文档")?;
    app.wait_for("1 项")?;
    app.press("id:category-filters >> 全部")?;
    app.wait_for("7 项")?;

    // Toggle reduce_motion back OFF and restore Light mode.
    app.press("id:toggle-runtime-reduced")?;
    app.press("label:浅色模式")?;
    assert!(app.screen().shows("7 项"));

    Ok(())
}

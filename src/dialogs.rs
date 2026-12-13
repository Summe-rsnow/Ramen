//! Modal dialogs for Ramen:
//! - `settings_dialog_overlay`: Global hotkey editor, desktop Keymap rebinding, close behavior,
//!   auto-refresh & `gozd v0.7.2` service management
//! - `syntax_help_overlay`: Interactive `goz` search syntax reference (`*.rs`, `folder:`, `ext:`,
//!   `size:>10mb`, `dm:today`, `regex:`, `!exclude`, `C:\path\`)
//! - `confirm_uninstall_overlay`: Destructive UAC confirmation before removing `goz` Windows service
//! - `about_dialog_overlay`: Shared `bento::updater::about_dialog`

use bento::keymap::{KeymapRebindError, KeymapScope};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::goz::{DaemonServiceState, VolumePhase, PINNED_GOZ_VERSION};
use crate::store::{self, DaemonUiState};
use crate::ui::{
    action, action_busy, action_disabled, action_sm, border_color, card, close_behavior_selector,
    confirm_dialog, divider, format_bytes, format_count, hint_tooltip, hotkey_badge, hotkey_editor,
    icons, meta_row, modal_dialog, mono_font, radius_tier, section_title_with_icon, setting_row,
    status_badge, surface_color, text_color_role, text_field_reactive, toggle_switch, BorderRole,
    ButtonKind, RadiusTier, SurfaceRole, TextRole, ValueTone,
};

/// Shared Bento About & GitHub Releases update checker dialog.
pub fn about_dialog_overlay() -> impl IntoElement {
    when(store::about_open, || {
        bento::updater::about_dialog(
            crate::APP_META,
            store::update_status,
            store::check_for_updates,
            || store::set_about_open(false),
        )
    })
}

/// Settings dialog hosting global hotkey configuration, desktop Keymap, window close behavior,
/// and `gozd v0.7.2` management.
pub fn settings_dialog_overlay() -> impl IntoElement {
    when(store::settings_open, settings_dialog_content)
}

fn settings_dialog_content() -> impl IntoElement {
    cleanup(|| store::set_keymap_recording(false));
    let close = || store::set_settings_open(false);

    modal_dialog(
        540.0,
        close,
        view()
            .gap_4()
            .child(
                view()
                    .gap_1()
                    .child(
                        text("设置与服务")
                            .role(AccessibilityRole::Header)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || text_color_role(TextRole::Primary)),
                    )
                    .child(
                        text(format!(
                            "配置全局召唤快捷键、应用内 Keymap、窗口托盘行为与 gozd v{PINNED_GOZ_VERSION} 全盘索引服务"
                        ))
                        .text_xs()
                        .text_color(move || text_color_role(TextRole::Secondary)),
                    ),
            )
            .child(
                scroll().max_h(px(400.0)).child(
                    view()
                        .gap_3()
                        .pr_1()
                        .child(settings_hotkey_section())
                        .child(settings_keymap_section())
                        .child(settings_window_section())
                        .child(settings_service_section()),
                ),
            )
            .child(
                view()
                    .flex_row()
                    .justify_end()
                    .child(action(ButtonKind::Secondary, "关闭", close)),
            ),
    )
}

fn settings_hotkey_section() -> impl IntoElement {
    card()
        .p_4()
        .gap_3()
        .child(section_title_with_icon(icons::KEYBOARD, "全局召唤快捷键"))
        .child(hotkey_editor(
            store::global_hotkey,
            store::hotkey_status,
            store::set_global_hotkey,
        ))
}

fn settings_keymap_section() -> impl IntoElement {
    let editing_action: Signal<Option<String>> = signal(None);
    let draft: Signal<String> = signal(String::new());
    let error_msg: Signal<Option<String>> = signal(None);
    let conflict_shortcut: Signal<Option<String>> = signal(None);
    let rebind_input_ref = element_ref();

    effect(move || {
        if !store::is_keymap_recording() && editing_action.get_untracked().is_some() {
            editing_action.set(None);
            error_msg.set(None);
            conflict_shortcut.set(None);
        }
    });

    let actions_meta: Vec<(String, String, &'static str)> = store::desktop_keymap().read(|reg| {
        reg.actions()
            .iter()
            .map(|a| {
                let scope_label = match &a.scope {
                    KeymapScope::Global => "全局",
                    KeymapScope::Page(_) => "搜索页",
                    KeymapScope::Modal => "弹窗",
                };
                (a.id.clone(), a.title_zh.clone(), scope_label)
            })
            .collect()
    });

    let apply_rebind = move || {
        let Some(action_id) = editing_action.get_untracked() else {
            return;
        };
        let raw = draft.get_untracked();
        match store::rebind_desktop_shortcut(&action_id, &raw) {
            Ok(()) => {
                editing_action.set(None);
                error_msg.set(None);
                conflict_shortcut.set(None);
                store::set_keymap_recording(false);
            }
            Err(KeymapRebindError::Conflict {
                existing_title_zh,
                normalized_shortcut,
                ..
            }) => {
                conflict_shortcut.set(Some(normalized_shortcut.clone()));
                error_msg.set(Some(format!(
                    "快捷键 {normalized_shortcut} 与「{existing_title_zh}」冲突，请更换或点击「替换冲突」"
                )));
            }
            Err(KeymapRebindError::Validation(err)) => {
                conflict_shortcut.set(None);
                error_msg.set(Some(format!("无效或系统保留快捷键：{err}")));
            }
            Err(err) => {
                conflict_shortcut.set(None);
                error_msg.set(Some(err.to_string()));
            }
        }
    };

    let replace_conflict = move || {
        let Some(action_id) = editing_action.get_untracked() else {
            return;
        };
        let Some(norm) = conflict_shortcut.get_untracked() else {
            return;
        };
        if store::replace_desktop_shortcut_conflicts(&action_id, &norm).is_ok() {
            editing_action.set(None);
            error_msg.set(None);
            conflict_shortcut.set(None);
            store::set_keymap_recording(false);
            store::notices().notify_info("已替换冲突的应用内快捷键");
        }
    };

    let cancel_edit = move || {
        editing_action.set(None);
        error_msg.set(None);
        conflict_shortcut.set(None);
        store::set_keymap_recording(false);
    };

    card()
        .p_4()
        .gap_2p5()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(section_title_with_icon(icons::KEY, "应用内快捷键 (Keymap)"))
                .child(action_sm(ButtonKind::Ghost, "恢复全部默认", move || {
                    cancel_edit();
                    store::reset_all_desktop_shortcuts();
                })),
        )
        .child(
            view()
                .gap_1p5()
                .children(actions_meta.into_iter().map(move |(action_id, title, scope_label)| {
                    let id_badge = action_id.clone();
                    let id_start = action_id.clone();
                    let id_reset = action_id.clone();
                    let id_is_editing = action_id.clone();
                    let id_is_editing_err = action_id.clone();
                    let title_for_a11y = title.clone();
                    let input_ref_focus = rebind_input_ref;

                    view()
                        .test_id(&format!("keymap-row-{action_id}"))
                        .px_3()
                        .py_2()
                        .gap_2()
                        .rounded(move || radius_tier(RadiusTier::Md))
                        .border_1()
                        .border_color(move || border_color(BorderRole::Subtle))
                        .bg(move || surface_color(SurfaceRole::Base))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            text(title)
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || text_color_role(TextRole::Primary)),
                                        )
                                        .child(
                                            text(scope_label)
                                                .text_xs()
                                                .text_color(move || {
                                                    text_color_role(TextRole::Secondary)
                                                }),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_shrink_0()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .child(hotkey_badge(move || {
                                            store::desktop_keymap_label(&id_badge)
                                                .unwrap_or_else(|| "未绑定".to_owned())
                                        }))
                                        .child(action_sm(ButtonKind::Secondary, "改绑", move || {
                                            let current_raw = store::desktop_keymap().read(|reg| {
                                                reg.effective_shortcut(&id_start)
                                                    .unwrap_or_default()
                                                    .to_owned()
                                            });
                                            editing_action.set(Some(id_start.clone()));
                                            draft.set(current_raw);
                                            error_msg.set(None);
                                            conflict_shortcut.set(None);
                                            store::set_keymap_recording(true);
                                            input_ref_focus.focus();
                                        }))
                                        .child(action_sm(ButtonKind::Ghost, "重置", move || {
                                            if editing_action.get_untracked().as_deref()
                                                == Some(id_reset.as_str())
                                            {
                                                cancel_edit();
                                            }
                                            let _ = store::reset_desktop_shortcut(&id_reset);
                                        })),
                                ),
                        )
                        .child(when(
                            move || editing_action.get().as_deref() == Some(id_is_editing.as_str()),
                            move || {
                                let title_label = title_for_a11y.clone();
                                let apply_submit = apply_rebind;
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        text_field_reactive(
                                            move || draft.get(),
                                            "输入组合键 (如 ctrl+shift+r)".to_owned(),
                                            format!("输入 {title_label} 快捷键"),
                                            move |val| {
                                                draft.set(val.to_owned());
                                                error_msg.set(None);
                                                conflict_shortcut.set(None);
                                            },
                                        )
                                        .element_ref(&rebind_input_ref)
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .font_family(mono_font)
                                        .on_key_down(move |ev: &KeyEvent| {
                                            if ev.key == "Escape" {
                                                cancel_edit();
                                            }
                                        })
                                        .on_submit(move |_: &str| apply_submit()),
                                    )
                                    .child(action_sm(ButtonKind::Primary, "应用", apply_rebind))
                                    .child(action_sm(ButtonKind::Ghost, "取消", cancel_edit))
                            },
                        ))
                        .child(when(
                            move || {
                                editing_action.get().as_deref() == Some(id_is_editing_err.as_str())
                                    && error_msg.get().is_some()
                            },
                            move || {
                                view()
                                    .px_2p5()
                                    .py_1p5()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .rounded(move || radius_tier(RadiusTier::Sm))
                                    .border_1()
                                    .border_color(move || ValueTone::Warn.color().opacity(0.45))
                                    .bg(move || ValueTone::Warn.surface_color())
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex_row()
                                            .items_center()
                                            .gap_1p5()
                                            .child(icons::svg_icon(
                                                icons::ALERT_TRIANGLE,
                                                13.0,
                                                move || ValueTone::Warn.foreground_color(),
                                            ))
                                            .child(
                                                text(move || error_msg.get().unwrap_or_default())
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_xs()
                                                    .text_color(move || {
                                                        ValueTone::Warn.foreground_color()
                                                    }),
                                            ),
                                    )
                                    .child(when(
                                        move || conflict_shortcut.get().is_some(),
                                        move || {
                                            action_sm(
                                                ButtonKind::Secondary,
                                                "替换冲突",
                                                replace_conflict,
                                            )
                                        },
                                    ))
                            },
                        ))
                })),
        )
}

fn settings_window_section() -> impl IntoElement {
    card()
        .p_4()
        .gap_3()
        .child(section_title_with_icon(icons::SETTINGS, "窗口与刷新行为"))
        .child(setting_row(
            "关闭行为",
            "点击关闭按钮时选择最小化到托盘或退出",
            close_behavior_selector(store::close_behavior, store::set_close_behavior),
        ))
        .child(divider())
        .child(setting_row(
            "文件变化时自动刷新搜索结果",
            "通过 goz Watch 事件在磁盘文件增删改后自动重查当前关键词",
            toggle_switch(
                store::auto_refresh,
                "文件变化时自动刷新",
                None,
                store::set_auto_refresh,
            ),
        ))
}

fn settings_service_section() -> impl IntoElement {
    let state_label = move || match store::daemon_state() {
        DaemonUiState::Connecting => "正在连接…".to_owned(),
        DaemonUiState::Connected {
            server,
            version_matches: true,
            ..
        } => format!("已连接 ({server})"),
        DaemonUiState::Connected {
            server,
            version_matches: false,
            ..
        } => format!("版本不一致 ({server})"),
        DaemonUiState::Offline(svc) => format!("未连接 · {}", svc.label()),
        DaemonUiState::Untrusted => "管道校验未通过".to_owned(),
        DaemonUiState::Error(_) => "连接异常".to_owned(),
    };

    let state_tone = move || match store::daemon_state() {
        DaemonUiState::Connecting => ValueTone::Info,
        DaemonUiState::Connected {
            version_matches: true,
            ..
        } => ValueTone::Ok,
        DaemonUiState::Connected {
            version_matches: false,
            ..
        }
        | DaemonUiState::Offline(_) => ValueTone::Warn,
        DaemonUiState::Untrusted | DaemonUiState::Error(_) => ValueTone::Bad,
    };

    let can_start_existing = move || {
        matches!(
            store::daemon_state(),
            DaemonUiState::Offline(
                DaemonServiceState::Stopped
                    | DaemonServiceState::Disabled
                    | DaemonServiceState::Paused
            )
        )
    };

    let can_uninstall = move || {
        !matches!(
            store::daemon_state(),
            DaemonUiState::Offline(
                DaemonServiceState::NotInstalled | DaemonServiceState::UnsupportedPlatform
            )
        )
    };

    card()
        .p_4()
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(section_title_with_icon(
                    icons::HARD_DRIVE,
                    "后台索引服务 (gozd v0.7.2)",
                ))
                .child(status_badge(state_label, state_tone)),
        )
        .child(
            view()
                .p_3()
                .gap_2()
                .rounded(move || radius_tier(RadiusTier::Md))
                .border_1()
                .border_color(move || border_color(BorderRole::Subtle))
                .bg(move || surface_color(SurfaceRole::Inset))
                .child(meta_row(
                    "目标服务版本",
                    text(format!("gozd v{PINNED_GOZ_VERSION}"))
                        .text_xs()
                        .tabular_nums()
                        .text_color(move || text_color_role(TextRole::Primary)),
                ))
                .child(when(
                    move || store::daemon_status().is_some(),
                    || {
                        let mem_text = move || {
                            store::daemon_status()
                                .map(|st| {
                                    format!(
                                        "工作集 {} · 私有提交 {}",
                                        format_bytes(st.process_working_set),
                                        format_bytes(st.process_private_bytes)
                                    )
                                })
                                .unwrap_or_default()
                        };
                        meta_row(
                            "进程内存占用",
                            text(mem_text)
                                .text_xs()
                                .tabular_nums()
                                .text_color(move || text_color_role(TextRole::Primary)),
                        )
                    },
                )),
        )
        .child(when(
            move || {
                store::daemon_status()
                    .is_some_and(|st| !st.volumes.is_empty())
            },
            volume_list_view,
        ))
        .child(when(store::service_action_busy, || {
            text(move || {
                store::service_action_label()
                    .unwrap_or_else(|| "正在执行服务管理命令…".to_owned())
            })
            .text_xs()
            .text_color(move || theme().primary)
        }))
        .child(when(
            move || store::service_action_error().is_some(),
            || {
                view()
                    .px_3()
                    .py_2()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .rounded(move || radius_tier(RadiusTier::Md))
                    .border_1()
                    .border_color(move || ValueTone::Bad.color().opacity(0.45))
                    .bg(move || ValueTone::Bad.surface_color())
                    .child(icons::svg_icon(icons::ALERT_CIRCLE, 13.0, move || {
                        ValueTone::Bad.foreground_color()
                    }))
                    .child(
                        text(move || store::service_action_error().unwrap_or_default())
                            .flex_1()
                            .min_w(px(0.0))
                            .text_xs()
                            .text_color(move || ValueTone::Bad.foreground_color()),
                    )
            },
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    when(
                        move || {
                            !matches!(
                                store::daemon_state(),
                                DaemonUiState::Offline(DaemonServiceState::UnsupportedPlatform)
                            )
                        },
                        || {
                            action_busy(
                                ButtonKind::Primary,
                                format!("安装 / 升级 goz v{PINNED_GOZ_VERSION}"),
                                store::service_action_busy,
                                store::install_or_upgrade_service_action,
                            )
                        },
                    )
                    .otherwise(|| {
                        action_disabled(
                            ButtonKind::Primary,
                            format!("安装 / 升级 goz v{PINNED_GOZ_VERSION}"),
                            || true,
                            store::install_or_upgrade_service_action,
                        )
                    }),
                )
                .child(when(can_start_existing, || {
                    action_busy(
                        ButtonKind::Secondary,
                        "启动服务",
                        store::service_action_busy,
                        store::start_service_action,
                    )
                }))
                .child(action_busy(
                    ButtonKind::Secondary,
                    "刷新状态",
                    store::service_action_busy,
                    store::reconnect_or_refresh,
                ))
                .child(when(can_uninstall, || {
                    action_busy(
                        ButtonKind::Destructive,
                        "卸载服务…",
                        store::service_action_busy,
                        || store::set_uninstall_confirm_open(true),
                    )
                })),
        )
}

fn volume_list_view() -> impl IntoElement {
    let volumes = computed(|| {
        store::daemon_status()
            .map(|st| st.volumes)
            .unwrap_or_default()
    });

    view().gap_1p5().child(
        dynamic(move || {
            let list = volumes.get();
            untracked(|| {
                view().gap_1p5().children(list.into_iter().map(|vol| {
                    let mounts = if vol.mounts.is_empty() {
                        vol.guid.clone()
                    } else {
                        vol.mounts.join(", ")
                    };
                    let phase_tone = match &vol.phase {
                        VolumePhase::Live | VolumePhase::Snapshot => ValueTone::Ok,
                        VolumePhase::Bootstrapping | VolumePhase::Rescanning => ValueTone::Warn,
                        VolumePhase::Offline | VolumePhase::Failed { .. } => ValueTone::Bad,
                    };
                    let phase_label = match &vol.phase {
                        VolumePhase::Live => "Live".to_owned(),
                        VolumePhase::Snapshot => "Snapshot".to_owned(),
                        VolumePhase::Bootstrapping => "Bootstrapping".to_owned(),
                        VolumePhase::Rescanning => "Rescanning".to_owned(),
                        VolumePhase::Offline => "Offline".to_owned(),
                        VolumePhase::Failed { .. } => "Failed".to_owned(),
                    };
                    let mem_bytes = vol.memory.as_ref().map(|m| {
                        m.entries.used
                            + m.arena_raw.used
                            + m.arena_folded.used
                            + m.frn_map.used
                            + m.name_tables.used
                            + m.dir_children.used
                    });
                    let detail = match mem_bytes {
                        Some(bytes) if bytes > 0 => format!(
                            "{} 项 · {}",
                            format_count(vol.entries),
                            format_bytes(bytes)
                        ),
                        _ => format!("{} 项", format_count(vol.entries)),
                    };

                    let full_path = mounts.clone();
                    view()
                        .px_3()
                        .py_2()
                        .rounded(move || radius_tier(RadiusTier::Md))
                        .border_1()
                        .border_color(move || border_color(BorderRole::Subtle))
                        .bg(move || surface_color(SurfaceRole::Base))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    view()
                                        .min_w(px(0.0))
                                        .flex_shrink(1.0)
                                        .max_w(px(200.0))
                                        .overflow_hidden()
                                        .tooltip(hint_tooltip(full_path))
                                        .child(
                                            text(mounts)
                                                .min_w(px(0.0))
                                                .flex_shrink(1.0)
                                                .truncate()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || {
                                                    text_color_role(TextRole::Primary)
                                                }),
                                        ),
                                )
                                .child(status_badge(phase_label, phase_tone)),
                        )
                        .child(
                            text(detail)
                                .flex_shrink_0()
                                .number_of_lines(1)
                                .text_xs()
                                .tabular_nums()
                                .text_color(move || text_color_role(TextRole::Secondary)),
                        )
                }))
            })
        }),
    )
}

/// Destructive confirmation dialog before uninstalling the `goz` Windows service.
pub fn confirm_uninstall_overlay() -> impl IntoElement {
    when(store::uninstall_confirm_open, || {
        confirm_dialog(
            420.0,
            true,
            "确认卸载 goz 索引服务",
            "卸载将停止并移除 Windows 系统服务 \"goz\" 及其安装目录中的 Program Files\\goz\\gozd.exe。卸载后将无法继续全盘毫秒搜索，需要时可随时重新安装。",
            None,
            "取消",
            "确认卸载",
            ButtonKind::Destructive,
            || store::set_uninstall_confirm_open(false),
            || {
                store::set_uninstall_confirm_open(false);
                store::uninstall_service_action();
            },
        )
    })
}

/// Search syntax quick-reference modal dialog with one-click example insertion.
pub fn syntax_help_overlay(search_input_ref: ElementRef) -> impl IntoElement {
    when(store::syntax_help_open, move || {
        let close = || store::set_syntax_help_open(false);
        let examples: [(&'static str, &'static str); 8] = [
            ("*.rs", "通配符匹配文件扩展名（如所有 Rust 源码）"),
            ("folder:", "仅搜索文件夹目录（等同点击「文件夹」筛选芯片）"),
            ("ext:pdf;docx", "同时匹配多个指定扩展名，分号分隔"),
            ("size:>10mb", "按文件体积筛选（支持 kb / mb / gb 与 > < = 范围）"),
            ("dm:today", "按修改日期筛选（today / yesterday / thisweek / 2026）"),
            ("regex:", "启用正则表达式匹配（如 regex:^cargo\\.(toml|lock)$）"),
            ("!exclude", "在关键词前加 ! 排除匹配项（如 report !draft）"),
            (r"C:\path\", "在搜索框中输入路径前缀限定或过滤目录"),
        ];

        modal_dialog(
            500.0,
            close,
            view()
                .gap_4()
                .child(
                    view()
                        .gap_1()
                        .child(
                            text("goz 搜索语法速查")
                                .role(AccessibilityRole::Header)
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || text_color_role(TextRole::Primary)),
                        )
                        .child(
                            text("支持空格逻辑与、引号精确短语以及 Everything 兼容过滤前缀；点击示例即可填入搜索框")
                                .text_xs()
                                .text_color(move || text_color_role(TextRole::Secondary)),
                        ),
                )
                .child(
                    view()
                        .gap_2()
                        .children(examples.into_iter().map(|(syntax, desc)| {
                            let sample = syntax.to_owned();
                            view()
                                .px_3()
                                .py_2()
                                .rounded(move || radius_tier(RadiusTier::Md))
                                .border_1()
                                .border_color(move || border_color(BorderRole::Subtle))
                                .bg(move || surface_color(SurfaceRole::Inset))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    text(desc)
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_xs()
                                        .text_color(move || text_color_role(TextRole::Primary)),
                                )
                                .child(action_sm(ButtonKind::Secondary, syntax, move || {
                                    let end = sample.encode_utf16().count() as u32;
                                    store::apply_syntax_example(sample.clone());
                                    search_input_ref.focus();
                                    search_input_ref.set_selection(end, end);
                                }))
                        })),
                )
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .child(action(ButtonKind::Primary, "关闭", close)),
                ),
        )
    })
}

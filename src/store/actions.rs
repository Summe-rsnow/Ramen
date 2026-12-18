//! Store actions: debounced `SearchEngine` dispatch, 32ms event polling,
//! UAC service management (`gozd` v0.7.2), file/clipboard launchers, and release checks.

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use bento::updater::trigger_update_check;
use nsh_core::prelude::*;

use super::daemon::{daemon_state_untracked, set_daemon_connection, set_daemon_status};
use super::prefs::notices;
use super::search::{apply_search_outcome, set_query_error};
use super::state::{
    SearchRow, current_engine, current_search_params, ensure_engine, is_daemon_probe_suppressed,
    is_service_busy, is_test_seeded, record_generation, set_service_busy, take_engine,
    update_status_sig,
};
use super::test_seed::refresh_seeded_results;
use crate::goz::{
    EngineEvent, install_or_upgrade_service, installed_gozd_path, locate_gozd_binary,
    require_gozd_binary, start_service, uninstall_service,
};

thread_local! {
    static PENDING_SEARCH_TIMER: RefCell<Option<Spawned<()>>> = const { RefCell::new(None) };
}

fn cancel_pending_search_timer() {
    PENDING_SEARCH_TIMER.with(|cell| {
        if let Some(prev) = cell.borrow_mut().take() {
            prev.cancel();
        }
    });
}

/// Starts the `32ms` `SearchEngine` event queue poller under the current shell owner.
///
/// When [`super::seed_results_for_test`] or [`super::seed_offline_for_test`] has already
/// seeded deterministic test data, polling is skipped so host SCM/daemon state cannot
/// overwrite headless UI tests.
pub fn start_engine_poller() {
    if is_test_seeded() || is_daemon_probe_suppressed() {
        return;
    }

    let engine = ensure_engine();
    engine.lock().probe_daemon();

    let status_poll_ticks = std::cell::Cell::new(0u32);
    set_interval(Duration::from_millis(32), move || {
        if is_test_seeded() {
            return;
        }
        let events = match current_engine() {
            Some(engine) => engine.lock().drain_events(),
            None => return,
        };

        for event in events {
            match event {
                EngineEvent::DaemonState(conn) => set_daemon_connection(conn),
                EngineEvent::StatusUpdated(status) => set_daemon_status(status),
                EngineEvent::SearchResults {
                    generation,
                    outcome,
                } => apply_search_outcome(generation, outcome),
                EngineEvent::SearchRefused {
                    generation,
                    message,
                } => set_query_error(generation, format!("查询语法错误：{message}")),
                EngineEvent::SearchFailed {
                    generation,
                    message,
                } => set_query_error(generation, format!("搜索请求失败：{message}")),
                EngineEvent::IndexChanged { .. } => {
                    // `SearchEngine` automatically queues status + optional search refresh on IndexChanged.
                }
            }
        }

        // Poll daemon status every ~1.5s while indexing is still incomplete (`ISSUE-010`)
        // so the UI transitions to Live automatically without requiring manual refresh.
        let still_indexing = matches!(
            super::daemon::daemon_state_untracked(),
            super::state::DaemonUiState::Connected { ready: false, .. }
        ) || (super::daemon::is_connected()
            && untracked(super::search::volumes_incomplete));
        if still_indexing {
            let next = status_poll_ticks.get().wrapping_add(1);
            status_poll_ticks.set(next);
            if next.is_multiple_of(48)
                && let Some(engine) = current_engine()
            {
                engine.lock().request_status();
            }
        } else {
            status_poll_ticks.set(0);
        }
    });
}

/// Cancels any pending search debounce timer and shuts down `SearchEngine` worker threads.
pub fn shutdown_engine() {
    cancel_pending_search_timer();
    if let Some(engine) = take_engine() {
        engine.lock().shutdown();
    }
}

/// Schedules a search after a 35ms typing debounce, cancelling any older pending timer.
///
/// Spawned under [`Owner::detached`] so closing a transient `when(...)` modal or popover
/// right after updating the query never cancels the pending debounce timer.
pub fn schedule_search() {
    cancel_pending_search_timer();
    let task = Owner::detached().run(|| {
        set_timeout(Duration::from_millis(35), || {
            PENDING_SEARCH_TIMER.with(|cell| {
                *cell.borrow_mut() = None;
            });
            submit_search_immediate();
        })
    });
    PENDING_SEARCH_TIMER.with(|cell| {
        *cell.borrow_mut() = Some(task);
    });
}

/// Submits the current query, category, scope, match_case, and sort immediately to `SearchEngine`.
pub fn submit_search_immediate() {
    cancel_pending_search_timer();
    if is_test_seeded() {
        refresh_seeded_results();
        return;
    }
    if !daemon_state_untracked().is_connected() {
        return;
    }

    let params = current_search_params();
    let engine = ensure_engine();
    let generation = engine.lock().submit_search(params);
    record_generation(generation);
}

/// Re-probes the daemon connection and refreshes daemon status and active search results.
pub fn reconnect_or_refresh() {
    if is_test_seeded() {
        refresh_seeded_results();
        return;
    }

    let connected = daemon_state_untracked().is_connected();
    let engine = ensure_engine();
    let guard = engine.lock();
    guard.probe_daemon();
    if connected {
        guard.refresh_search();
    }
}

/// Installs or upgrades and starts the `goz` Windows service using the bundled `gozd.exe`.
pub fn install_or_upgrade_service_action() {
    if is_service_busy() {
        return;
    }

    set_service_busy(
        true,
        Some(format!(
            "正在请求管理员权限安装并启动 goz v{} 服务…",
            crate::goz::PINNED_GOZ_VERSION
        )),
        None,
    );

    Owner::detached().run(|| {
        spawn(async move {
            let outcome = blocking(move || {
                let gozd_exe = require_gozd_binary()?;
                install_or_upgrade_service(&gozd_exe)
            })
            .await;

            match outcome {
                Ok(Ok(())) => {
                    set_service_busy(false, None, None);
                    notices().notify_ok("goz v0.7.2 索引服务已安装并启动");
                    if !is_test_seeded() {
                        ensure_engine().lock().probe_daemon();
                        timer(Duration::from_millis(600)).await;
                        if !daemon_state_untracked().is_connected()
                            && let Some(engine) = current_engine()
                        {
                            engine.lock().probe_daemon();
                        }
                    }
                }
                Ok(Err(err)) => {
                    set_service_busy(false, None, Some(err.clone()));
                    notices().notify_bad(format!("安装或升级服务失败：{err}"));
                }
                Err(err) => {
                    let msg = err.to_string();
                    set_service_busy(false, None, Some(msg.clone()));
                    notices().notify_bad(format!("服务任务异常：{msg}"));
                }
            }
        });
    });
}

/// Enables and starts an already-installed `goz` Windows service via UAC elevation.
pub fn start_service_action() {
    if is_service_busy() {
        return;
    }

    set_service_busy(
        true,
        Some("正在请求管理员权限启动 goz 索引服务…".to_owned()),
        None,
    );

    Owner::detached().run(|| {
        spawn(async move {
            let outcome = blocking(start_service).await;

            match outcome {
                Ok(Ok(())) => {
                    set_service_busy(false, None, None);
                    notices().notify_ok("goz 索引服务已启动");
                    if !is_test_seeded() {
                        ensure_engine().lock().probe_daemon();
                        timer(Duration::from_millis(600)).await;
                        if !daemon_state_untracked().is_connected()
                            && let Some(engine) = current_engine()
                        {
                            engine.lock().probe_daemon();
                        }
                    }
                }
                Ok(Err(err)) => {
                    set_service_busy(false, None, Some(err.clone()));
                    notices().notify_bad(format!("启动服务失败：{err}"));
                }
                Err(err) => {
                    let msg = err.to_string();
                    set_service_busy(false, None, Some(msg.clone()));
                    notices().notify_bad(format!("启动任务异常：{msg}"));
                }
            }
        });
    });
}

/// Stops and uninstalls the `goz` Windows service via UAC elevation.
pub fn uninstall_service_action() {
    if is_service_busy() {
        return;
    }

    set_service_busy(
        true,
        Some("正在请求管理员权限停止并卸载 goz 服务…".to_owned()),
        None,
    );

    Owner::detached().run(|| {
        spawn(async move {
            let outcome = blocking(move || {
                let exe = installed_gozd_path()
                    .filter(|p| p.is_file())
                    .or_else(locate_gozd_binary)
                    .unwrap_or_default();
                uninstall_service(&exe)
            })
            .await;

            match outcome {
                Ok(Ok(())) => {
                    set_service_busy(false, None, None);
                    notices().notify_ok("已卸载 goz 索引服务");
                    if !is_test_seeded() {
                        ensure_engine().lock().probe_daemon();
                    }
                }
                Ok(Err(err)) => {
                    set_service_busy(false, None, Some(err.clone()));
                    notices().notify_bad(format!("卸载服务失败：{err}"));
                }
                Err(err) => {
                    let msg = err.to_string();
                    set_service_busy(false, None, Some(msg.clone()));
                    notices().notify_bad(format!("卸载任务异常：{msg}"));
                }
            }
        });
    });
}

/// Opens a matched file or directory using the system default handler.
pub fn open_entry(row: &SearchRow) {
    let path = Path::new(row.item.path.as_str());
    let res = if row.item.is_dir {
        bento::shell::open_directory(path)
    } else {
        bento::shell::open_local_file(path)
    };
    if let Err(err) = res {
        notices().notify_bad(format!("无法打开 {}：{err}", row.file_name));
    }
}

/// Reveals and selects a matched entry in the system file manager.
pub fn reveal_entry(row: &SearchRow) {
    if let Err(err) = bento::shell::reveal_in_file_manager(Path::new(row.item.path.as_str())) {
        notices().notify_bad(format!("无法在文件管理器中显示：{err}"));
    }
}

/// Safely moves a matched file or directory to the OS Recycle Bin / Trash via NSH 0.10.0 `move_to_trash`.
pub fn trash_entry(row: &SearchRow) {
    let path = row.item.path.clone();
    let name = row.file_name.to_string();
    let answer = bento::shell::move_to_trash_async(path);
    Owner::detached().run(|| {
        spawn(async move {
            match answer.await {
                Ok(_) => {
                    notices().notify_ok(format!("已移至回收站：{name}"));
                    submit_search_immediate();
                }
                Err(err) => {
                    notices().notify_bad(format!("移至回收站失败（{name}）：{err}"));
                }
            }
        });
    });
}

/// Copies `value` to the system clipboard and displays a confirmation or failure toast.
pub fn copy_path(value: &str, kind_label: &str) {
    let answer = set_clipboard_text(value);
    let text = value.to_owned();
    let label = kind_label.to_owned();
    Owner::detached().run(|| {
        spawn(async move {
            match answer.await {
                ClipboardWrite::Written | ClipboardWrite::Requested => {
                    notices().notify_ok(format!("已复制{label}：{text}"));
                }
                ClipboardWrite::Failed => {
                    notices().notify_bad(format!("复制{label}失败：系统剪贴板拒绝写入"));
                }
            }
        });
    });
}

/// Checks GitHub Releases for a newer Ramen version without blocking the UI thread.
pub fn check_for_updates() {
    Owner::detached().run(|| {
        let _ = trigger_update_check(update_status_sig(), crate::APP_META, None);
    });
}

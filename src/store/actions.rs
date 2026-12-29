//! Store actions: debounced `SearchEngine` dispatch, 32ms event polling,
//! UAC service management (`gozd` v0.7.2), file/clipboard launchers, and release checks.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use bento::updater::trigger_update_check;
use nsh_core::prelude::*;

use super::daemon::{daemon_state_untracked, set_daemon_connection, set_daemon_status};
use super::prefs::notices;
use super::search::{apply_search_outcome, set_query_error};
use super::state::{
    SearchRow, current_engine, current_search_params, ensure_engine, is_daemon_probe_suppressed,
    is_service_busy, is_test_seeded, lock_unpoisoned, record_generation, set_service_busy,
    take_engine, update_status_sig,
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

pub(super) fn has_pending_search_timer() -> bool {
    PENDING_SEARCH_TIMER.with(|cell| cell.borrow().is_some())
}

const ACTIVE_POLL_INTERVAL: Duration = Duration::from_millis(32);
const HIDDEN_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Starts the `32ms` `SearchEngine` event queue poller under the current shell owner.
///
/// When [`super::seed_results_for_test`] or [`super::seed_offline_for_test`] has already
/// seeded deterministic test data, polling is skipped so host SCM/daemon state cannot
/// overwrite headless UI tests.
pub fn start_engine_poller() {
    start_engine_poller_with_visibility(|| true);
}

/// Starts the `SearchEngine` event queue poller using a recursive `set_timeout` loop:
/// `32ms` when `is_visible()` is true and `500ms` when hidden in the system tray,
/// cancelled cleanly on owner cleanup.
pub fn start_engine_poller_with_visibility(is_visible: impl Fn() -> bool + 'static) {
    if is_test_seeded() || is_daemon_probe_suppressed() {
        return;
    }

    let engine = ensure_engine();
    lock_unpoisoned(&engine).probe_daemon();

    let stopped = Rc::new(Cell::new(false));
    let active_timer: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
    let is_visible: Rc<dyn Fn() -> bool> = Rc::new(is_visible);
    let status_poll_ticks = Rc::new(Cell::new(0u32));

    fn schedule_next_poll(
        stopped: Rc<Cell<bool>>,
        active_timer: Rc<RefCell<Option<Spawned<()>>>>,
        is_visible: Rc<dyn Fn() -> bool>,
        status_poll_ticks: Rc<Cell<u32>>,
    ) {
        if stopped.get() {
            return;
        }
        let delay = if is_visible() {
            ACTIVE_POLL_INTERVAL
        } else {
            HIDDEN_POLL_INTERVAL
        };
        let stopped_cb = Rc::clone(&stopped);
        let timer_cb = Rc::clone(&active_timer);
        let visible_cb = Rc::clone(&is_visible);
        let ticks_cb = Rc::clone(&status_poll_ticks);
        let task = Owner::detached().run(move || {
            set_timeout(delay, move || {
                *timer_cb.borrow_mut() = None;
                if stopped_cb.get() {
                    return;
                }
                if !is_test_seeded() {
                    let visible = visible_cb();
                    if let Some(engine) = current_engine() {
                        let events = lock_unpoisoned(&engine).drain_events();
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
                                } => {
                                    set_query_error(generation, format!("查询语法错误：{message}"))
                                }
                                EngineEvent::SearchFailed {
                                    generation,
                                    message,
                                } => {
                                    set_query_error(generation, format!("搜索请求失败：{message}"))
                                }
                                EngineEvent::IndexChanged { .. } => {
                                    // `SearchEngine` automatically queues status + optional search refresh on IndexChanged.
                                }
                            }
                        }
                    }

                    // Poll daemon status every ~1.5s while visible and indexing is still incomplete (`ISSUE-010`)
                    // so the UI transitions to Live automatically without requiring manual refresh.
                    if !visible {
                        ticks_cb.set(0);
                    } else {
                        let still_indexing = matches!(
                            super::daemon::daemon_state_untracked(),
                            super::state::DaemonUiState::Connected { ready: false, .. }
                        ) || (super::daemon::is_connected()
                            && untracked(super::search::volumes_incomplete));
                        if still_indexing {
                            let next = ticks_cb.get().wrapping_add(1);
                            ticks_cb.set(next);
                            if next.is_multiple_of(48)
                                && let Some(engine) = current_engine()
                            {
                                lock_unpoisoned(&engine).request_status();
                            }
                        } else {
                            ticks_cb.set(0);
                        }
                    }
                }
                schedule_next_poll(stopped_cb, timer_cb, visible_cb, ticks_cb);
            })
        });
        *active_timer.borrow_mut() = Some(task);
    }

    let stopped_cleanup = Rc::clone(&stopped);
    let timer_cleanup = Rc::clone(&active_timer);
    cleanup(move || {
        stopped_cleanup.set(true);
        if let Some(prev) = timer_cleanup.borrow_mut().take() {
            prev.cancel();
        }
    });

    schedule_next_poll(stopped, active_timer, is_visible, status_poll_ticks);
}

/// Cancels any pending search debounce timer and shuts down `SearchEngine` worker threads.
pub fn shutdown_engine() {
    cancel_pending_search_timer();
    if let Some(engine) = take_engine() {
        lock_unpoisoned(&engine).shutdown();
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
    let generation = lock_unpoisoned(&engine).submit_search(params);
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
    let guard = lock_unpoisoned(&engine);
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
                    notices().notify_ok(format!(
                        "goz v{} 索引服务已安装并启动",
                        crate::goz::PINNED_GOZ_VERSION
                    ));
                    if !is_test_seeded() {
                        lock_unpoisoned(&ensure_engine()).probe_daemon();
                        timer(Duration::from_millis(600)).await;
                        if !daemon_state_untracked().is_connected()
                            && let Some(engine) = current_engine()
                        {
                            lock_unpoisoned(&engine).probe_daemon();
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
                        lock_unpoisoned(&ensure_engine()).probe_daemon();
                        timer(Duration::from_millis(600)).await;
                        if !daemon_state_untracked().is_connected()
                            && let Some(engine) = current_engine()
                        {
                            lock_unpoisoned(&engine).probe_daemon();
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
                        lock_unpoisoned(&ensure_engine()).probe_daemon();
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

/// Opens a matched file or directory using the system default handler off the UI thread.
pub fn open_entry(row: &SearchRow) {
    let path = PathBuf::from(row.item.path.as_str());
    let is_dir = row.item.is_dir;
    let file_name = row.file_name.to_string();
    Owner::detached().run(|| {
        spawn(async move {
            let outcome = blocking(move || {
                if is_dir {
                    bento::shell::open_directory(&path)
                } else {
                    bento::shell::open_local_file(&path)
                }
            })
            .await;
            match outcome {
                Ok(Ok(())) => {}
                Ok(Err(err)) => {
                    notices().notify_bad(format!("无法打开 {file_name}：{err}"));
                }
                Err(err) => {
                    notices().notify_bad(format!("无法打开 {file_name}：{err}"));
                }
            }
        });
    });
}

/// Reveals and selects a matched entry in the system file manager off the UI thread.
pub fn reveal_entry(row: &SearchRow) {
    let path = PathBuf::from(row.item.path.as_str());
    Owner::detached().run(|| {
        spawn(async move {
            let outcome = blocking(move || bento::shell::reveal_in_file_manager(&path)).await;
            match outcome {
                Ok(Ok(())) => {}
                Ok(Err(err)) => {
                    notices().notify_bad(format!("无法在文件管理器中显示：{err}"));
                }
                Err(err) => {
                    notices().notify_bad(format!("无法在文件管理器中显示：{err}"));
                }
            }
        });
    });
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

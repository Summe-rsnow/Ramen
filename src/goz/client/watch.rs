//! Background Watch stream worker listening for `gozd` USN index change events.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::engine::{EngineShared, WorkerExitGuard};
use super::pipe::lock_unpoisoned;

const WATCH_BACKOFF_BASE_MS: u64 = 250;
const WATCH_BACKOFF_MAX_MS: u64 = 30_000;
const MAX_WATCH_CONSECUTIVE_FAILURES: u32 = 8;

/// Computes bounded exponential backoff for Watch reconnect attempts.
pub(super) fn compute_watch_backoff(failures: u32) -> Duration {
    if failures == 0 {
        return Duration::ZERO;
    }
    let shift = failures.saturating_sub(1).min(8);
    let ms = WATCH_BACKOFF_BASE_MS
        .saturating_mul(1_u64 << shift)
        .min(WATCH_BACKOFF_MAX_MS);
    Duration::from_millis(ms)
}

#[cfg(target_os = "windows")]
enum WatchExit {
    Stopped,
    Disabled,
    Retry {
        request_probe: bool,
        received_event: bool,
    },
}

pub(super) fn watch_worker_loop(shared: &EngineShared) {
    let _exit = WorkerExitGuard {
        done: &shared.watch_done,
        shared,
    };
    let mut consecutive_failures = 0_u32;
    loop {
        {
            let mut guard = lock_unpoisoned(&shared.watch_lock);
            while !shared.shutdown.load(Ordering::Acquire)
                && !shared.watch_enabled.load(Ordering::Acquire)
            {
                guard = shared
                    .watch_cv
                    .wait(guard)
                    .unwrap_or_else(|e| e.into_inner());
            }
        }

        if shared.shutdown.load(Ordering::Acquire) {
            return;
        }

        #[cfg(target_os = "windows")]
        {
            match run_windows_watch_session(shared) {
                WatchExit::Stopped | WatchExit::Disabled => {
                    consecutive_failures = 0;
                }
                WatchExit::Retry {
                    request_probe,
                    received_event,
                } => {
                    if received_event {
                        consecutive_failures = 1;
                    } else {
                        consecutive_failures = consecutive_failures.saturating_add(1);
                    }
                    shared.set_watch_enabled(false);
                    if shared.shutdown.load(Ordering::Acquire) {
                        return;
                    }
                    if consecutive_failures >= MAX_WATCH_CONSECUTIVE_FAILURES {
                        log::warn!(
                            "Stopping goz watch retries after {consecutive_failures} consecutive failures"
                        );
                        continue;
                    }
                    let delay = compute_watch_backoff(consecutive_failures);
                    let is_shutdown = || shared.shutdown.load(Ordering::Acquire);
                    shared
                        .watch_cancel_wait
                        .wait_for_unless(delay, &is_shutdown);
                    if shared.shutdown.load(Ordering::Acquire) {
                        return;
                    }
                    if request_probe {
                        shared.request_probe();
                    }
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = &mut consecutive_failures;
            shared.set_watch_enabled(false);
        }
    }
}

#[cfg(target_os = "windows")]
fn run_windows_watch_session(shared: &EngineShared) -> WatchExit {
    use std::sync::Arc;

    use goz_core::proto::feature;

    use super::engine::{EngineEvent, emit_connection_error};
    use super::pipe::{ClientError, GozClient};

    let should_stop =
        || shared.shutdown.load(Ordering::Acquire) || !shared.watch_enabled.load(Ordering::Acquire);
    if should_stop() {
        return WatchExit::Stopped;
    }

    let mut client = match GozClient::connect_with_wait(
        &should_stop,
        Some(Arc::clone(&shared.watch_cancel_wait)),
    ) {
        Ok(c) => c,
        Err(ClientError::Cancelled) => return WatchExit::Stopped,
        Err(e) => {
            shared.set_watch_enabled(false);
            emit_connection_error(shared, e);
            return WatchExit::Retry {
                request_probe: false,
                received_event: false,
            };
        }
    };

    let hello = match client.hello_cancellable(&should_stop) {
        Ok(h) => h,
        Err(ClientError::Cancelled) => return WatchExit::Stopped,
        Err(e) => {
            shared.set_watch_enabled(false);
            emit_connection_error(shared, e);
            return WatchExit::Retry {
                request_probe: false,
                received_event: false,
            };
        }
    };
    if !hello.has_feature(feature::WATCH) {
        shared.set_watch_enabled(false);
        return WatchExit::Disabled;
    }

    if let Err(e) = client.start_watch(800, &should_stop) {
        if matches!(e, ClientError::Cancelled) {
            return WatchExit::Stopped;
        }
        shared.set_watch_enabled(false);
        emit_connection_error(shared, e);
        return WatchExit::Retry {
            request_probe: false,
            received_event: false,
        };
    }

    let mut received_event = false;
    loop {
        if should_stop() {
            return WatchExit::Stopped;
        }
        match client.next_watch_change(&should_stop) {
            Ok(Some(volumes)) => {
                received_event = true;
                shared.push_event(EngineEvent::IndexChanged { volumes });
                shared.request_refresh_after_watch();
            }
            Ok(None) => return WatchExit::Stopped,
            Err(_) => {
                shared.set_watch_enabled(false);
                return WatchExit::Retry {
                    request_probe: !shared.shutdown.load(Ordering::Acquire),
                    received_event,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::compute_watch_backoff;
    use std::time::Duration;

    #[test]
    fn watch_backoff_grows_exponentially_and_caps() {
        assert_eq!(compute_watch_backoff(0), Duration::ZERO);
        assert_eq!(compute_watch_backoff(1), Duration::from_millis(250));
        assert_eq!(compute_watch_backoff(2), Duration::from_millis(500));
        assert_eq!(compute_watch_backoff(3), Duration::from_millis(1000));
        assert_eq!(compute_watch_backoff(8), Duration::from_millis(30_000));
        assert_eq!(compute_watch_backoff(99), Duration::from_millis(30_000));
    }
}

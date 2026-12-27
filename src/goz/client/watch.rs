//! Background Watch stream worker listening for `gozd` USN index change events.

use std::sync::atomic::Ordering;

use super::engine::{EngineShared, WorkerExitGuard};
use super::pipe::lock_unpoisoned;

pub(super) fn watch_worker_loop(shared: &EngineShared) {
    let _exit = WorkerExitGuard {
        done: &shared.watch_done,
        shared,
    };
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
            run_windows_watch_session(shared);
        }
        #[cfg(not(target_os = "windows"))]
        {
            shared.set_watch_enabled(false);
        }
    }
}

#[cfg(target_os = "windows")]
fn run_windows_watch_session(shared: &EngineShared) {
    use std::sync::Arc;

    use goz_core::proto::feature;

    use super::engine::{EngineEvent, emit_connection_error};
    use super::pipe::GozClient;

    let should_stop =
        || shared.shutdown.load(Ordering::Acquire) || !shared.watch_enabled.load(Ordering::Acquire);
    if should_stop() {
        return;
    }

    let mut client = match GozClient::connect_with_wait(
        &should_stop,
        Some(Arc::clone(&shared.watch_cancel_wait)),
    ) {
        Ok(c) => c,
        Err(e) => {
            emit_connection_error(shared, e);
            return;
        }
    };

    let hello = match client.hello_cancellable(&should_stop) {
        Ok(h) => h,
        Err(e) => {
            emit_connection_error(shared, e);
            return;
        }
    };
    if !hello.has_feature(feature::WATCH) {
        shared.set_watch_enabled(false);
        return;
    }

    if let Err(e) = client.start_watch(800, &should_stop) {
        emit_connection_error(shared, e);
        return;
    }

    loop {
        if should_stop() {
            return;
        }
        match client.next_watch_change(&should_stop) {
            Ok(Some(volumes)) => {
                shared.push_event(EngineEvent::IndexChanged { volumes });
                shared.request_refresh_after_watch();
            }
            Ok(None) => return,
            Err(_) => {
                shared.set_watch_enabled(false);
                if !shared.shutdown.load(Ordering::Acquire) {
                    shared.request_probe();
                }
                return;
            }
        }
    }
}

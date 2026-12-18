//! Unit tests for `goz::client` framing, cancellation, and `SearchEngine` lifecycle.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::thread;
use std::time::{Duration, Instant};

use goz_core::proto::{
    DaemonStatus, PROTO_VERSION, ProtoError, QueryRequest, QueryResults, Response, ResultItem,
    encode_response_frame, feature,
};
use goz_core::types::{SortDir, SortKey, SortSpec};
use parking_lot::{Condvar, Mutex};

use super::engine::{EngineShared, QueryInbox, WorkerExitGuard};
use super::pipe::{CancelWait, FramedPipe, PipeIo};
use super::{ClientError, DaemonConnectionState, EngineEvent, SearchEngine, SearchParams};
use crate::goz::query::FileCategory;

struct ScriptedPipe {
    incoming: VecDeque<u8>,
    sent: Vec<u8>,
    elapsed: Instant,
}

impl ScriptedPipe {
    fn new(frames: Vec<u8>) -> Self {
        Self {
            incoming: frames.into(),
            sent: Vec::new(),
            elapsed: Instant::now(),
        }
    }
}

impl PipeIo for ScriptedPipe {
    fn available(&mut self) -> io::Result<u32> {
        Ok(u32::try_from(self.incoming.len()).unwrap_or(u32::MAX))
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.incoming.len());
        for slot in &mut buf[..n] {
            *slot = self.incoming.pop_front().unwrap();
        }
        Ok(n)
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.sent.extend_from_slice(buf);
        Ok(())
    }

    fn now(&self) -> Instant {
        self.elapsed
    }

    fn pause(&mut self, time: Duration, _cancelled: &dyn Fn() -> bool) {
        self.elapsed += time;
    }
}

fn item(path: &str, is_dir: bool) -> ResultItem {
    ResultItem {
        path: path.to_owned(),
        size: if is_dir { None } else { Some(512) },
        mtime_ft: Some(133_500_000_000_000_000),
        is_dir,
        ..Default::default()
    }
}

#[test]
fn decodes_hello_status_and_error_json_frames() {
    let mut wire = Vec::new();
    encode_response_frame(
        &Response::Hello {
            proto: PROTO_VERSION,
            server: "gozd 0.7.2".into(),
            ready: true,
            features: vec![feature::WATCH.into(), feature::SORT_EXTENSION.into()],
        },
        &mut wire,
    );
    encode_response_frame(
        &Response::Status(DaemonStatus {
            volumes: vec![],
            volumes_incomplete: false,
            process_working_set: 1024,
            process_private_bytes: 2048,
        }),
        &mut wire,
    );
    encode_response_frame(
        &Response::Error {
            code: ProtoError::BadQuery,
            message: "unbalanced quote".into(),
        },
        &mut wire,
    );

    let mut pipe = FramedPipe::new(ScriptedPipe::new(wire));
    let hello = pipe.hello().expect("hello succeeds");
    assert_eq!(hello.server, "gozd 0.7.2");
    assert!(hello.ready);
    assert!(hello.has_feature(feature::WATCH));

    let status = pipe.status().expect("status succeeds");
    assert_eq!(status.process_working_set, 1024);

    let err = pipe
        .query_cancellable(QueryRequest::default(), 100, &|| false)
        .unwrap_err();
    assert_eq!(err, ClientError::Refused("unbalanced quote".to_owned()));
}

#[test]
fn decodes_multipage_binary_results_and_enforces_max_items_cap() {
    let mut wire = Vec::new();
    encode_response_frame(
        &Response::Results(QueryResults {
            total: 5,
            items: vec![item(r"C:\a.txt", false), item(r"C:\b.txt", false)],
            more: true,
            volumes_incomplete: false,
            metadata_pending: false,
            generation: 0,
            total_size: None,
        }),
        &mut wire,
    );
    encode_response_frame(
        &Response::Results(QueryResults {
            total: 5,
            items: vec![
                item(r"C:\c", true),
                item(r"C:\d.txt", false),
                item(r"C:\e.txt", false),
            ],
            more: false,
            volumes_incomplete: true,
            metadata_pending: true,
            generation: 0,
            total_size: Some(2048),
        }),
        &mut wire,
    );

    // Full drain when max_items >= 5
    let mut full = FramedPipe::new(ScriptedPipe::new(wire.clone()));
    let outcome = full
        .query_cancellable(QueryRequest::default(), 100, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(outcome.total, 5);
    assert_eq!(outcome.items.len(), 5);
    assert!(!outcome.truncated);
    assert!(outcome.volumes_incomplete);
    assert!(outcome.metadata_pending);
    assert_eq!(outcome.items[2].path, r"C:\c");
    assert!(outcome.items[2].is_dir);

    // Capped at max_items = 3 across page boundary
    let mut capped = FramedPipe::new(ScriptedPipe::new(wire));
    let outcome_capped = capped
        .query_cancellable(QueryRequest::default(), 3, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(outcome_capped.total, 5);
    assert_eq!(outcome_capped.items.len(), 3);
    assert!(outcome_capped.truncated);
    assert_eq!(outcome_capped.items[2].path, r"C:\c");
}

#[test]
fn search_params_builds_composed_query_request() {
    let params = SearchParams {
        raw_query: "lib.rs".into(),
        category: FileCategory::Code,
        scope: Some(r"C:\my\AI\nsh".into()),
        sort: SortSpec {
            key: SortKey::DateModified,
            dir: SortDir::Desc,
        },
        match_case: true,
        max_items: 500,
        want_size: true,
        want_mtime: true,
    };
    let req = params.to_query_request();
    assert!(req.query.starts_with("ext:"));
    assert!(req.query.ends_with(" lib.rs"));
    assert_eq!(req.scope.as_deref(), Some(r"C:\my\AI\nsh"));
    assert_eq!(req.limit, Some(500));
    assert!(req.match_case);
}

#[test]
fn query_aborts_immediately_when_cancelled() {
    let mut wire = Vec::new();
    encode_response_frame(
        &Response::Results(QueryResults {
            total: 2,
            items: vec![item(r"C:\a.txt", false)],
            more: true,
            volumes_incomplete: false,
            metadata_pending: false,
            generation: 0,
            total_size: None,
        }),
        &mut wire,
    );
    let mut pipe = FramedPipe::new(ScriptedPipe::new(wire));
    let res = pipe
        .query_cancellable(QueryRequest::default(), 100, &|| true)
        .unwrap();
    assert!(res.is_none());
}

#[test]
fn search_engine_generation_coalesces_and_drains_events_fifo() {
    let shared = EngineShared {
        latest_gen: AtomicU64::new(0),
        shutdown: AtomicBool::new(false),
        auto_refresh_on_change: AtomicBool::new(true),
        watch_enabled: AtomicBool::new(false),
        query_done: AtomicBool::new(false),
        watch_done: AtomicBool::new(false),
        inbox: Mutex::new(QueryInbox::default()),
        query_cv: Condvar::new(),
        watch_lock: Mutex::new(()),
        watch_cv: Condvar::new(),
        cancel_wait: CancelWait::new(),
        done_lock: Mutex::new(()),
        done_cv: Condvar::new(),
        events: Mutex::new(VecDeque::new()),
    };

    // Simulate rapid typing: gen 1 is overwritten by gen 2 before worker pops.
    let g1 = shared
        .latest_gen
        .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
        + 1;
    shared.inbox.lock().pending_search = Some((
        g1,
        SearchParams {
            raw_query: "r".into(),
            ..SearchParams::default()
        },
    ));
    let g2 = shared
        .latest_gen
        .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
        + 1;
    shared.inbox.lock().pending_search = Some((
        g2,
        SearchParams {
            raw_query: "ramen".into(),
            ..SearchParams::default()
        },
    ));
    assert_eq!(g1, 1);
    assert_eq!(g2, 2);

    let popped = shared.inbox.lock().pending_search.take().unwrap();
    assert_eq!(popped.0, 2);
    assert_eq!(popped.1.raw_query, "ramen");

    shared.push_event(EngineEvent::DaemonState(DaemonConnectionState::Untrusted));
    shared.push_event(EngineEvent::SearchRefused {
        generation: 2,
        message: "bad syntax".into(),
    });
    let drained: Vec<_> = shared.events.lock().drain(..).collect();
    assert_eq!(drained.len(), 2);
    assert_eq!(
        drained[0],
        EngineEvent::DaemonState(DaemonConnectionState::Untrusted)
    );
    assert_eq!(
        drained[1],
        EngineEvent::SearchRefused {
            generation: 2,
            message: "bad syntax".into(),
        }
    );
    assert!(shared.events.lock().is_empty());
}

#[test]
fn hello_and_status_abort_immediately_when_cancelled() {
    let mut pipe = FramedPipe::new(ScriptedPipe::new(Vec::new()));
    let hello_err = pipe.hello_cancellable(&|| true).unwrap_err();
    assert_eq!(
        hello_err,
        ClientError::Protocol("hello cancelled".to_owned())
    );

    let status_err = pipe.status_cancellable(&|| true).unwrap_err();
    assert_eq!(
        status_err,
        ClientError::Protocol("status cancelled".to_owned())
    );
}

#[test]
fn cancel_wait_wakes_sleeping_worker_immediately_on_shutdown() {
    let wait = CancelWait::new();
    let cancelled = Arc::new(AtomicBool::new(false));
    let wait_worker = Arc::clone(&wait);
    let cancelled_worker = Arc::clone(&cancelled);

    let started = Instant::now();
    let worker = thread::spawn(move || {
        wait_worker.wait_for_unless(Duration::from_secs(5), &|| {
            cancelled_worker.load(std::sync::atomic::Ordering::Acquire)
        });
    });

    thread::sleep(Duration::from_millis(15));
    cancelled.store(true, std::sync::atomic::Ordering::Release);
    wait.notify_all();
    worker.join().expect("worker joins cleanly");

    assert!(
        started.elapsed() < Duration::from_secs(1),
        "CancelWait should wake sleeping worker promptly"
    );
}

#[test]
fn search_engine_shutdown_completes_promptly_even_when_worker_is_blocked() {
    let shared = Arc::new(EngineShared {
        latest_gen: AtomicU64::new(0),
        shutdown: AtomicBool::new(false),
        auto_refresh_on_change: AtomicBool::new(true),
        watch_enabled: AtomicBool::new(false),
        query_done: AtomicBool::new(false),
        watch_done: AtomicBool::new(false),
        inbox: Mutex::new(QueryInbox::default()),
        query_cv: Condvar::new(),
        watch_lock: Mutex::new(()),
        watch_cv: Condvar::new(),
        cancel_wait: CancelWait::new(),
        done_lock: Mutex::new(()),
        done_cv: Condvar::new(),
        events: Mutex::new(VecDeque::new()),
    });

    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let gate_worker = Arc::clone(&gate);
    let shared_worker = Arc::clone(&shared);
    let blocked_query = thread::spawn(move || {
        let _exit = WorkerExitGuard {
            done: &shared_worker.query_done,
            shared: &shared_worker,
        };
        let (lock, cv) = &*gate_worker;
        let mut released = lock.lock();
        while !*released {
            cv.wait(&mut released);
        }
    });

    let mut engine = SearchEngine {
        shared,
        query_thread: Some(blocked_query),
        watch_thread: None,
    };

    let start = Instant::now();
    engine.shutdown();
    let elapsed = start.elapsed();

    // Release the synthetic blocked thread so the test process exits cleanly.
    {
        let (lock, cv) = &*gate;
        *lock.lock() = true;
        cv.notify_all();
    }

    assert!(
        elapsed < Duration::from_secs(1),
        "shutdown should detach blocked worker within timeout, took {elapsed:?}"
    );
}

#[test]
fn search_engine_normal_shutdown_joins_promptly() {
    let mut engine = SearchEngine::new();
    let start = Instant::now();
    engine.shutdown();
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(1),
        "normal SearchEngine::shutdown took too long: {elapsed:?}"
    );
}

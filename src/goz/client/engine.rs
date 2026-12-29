//! Background `SearchEngine` coordinator managing search queries and daemon health probes.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use goz_core::proto::{DaemonStatus, QueryRequest, VolumeGen, feature};
use goz_core::types::SortSpec;

use super::pipe::{CancelWait, ClientError, GozClient, QueryOutcome, lock_unpoisoned};
use super::watch::watch_worker_loop;
use crate::goz::query::{FileCategory, compose_query};
use crate::goz::service::{DaemonServiceState, query_service_state};
use crate::goz::version::server_matches_pinned;

const SHUTDOWN_JOIN_TIMEOUT: Duration = Duration::from_millis(250);
const SHUTDOWN_CANCEL_POLL: Duration = Duration::from_millis(20);
const WATCH_REFRESH_DEBOUNCE: Duration = Duration::from_millis(800);

/// Parameters for a search submitted to [`SearchEngine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchParams {
    pub raw_query: String,
    pub category: FileCategory,
    pub scope: Option<String>,
    pub sort: SortSpec,
    pub match_case: bool,
    pub max_items: usize,
    pub want_size: bool,
    pub want_mtime: bool,
}

impl Default for SearchParams {
    fn default() -> Self {
        Self {
            raw_query: String::new(),
            category: FileCategory::All,
            scope: None,
            sort: SortSpec::default(),
            match_case: false,
            max_items: 2000,
            want_size: true,
            want_mtime: true,
        }
    }
}

impl SearchParams {
    /// Builds the wire [`QueryRequest`] using [`compose_query`].
    pub fn to_query_request(&self) -> QueryRequest {
        QueryRequest {
            query: compose_query(&self.raw_query, self.category),
            scope: self.scope.clone(),
            sort: self.sort,
            offset: 0,
            limit: Some(u32::try_from(self.max_items).unwrap_or(u32::MAX)),
            want_size: self.want_size,
            want_mtime: self.want_mtime,
            match_case: self.match_case,
            want_total_size: self.want_size,
            ..Default::default()
        }
    }
}

/// Connection and readiness state of the `gozd` daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonConnectionState {
    Connected {
        server: String,
        ready: bool,
        version_matches: bool,
        supports_watch: bool,
        features: Vec<String>,
    },
    Offline(DaemonServiceState),
    Untrusted,
    Error(String),
}

/// Asynchronous events pushed by [`SearchEngine`] into its UI-pollable event queue.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    DaemonState(DaemonConnectionState),
    StatusUpdated(DaemonStatus),
    SearchResults {
        generation: u64,
        outcome: QueryOutcome,
    },
    SearchRefused {
        generation: u64,
        message: String,
    },
    SearchFailed {
        generation: u64,
        message: String,
    },
    IndexChanged {
        volumes: Vec<VolumeGen>,
    },
}

#[derive(Default)]
pub(super) struct QueryInbox {
    pub(super) pending_search: Option<(u64, SearchParams)>,
    pub(super) last_search: Option<(u64, SearchParams)>,
    pub(super) probe_requested: bool,
    pub(super) status_requested: bool,
    pub(super) refresh_requested: bool,
    pub(super) last_watch_refresh: Option<Instant>,
    pub(super) watch_refresh_due: Option<Instant>,
}

pub(super) struct EngineShared {
    pub(super) latest_gen: AtomicU64,
    pub(super) shutdown: AtomicBool,
    pub(super) auto_refresh_on_change: AtomicBool,
    pub(super) watch_enabled: AtomicBool,
    pub(super) query_done: AtomicBool,
    pub(super) watch_done: AtomicBool,
    pub(super) inbox: Mutex<QueryInbox>,
    pub(super) query_cv: Condvar,
    pub(super) watch_lock: Mutex<()>,
    pub(super) watch_cv: Condvar,
    pub(super) query_cancel_wait: Arc<CancelWait>,
    pub(super) watch_cancel_wait: Arc<CancelWait>,
    pub(super) done_lock: Mutex<()>,
    pub(super) done_cv: Condvar,
    pub(super) events: Mutex<VecDeque<EngineEvent>>,
}

pub(super) struct WorkerExitGuard<'a> {
    pub(super) done: &'a AtomicBool,
    pub(super) shared: &'a EngineShared,
}

impl Drop for WorkerExitGuard<'_> {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        let _guard = lock_unpoisoned(&self.shared.done_lock);
        self.shared.done_cv.notify_all();
    }
}

#[cfg(target_os = "windows")]
fn cancel_synchronous_io(handle: &JoinHandle<()>) {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    unsafe extern "system" {
        fn CancelSynchronousIo(h_thread: *mut c_void) -> i32;
    }

    // SAFETY: `handle.as_raw_handle()` is a live Win32 thread handle owned by `JoinHandle`
    // for the duration of this call; `CancelSynchronousIo` safely returns 0 if no I/O is pending.
    unsafe {
        let _ = CancelSynchronousIo(handle.as_raw_handle());
    }
}

impl EngineShared {
    pub(super) fn push_event(&self, event: EngineEvent) {
        lock_unpoisoned(&self.events).push_back(event);
    }

    pub(super) fn set_watch_enabled(&self, enabled: bool) {
        let prev = self.watch_enabled.swap(enabled, Ordering::AcqRel);
        if enabled && !prev {
            self.watch_cv.notify_all();
        } else if !enabled && prev {
            self.watch_cancel_wait.notify_all();
        }
    }

    pub(super) fn request_probe(&self) {
        lock_unpoisoned(&self.inbox).probe_requested = true;
        self.query_cv.notify_all();
    }

    pub(super) fn request_refresh_after_watch(&self) {
        self.request_refresh_after_watch_with_debounce(Instant::now(), WATCH_REFRESH_DEBOUNCE);
    }

    pub(super) fn request_refresh_after_watch_with_debounce(
        &self,
        now: Instant,
        debounce: Duration,
    ) {
        let mut inbox = lock_unpoisoned(&self.inbox);
        if let Some(prev) = inbox.last_watch_refresh
            && now.saturating_duration_since(prev) < debounce
        {
            let due = prev + debounce;
            if inbox
                .watch_refresh_due
                .is_none_or(|existing| due < existing)
            {
                inbox.watch_refresh_due = Some(due);
                self.query_cv.notify_all();
            }
            return;
        }
        inbox.last_watch_refresh = Some(now);
        inbox.watch_refresh_due = None;
        inbox.status_requested = true;
        if self.auto_refresh_on_change.load(Ordering::Acquire) {
            inbox.refresh_requested = true;
        }
        self.query_cv.notify_all();
    }
}

fn join_or_detach_worker(handle: Option<JoinHandle<()>>, done: &AtomicBool, role: &str) {
    let Some(handle) = handle else {
        return;
    };
    if done.load(Ordering::Acquire) || handle.is_finished() {
        let _ = handle.join();
    } else {
        log::warn!("Detaching blocked goz {role} worker thread during shutdown");
    }
}

/// Background coordinator managing search queries, daemon health probes, and live index watches.
pub struct SearchEngine {
    pub(super) shared: Arc<EngineShared>,
    pub(super) query_thread: Option<JoinHandle<()>>,
    pub(super) watch_thread: Option<JoinHandle<()>>,
}

impl SearchEngine {
    /// Spawns the query worker and watch worker threads and queues an initial daemon probe.
    pub fn new() -> Self {
        let shared = Arc::new(EngineShared {
            latest_gen: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
            auto_refresh_on_change: AtomicBool::new(true),
            watch_enabled: AtomicBool::new(false),
            query_done: AtomicBool::new(false),
            watch_done: AtomicBool::new(false),
            inbox: Mutex::new(QueryInbox {
                probe_requested: true,
                ..QueryInbox::default()
            }),
            query_cv: Condvar::new(),
            watch_lock: Mutex::new(()),
            watch_cv: Condvar::new(),
            query_cancel_wait: CancelWait::new(),
            watch_cancel_wait: CancelWait::new(),
            done_lock: Mutex::new(()),
            done_cv: Condvar::new(),
            events: Mutex::new(VecDeque::new()),
        });

        let q_shared = Arc::clone(&shared);
        let query_thread = thread::Builder::new()
            .name("ramen-goz-query".to_owned())
            .spawn(move || query_worker_loop(&q_shared))
            .ok();

        let w_shared = Arc::clone(&shared);
        let watch_thread = thread::Builder::new()
            .name("ramen-goz-watch".to_owned())
            .spawn(move || watch_worker_loop(&w_shared))
            .ok();

        Self {
            shared,
            query_thread,
            watch_thread,
        }
    }

    /// Submits a new search, atomically cancelling any older in-flight search generation.
    /// Returns the assigned monotonic generation ID.
    pub fn submit_search(&self, params: SearchParams) -> u64 {
        let generation = self.shared.latest_gen.fetch_add(1, Ordering::AcqRel) + 1;
        {
            let mut inbox = lock_unpoisoned(&self.shared.inbox);
            inbox.pending_search = Some((generation, params));
        }
        self.shared.query_cancel_wait.notify_all();
        self.shared.query_cv.notify_all();
        generation
    }

    /// Returns the most recently assigned search generation ID.
    pub fn current_generation(&self) -> u64 {
        self.shared.latest_gen.load(Ordering::Acquire)
    }

    /// Triggers an asynchronous daemon handshake + status probe.
    pub fn probe_daemon(&self) {
        self.shared.request_probe();
    }

    /// Triggers an asynchronous `Request::Status` refresh.
    pub fn request_status(&self) {
        lock_unpoisoned(&self.shared.inbox).status_requested = true;
        self.shared.query_cv.notify_all();
    }

    /// Re-runs the most recent search parameters without changing the generation ID.
    pub fn refresh_search(&self) {
        lock_unpoisoned(&self.shared.inbox).refresh_requested = true;
        self.shared.query_cv.notify_all();
    }

    /// Controls whether `IndexChanged` events automatically refresh the active search.
    pub fn set_auto_refresh(&self, enabled: bool) {
        self.shared
            .auto_refresh_on_change
            .store(enabled, Ordering::Release);
    }

    /// Drains all queued [`EngineEvent`]s in FIFO order for UI consumption.
    pub fn drain_events(&self) -> Vec<EngineEvent> {
        lock_unpoisoned(&self.shared.events).drain(..).collect()
    }

    /// Signals background workers to shut down, wakes interruptible waits, re-issues
    /// `CancelSynchronousIo` while workers finish, and waits up to [`SHUTDOWN_JOIN_TIMEOUT`].
    pub fn shutdown(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        self.shared.watch_enabled.store(false, Ordering::Release);
        self.shared.latest_gen.fetch_add(1, Ordering::AcqRel);
        self.shared.query_cancel_wait.notify_all();
        self.shared.watch_cancel_wait.notify_all();
        self.shared.query_cv.notify_all();
        self.shared.watch_cv.notify_all();

        let deadline = Instant::now() + SHUTDOWN_JOIN_TIMEOUT;
        while (self.query_thread.is_some() && !self.shared.query_done.load(Ordering::Acquire))
            || (self.watch_thread.is_some() && !self.shared.watch_done.load(Ordering::Acquire))
        {
            #[cfg(target_os = "windows")]
            {
                if let Some(handle) = &self.query_thread
                    && !self.shared.query_done.load(Ordering::Acquire)
                {
                    cancel_synchronous_io(handle);
                }
                if let Some(handle) = &self.watch_thread
                    && !self.shared.watch_done.load(Ordering::Acquire)
                {
                    cancel_synchronous_io(handle);
                }
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let wait_for = deadline
                .min(now + SHUTDOWN_CANCEL_POLL)
                .saturating_duration_since(now);
            let guard = lock_unpoisoned(&self.shared.done_lock);
            if (self.query_thread.is_some() && !self.shared.query_done.load(Ordering::Acquire))
                || (self.watch_thread.is_some() && !self.shared.watch_done.load(Ordering::Acquire))
            {
                let _ = self
                    .shared
                    .done_cv
                    .wait_timeout(guard, wait_for)
                    .unwrap_or_else(|e| e.into_inner());
            }
        }

        join_or_detach_worker(self.query_thread.take(), &self.shared.query_done, "query");
        join_or_detach_worker(self.watch_thread.take(), &self.shared.watch_done, "watch");
    }
}

impl Default for SearchEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SearchEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum WorkItem {
    Probe,
    Status,
    Search {
        generation: u64,
        params: SearchParams,
    },
}

pub(super) fn next_work_item(shared: &EngineShared) -> Option<WorkItem> {
    let mut inbox = lock_unpoisoned(&shared.inbox);
    loop {
        if shared.shutdown.load(Ordering::Acquire) {
            return None;
        }
        if let Some(due) = inbox.watch_refresh_due {
            let now = Instant::now();
            if now >= due {
                inbox.watch_refresh_due = None;
                inbox.last_watch_refresh = Some(now);
                inbox.status_requested = true;
                if shared.auto_refresh_on_change.load(Ordering::Acquire) {
                    inbox.refresh_requested = true;
                }
            }
        }
        if inbox.probe_requested {
            inbox.probe_requested = false;
            return Some(WorkItem::Probe);
        }
        if let Some((generation, params)) = inbox.pending_search.take() {
            inbox.last_search = Some((generation, params.clone()));
            inbox.refresh_requested = false;
            return Some(WorkItem::Search { generation, params });
        }
        if inbox.status_requested {
            inbox.status_requested = false;
            return Some(WorkItem::Status);
        }
        if inbox.refresh_requested {
            inbox.refresh_requested = false;
            if let Some((generation, params)) = inbox.last_search.clone() {
                return Some(WorkItem::Search { generation, params });
            }
        }
        if let Some(due) = inbox.watch_refresh_due {
            let wait_for = due.saturating_duration_since(Instant::now());
            if wait_for.is_zero() {
                continue;
            }
            let (guard, _) = shared
                .query_cv
                .wait_timeout(inbox, wait_for)
                .unwrap_or_else(|e| e.into_inner());
            inbox = guard;
        } else {
            inbox = shared
                .query_cv
                .wait(inbox)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
}

struct ClientLease<'a> {
    read_buf: &'a mut Option<Vec<u8>>,
    client: Option<GozClient>,
}

impl<'a> ClientLease<'a> {
    fn connect(
        cancelled: &dyn Fn() -> bool,
        cancel_wait: Option<Arc<CancelWait>>,
        read_buf: &'a mut Option<Vec<u8>>,
    ) -> Result<Self, ClientError> {
        let client = GozClient::connect_with_wait_and_buf(cancelled, cancel_wait, read_buf)?;
        Ok(Self {
            read_buf,
            client: Some(client),
        })
    }

    fn client_mut(&mut self) -> &mut GozClient {
        self.client
            .as_mut()
            .expect("ClientLease holds active GozClient")
    }
}

impl Drop for ClientLease<'_> {
    fn drop(&mut self) {
        if let Some(client) = self.client.take() {
            let buf = client.into_read_buf();
            if !buf.is_empty() {
                *self.read_buf = Some(buf);
            }
        }
    }
}

fn query_worker_loop(shared: &EngineShared) {
    let _exit = WorkerExitGuard {
        done: &shared.query_done,
        shared,
    };
    let mut read_buf: Option<Vec<u8>> = None;
    while let Some(item) = next_work_item(shared) {
        match item {
            WorkItem::Probe => run_probe(shared, &mut read_buf),
            WorkItem::Status => run_status(shared, &mut read_buf),
            WorkItem::Search { generation, params } => {
                run_search(shared, generation, params, &mut read_buf)
            }
        }
    }
}

pub(super) fn emit_connection_error(shared: &EngineShared, err: ClientError) {
    if shared.shutdown.load(Ordering::Acquire) || matches!(err, ClientError::Cancelled) {
        return;
    }
    shared.set_watch_enabled(false);
    match err {
        ClientError::Cancelled => {}
        ClientError::Unreachable => {
            let svc = query_service_state().unwrap_or(DaemonServiceState::NotInstalled);
            shared.push_event(EngineEvent::DaemonState(DaemonConnectionState::Offline(
                svc,
            )));
        }
        ClientError::Untrusted => {
            shared.push_event(EngineEvent::DaemonState(DaemonConnectionState::Untrusted));
        }
        ClientError::Refused(msg) | ClientError::Protocol(msg) => {
            shared.push_event(EngineEvent::DaemonState(DaemonConnectionState::Error(msg)));
        }
    }
}

fn run_probe(shared: &EngineShared, read_buf: &mut Option<Vec<u8>>) {
    let is_shutdown = || shared.shutdown.load(Ordering::Acquire);
    if is_shutdown() {
        return;
    }

    let mut lease = match ClientLease::connect(
        &is_shutdown,
        Some(Arc::clone(&shared.query_cancel_wait)),
        read_buf,
    ) {
        Ok(c) => c,
        Err(e) => {
            emit_connection_error(shared, e);
            return;
        }
    };

    let hello = match lease.client_mut().hello_cancellable(&is_shutdown) {
        Ok(h) => h,
        Err(e) => {
            emit_connection_error(shared, e);
            return;
        }
    };

    if is_shutdown() {
        return;
    }

    let supports_watch = hello.has_feature(feature::WATCH);
    let version_matches = server_matches_pinned(&hello.server);
    shared.push_event(EngineEvent::DaemonState(DaemonConnectionState::Connected {
        server: hello.server,
        ready: hello.ready,
        version_matches,
        supports_watch,
        features: hello.features,
    }));
    shared.set_watch_enabled(supports_watch);

    if let Ok(status) = lease.client_mut().status_cancellable(&is_shutdown)
        && !is_shutdown()
    {
        shared.push_event(EngineEvent::StatusUpdated(status));
    }
}

fn run_status(shared: &EngineShared, read_buf: &mut Option<Vec<u8>>) {
    let is_shutdown = || shared.shutdown.load(Ordering::Acquire);
    if is_shutdown() {
        return;
    }

    let mut lease = match ClientLease::connect(
        &is_shutdown,
        Some(Arc::clone(&shared.query_cancel_wait)),
        read_buf,
    ) {
        Ok(c) => c,
        Err(e) => {
            emit_connection_error(shared, e);
            return;
        }
    };
    match lease.client_mut().status_cancellable(&is_shutdown) {
        Ok(status) => {
            if !is_shutdown() {
                shared.push_event(EngineEvent::StatusUpdated(status));
            }
        }
        Err(e) => {
            emit_connection_error(shared, e);
        }
    }
}

fn run_search(
    shared: &EngineShared,
    generation: u64,
    params: SearchParams,
    read_buf: &mut Option<Vec<u8>>,
) {
    let is_stale = || {
        shared.shutdown.load(Ordering::Acquire)
            || shared.latest_gen.load(Ordering::Acquire) != generation
    };
    if is_stale() {
        return;
    }

    let mut lease = match ClientLease::connect(
        &is_stale,
        Some(Arc::clone(&shared.query_cancel_wait)),
        read_buf,
    ) {
        Ok(c) => c,
        Err(e) => {
            if matches!(e, ClientError::Cancelled) || is_stale() {
                return;
            }
            emit_connection_error(shared, e.clone());
            shared.push_event(EngineEvent::SearchFailed {
                generation,
                message: e.to_string(),
            });
            return;
        }
    };

    let req = params.to_query_request();
    match lease
        .client_mut()
        .query_cancellable(req, params.max_items, &is_stale)
    {
        Ok(Some(outcome)) => {
            if !is_stale() {
                shared.push_event(EngineEvent::SearchResults {
                    generation,
                    outcome,
                });
            }
        }
        Ok(None) => {}
        Err(ClientError::Refused(message)) => {
            if !is_stale() {
                shared.push_event(EngineEvent::SearchRefused {
                    generation,
                    message,
                });
            }
        }
        Err(ClientError::Cancelled) => {}
        Err(e) => {
            if is_stale() {
                return;
            }
            if matches!(e, ClientError::Unreachable | ClientError::Untrusted) {
                emit_connection_error(shared, e.clone());
            }
            shared.push_event(EngineEvent::SearchFailed {
                generation,
                message: e.to_string(),
            });
        }
    }
}

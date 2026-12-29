//! Windows Named Pipe client, framing, and `CancelWait` synchronization for `gozd` v0.7.2.

use std::fmt;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use goz_core::proto::{
    DaemonStatus, FrameDecoder, MAX_SERVER_FRAME, PROTO_VERSION, QueryRequest, QueryResults,
    Request, Response, ResultItem, decode_response_frame, encode_request,
};

#[cfg(target_os = "windows")]
use goz_core::proto::{PIPE_NAME, VolumeGen};

pub(crate) fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) const READ_DEADLINE: Duration = Duration::from_secs(30);
pub(crate) const PIPE_READ_BUF_SIZE: usize = 256 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(5);
const WATCH_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Interruptible sleep primitive used by worker pipe polling/backoff loops so shutdown
/// wakes sleeping threads immediately instead of waiting for `thread::sleep`.
#[derive(Default)]
pub(crate) struct CancelWait {
    lock: Mutex<()>,
    cv: Condvar,
}

impl CancelWait {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(crate) fn notify_all(&self) {
        let _guard = lock_unpoisoned(&self.lock);
        self.cv.notify_all();
    }

    pub(crate) fn wait_for_unless(&self, duration: Duration, cancelled: &dyn Fn() -> bool) {
        let guard = lock_unpoisoned(&self.lock);
        if cancelled() {
            return;
        }
        let _ = self
            .cv
            .wait_timeout(guard, duration)
            .unwrap_or_else(|e| e.into_inner());
    }
}

/// Errors returned by [`GozClient`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// Daemon named pipe is absent or not running on this host.
    Unreachable,
    /// Pipe exists but its owner SID is not SYSTEM or Administrators (possible squatter).
    Untrusted,
    /// Daemon refused the request (`ProtoError` or incompatible protocol version).
    Refused(String),
    /// Operation was aborted because the caller cancelled it or submitted a newer generation.
    Cancelled,
    /// Frame decode error, timeout, unexpected response type, or pipe I/O failure.
    Protocol(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable => f.write_str("goz daemon is not running"),
            Self::Untrusted => f.write_str("pipe server failed trust check (not SYSTEM/Admin)"),
            Self::Cancelled => f.write_str("operation cancelled"),
            Self::Refused(msg) | Self::Protocol(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ClientError {}

/// Result of a [`GozClient::hello`] handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelloInfo {
    pub proto: u16,
    pub server: String,
    pub ready: bool,
    pub features: Vec<String>,
}

impl HelloInfo {
    /// Returns `true` when the daemon advertised `feat` in `Hello.features`.
    pub fn has_feature(&self, feat: &str) -> bool {
        self.features.iter().any(|f| f == feat)
    }
}

/// Aggregated result from draining paginated `QueryResults` frames.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryOutcome {
    pub total: u64,
    pub items: Vec<ResultItem>,
    pub truncated: bool,
    pub volumes_incomplete: bool,
    pub metadata_pending: bool,
    pub total_size: Option<u64>,
}

/// Abstraction over a byte pipe so frame decoding and pagination are unit-testable on any OS.
pub(crate) trait PipeIo {
    fn available(&mut self) -> io::Result<u32>;
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
    fn write_all(&mut self, buf: &[u8]) -> io::Result<()>;
    fn now(&self) -> Instant;
    fn pause(&mut self, time: Duration, cancelled: &dyn Fn() -> bool);
}

pub(crate) struct FramedPipe<P: PipeIo> {
    io: P,
    decoder: FrameDecoder,
    buf: Vec<u8>,
}

impl<P: PipeIo> FramedPipe<P> {
    #[cfg(test)]
    pub(crate) fn new(io: P) -> Self {
        Self::with_buf(io, vec![0u8; PIPE_READ_BUF_SIZE])
    }

    pub(crate) fn with_buf(io: P, mut buf: Vec<u8>) -> Self {
        if buf.len() < PIPE_READ_BUF_SIZE {
            buf.resize(PIPE_READ_BUF_SIZE, 0);
        }
        Self {
            io,
            decoder: FrameDecoder::new(MAX_SERVER_FRAME),
            buf,
        }
    }

    #[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
    pub(crate) fn into_buf(self) -> Vec<u8> {
        self.buf
    }

    pub(crate) fn send(&mut self, req: &Request) -> Result<(), ClientError> {
        let mut out = Vec::new();
        encode_request(req, &mut out);
        self.io
            .write_all(&out)
            .map_err(|e| ClientError::Protocol(format!("pipe write failed: {e}")))
    }

    pub(crate) fn next_response(
        &mut self,
        deadline: Option<Duration>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Response>, ClientError> {
        let expire_at = deadline.map(|d| self.io.now() + d);
        self.next_response_until(expire_at, cancelled)
    }

    pub(crate) fn next_response_until(
        &mut self,
        expire_at: Option<Instant>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Response>, ClientError> {
        loop {
            if cancelled() {
                return Ok(None);
            }
            match self.decoder.next_frame() {
                Ok(Some(frame)) => {
                    let resp = decode_response_frame(&frame)
                        .map_err(|e| ClientError::Protocol(format!("malformed response: {e}")))?;
                    return Ok(Some(resp));
                }
                Ok(None) => {}
                Err(e) => return Err(ClientError::Protocol(format!("frame error: {e}"))),
            }

            let waiting = self
                .io
                .available()
                .map_err(|e| ClientError::Protocol(format!("pipe closed: {e}")))?;
            if waiting == 0 {
                if let Some(limit) = expire_at
                    && self.io.now() > limit
                {
                    return Err(ClientError::Protocol(
                        "daemon did not reply in time".to_owned(),
                    ));
                }
                let step = if expire_at.is_some() {
                    POLL_INTERVAL
                } else {
                    WATCH_POLL_INTERVAL
                };
                self.io.pause(step, cancelled);
                continue;
            }

            if cancelled() {
                return Ok(None);
            }

            let n = self
                .io
                .read(&mut self.buf)
                .map_err(|e| ClientError::Protocol(format!("pipe read failed: {e}")))?;
            if n == 0 {
                return Err(ClientError::Protocol("daemon closed the pipe".to_owned()));
            }
            self.decoder.feed(&self.buf[..n]);
            if let Some(limit) = expire_at
                && self.io.now() > limit
            {
                return Err(ClientError::Protocol(
                    "daemon did not reply in time".to_owned(),
                ));
            }
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn hello(&mut self) -> Result<HelloInfo, ClientError> {
        self.hello_cancellable(&|| false)
    }

    pub(crate) fn hello_cancellable(
        &mut self,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<HelloInfo, ClientError> {
        if cancelled() {
            return Err(ClientError::Protocol("hello cancelled".to_owned()));
        }
        let req = Request::Hello {
            proto_min: PROTO_VERSION,
            proto_max: PROTO_VERSION,
            client: format!("ramen {}", env!("CARGO_PKG_VERSION")),
        };
        self.send(&req)?;
        match self.next_response(Some(READ_DEADLINE), cancelled)? {
            Some(Response::Hello {
                proto,
                server,
                ready,
                features,
            }) => {
                if proto != PROTO_VERSION {
                    return Err(ClientError::Refused(format!(
                        "unsupported goz protocol version {proto} (expected {PROTO_VERSION})"
                    )));
                }
                Ok(HelloInfo {
                    proto,
                    server,
                    ready,
                    features,
                })
            }
            Some(Response::Error { message, .. }) => Err(ClientError::Refused(message)),
            Some(_) => Err(ClientError::Protocol(
                "unexpected reply to Hello".to_owned(),
            )),
            None => Err(ClientError::Protocol("hello cancelled".to_owned())),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn status(&mut self) -> Result<DaemonStatus, ClientError> {
        self.status_cancellable(&|| false)
    }

    pub(crate) fn status_cancellable(
        &mut self,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<DaemonStatus, ClientError> {
        if cancelled() {
            return Err(ClientError::Protocol("status cancelled".to_owned()));
        }
        self.send(&Request::Status)?;
        match self.next_response(Some(READ_DEADLINE), cancelled)? {
            Some(Response::Status(status)) => Ok(status),
            Some(Response::Error { message, .. }) => Err(ClientError::Refused(message)),
            Some(_) => Err(ClientError::Protocol(
                "unexpected reply to Status".to_owned(),
            )),
            None => Err(ClientError::Protocol("status cancelled".to_owned())),
        }
    }

    pub(crate) fn query_cancellable(
        &mut self,
        mut req: QueryRequest,
        max_items: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<QueryOutcome>, ClientError> {
        if cancelled() {
            return Ok(None);
        }
        if req.limit.is_none() {
            req.limit = Some(u32::try_from(max_items).unwrap_or(u32::MAX));
        }
        self.send(&Request::Query(req))?;

        let expire_at = Some(self.io.now() + READ_DEADLINE);
        let mut items = Vec::new();
        let mut total: u64;
        let mut volumes_incomplete = false;
        let mut metadata_pending = false;
        let mut total_size = None;
        let mut truncated = false;

        loop {
            let Some(resp) = self.next_response_until(expire_at, cancelled)? else {
                return Ok(None);
            };
            match resp {
                Response::Results(page) => {
                    let QueryResults {
                        total: page_total,
                        items: page_items,
                        more,
                        volumes_incomplete: page_incomplete,
                        metadata_pending: page_meta_pending,
                        total_size: page_total_size,
                        ..
                    } = page;

                    total = page_total;
                    volumes_incomplete |= page_incomplete;
                    metadata_pending |= page_meta_pending;
                    if total_size.is_none() {
                        total_size = page_total_size;
                    }

                    let remaining = max_items.saturating_sub(items.len());
                    if page_items.len() >= remaining {
                        items.extend(page_items.into_iter().take(remaining));
                        if more || (items.len() as u64) < page_total {
                            truncated = true;
                        }
                        break;
                    }
                    items.extend(page_items);
                    if !more {
                        truncated = (items.len() as u64) < page_total;
                        break;
                    }
                }
                Response::Error { message, .. } => return Err(ClientError::Refused(message)),
                _ => {
                    return Err(ClientError::Protocol(
                        "unexpected frame during Query response".to_owned(),
                    ));
                }
            }
        }

        Ok(Some(QueryOutcome {
            total,
            items,
            truncated,
            volumes_incomplete,
            metadata_pending,
            total_size,
        }))
    }
}

#[cfg(target_os = "windows")]
struct WinPipeIo {
    file: std::fs::File,
    cancel_wait: Option<Arc<CancelWait>>,
}

#[cfg(target_os = "windows")]
impl PipeIo for WinPipeIo {
    fn available(&mut self) -> io::Result<u32> {
        use std::os::windows::io::AsHandle;
        goz_winfs::pipe_bytes_available(self.file.as_handle()).map_err(io::Error::other)
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        io::Read::read(&mut self.file, buf)
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        io::Write::write_all(&mut self.file, buf)
    }

    fn now(&self) -> Instant {
        Instant::now()
    }

    fn pause(&mut self, time: Duration, cancelled: &dyn Fn() -> bool) {
        if let Some(wait) = &self.cancel_wait {
            wait.wait_for_unless(time, cancelled);
        } else {
            thread::sleep(time);
        }
    }
}

/// Blocking Windows Named Pipe client speaking the `goz` v0.7.2 framed protocol.
pub struct GozClient {
    #[cfg(target_os = "windows")]
    framed: FramedPipe<WinPipeIo>,
    #[cfg(not(target_os = "windows"))]
    _unsupported: (),
}

impl GozClient {
    /// Connects to `\\.\pipe\goz-v1` with `SECURITY_SQOS_PRESENT`, retries transient
    /// `ERROR_PIPE_BUSY`, and verifies server pipe ownership via `goz_winfs::pipe_server_is_trusted`.
    pub fn connect() -> Result<Self, ClientError> {
        Self::connect_cancellable(&|| false)
    }

    /// Connects to `\\.\pipe\goz-v1`, aborting early if `cancelled()` becomes true.
    pub fn connect_cancellable(cancelled: &dyn Fn() -> bool) -> Result<Self, ClientError> {
        Self::connect_with_wait(cancelled, None)
    }

    pub(crate) fn connect_with_wait(
        cancelled: &dyn Fn() -> bool,
        cancel_wait: Option<Arc<CancelWait>>,
    ) -> Result<Self, ClientError> {
        let mut no_buf = None;
        Self::connect_with_wait_and_buf(cancelled, cancel_wait, &mut no_buf)
    }

    pub(crate) fn connect_with_wait_and_buf(
        cancelled: &dyn Fn() -> bool,
        cancel_wait: Option<Arc<CancelWait>>,
        read_buf: &mut Option<Vec<u8>>,
    ) -> Result<Self, ClientError> {
        #[cfg(target_os = "windows")]
        {
            use std::fs::OpenOptions;
            use std::os::windows::fs::OpenOptionsExt;
            use std::os::windows::io::AsHandle;

            const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
            const ERROR_FILE_NOT_FOUND: i32 = 2;
            const ERROR_PATH_NOT_FOUND: i32 = 3;
            const ERROR_PIPE_BUSY: i32 = 231;

            let mut attempts = 0u32;
            let pipe = loop {
                if cancelled() {
                    return Err(ClientError::Cancelled);
                }
                match OpenOptions::new()
                    .read(true)
                    .write(true)
                    .custom_flags(SECURITY_SQOS_PRESENT)
                    .open(PIPE_NAME)
                {
                    Ok(file) => break file,
                    Err(e) => match e.raw_os_error() {
                        Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => {
                            return Err(ClientError::Unreachable);
                        }
                        Some(ERROR_PIPE_BUSY) if attempts < 20 => {
                            attempts += 1;
                            if let Some(wait) = &cancel_wait {
                                wait.wait_for_unless(Duration::from_millis(25), cancelled);
                            } else {
                                thread::sleep(Duration::from_millis(25));
                            }
                            if cancelled() {
                                return Err(ClientError::Cancelled);
                            }
                        }
                        _ => {
                            return Err(ClientError::Protocol(format!(
                                "cannot open {PIPE_NAME}: {e}"
                            )));
                        }
                    },
                }
            };

            if cancelled() {
                return Err(ClientError::Cancelled);
            }

            match goz_winfs::pipe_server_is_trusted(pipe.as_handle()) {
                Ok(true) => {}
                Ok(false) | Err(_) => return Err(ClientError::Untrusted),
            }

            let buf = read_buf
                .take()
                .unwrap_or_else(|| vec![0u8; PIPE_READ_BUF_SIZE]);
            Ok(Self {
                framed: FramedPipe::with_buf(
                    WinPipeIo {
                        file: pipe,
                        cancel_wait,
                    },
                    buf,
                ),
            })
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (cancelled, cancel_wait, read_buf);
            Err(ClientError::Unreachable)
        }
    }

    pub(crate) fn into_read_buf(self) -> Vec<u8> {
        #[cfg(target_os = "windows")]
        {
            self.framed.into_buf()
        }
        #[cfg(not(target_os = "windows"))]
        {
            Vec::new()
        }
    }

    /// Performs the `Hello` protocol handshake and returns server capabilities.
    pub fn hello(&mut self) -> Result<HelloInfo, ClientError> {
        self.hello_cancellable(&|| false)
    }

    /// Performs the `Hello` protocol handshake, aborting early when `cancelled()` is true.
    pub fn hello_cancellable(
        &mut self,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<HelloInfo, ClientError> {
        #[cfg(target_os = "windows")]
        {
            self.framed.hello_cancellable(cancelled)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = cancelled;
            Err(ClientError::Unreachable)
        }
    }

    /// Queries per-volume daemon index status.
    pub fn status(&mut self) -> Result<DaemonStatus, ClientError> {
        self.status_cancellable(&|| false)
    }

    /// Queries per-volume daemon index status, aborting early when `cancelled()` is true.
    pub fn status_cancellable(
        &mut self,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<DaemonStatus, ClientError> {
        #[cfg(target_os = "windows")]
        {
            self.framed.status_cancellable(cancelled)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = cancelled;
            Err(ClientError::Unreachable)
        }
    }

    /// Executes `req` and drains paginated binary `Results` frames up to `max_items`.
    pub fn query(
        &mut self,
        req: QueryRequest,
        max_items: usize,
    ) -> Result<QueryOutcome, ClientError> {
        self.query_cancellable(req, max_items, &|| false)?
            .ok_or_else(|| ClientError::Protocol("query cancelled".to_owned()))
    }

    /// Executes `req` and drains pages up to `max_items`, aborting early when `cancelled()` is true.
    pub fn query_cancellable(
        &mut self,
        req: QueryRequest,
        max_items: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<QueryOutcome>, ClientError> {
        #[cfg(target_os = "windows")]
        {
            self.framed.query_cancellable(req, max_items, cancelled)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (req, max_items, cancelled);
            Err(ClientError::Unreachable)
        }
    }

    /// Starts a dedicated Watch stream on this connection (`Request::Watch`).
    #[cfg(target_os = "windows")]
    pub(crate) fn start_watch(
        &mut self,
        min_interval_ms: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), ClientError> {
        if cancelled() {
            return Err(ClientError::Protocol(
                "watch handshake cancelled".to_owned(),
            ));
        }
        self.framed.send(&Request::Watch {
            volumes: None,
            min_interval_ms,
        })?;
        match self.framed.next_response(Some(READ_DEADLINE), cancelled)? {
            Some(Response::Watching) => Ok(()),
            Some(Response::Error { message, .. }) => Err(ClientError::Refused(message)),
            Some(_) => Err(ClientError::Protocol(
                "unexpected reply to Watch".to_owned(),
            )),
            None => Err(ClientError::Protocol(
                "watch handshake cancelled".to_owned(),
            )),
        }
    }

    /// Waits for the next `Response::Changed` frame on an active Watch connection.
    #[cfg(target_os = "windows")]
    pub(crate) fn next_watch_change(
        &mut self,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<VolumeGen>>, ClientError> {
        match self.framed.next_response(None, stop)? {
            Some(Response::Changed { volumes }) => Ok(Some(volumes)),
            Some(Response::Error { message, .. }) => Err(ClientError::Refused(message)),
            Some(_) => Err(ClientError::Protocol(
                "unexpected frame on watch pipe".to_owned(),
            )),
            None => Ok(None),
        }
    }
}

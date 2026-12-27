//! B17: a running mock server (`@usebruno/mock-server`'s mock-server):
//! an HTTP/1.1 listener on 127.0.0.1 only, on the app's tokio runtime,
//! that answers as the Express app does (CORS, JSON and text bodies,
//! Express's `res.send` headers), keeps the last 500 requests with their
//! match traces, and stops at once on Stop, close or quit.
use super::routes::{self, RouteMap};
use super::rules::{self, Context, Trace};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    net::{SocketAddr, TcpListener as StdListener, TcpStream as StdStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
};

pub const LOCALHOST: &str = "127.0.0.1";
pub const MAX_LOG_ENTRIES: usize = 500;
const MAX_AVAILABLE_ROUTES: usize = 50;
const BODY_LIMIT: usize = 10 * 1024 * 1024;
const HEADER_LIMIT: usize = 16 * 1024;
const KEEP_ALIVE: Duration = Duration::from_secs(5);
const FORCE_CLOSE: Duration = Duration::from_secs(3);
const DEFAULT_CORS_METHODS: &str = "GET,POST,PUT,PATCH,DELETE,OPTIONS,HEAD";

/// Node's http server times: `keepAliveTimeout` (an idle connection),
/// `headersTimeout` (a head from its first byte) and `requestTimeout`
/// (the whole request); past the last two the answer is a 408.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeouts {
    pub keep_alive: Duration,
    pub headers: Duration,
    pub request: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            keep_alive: KEEP_ALIVE,
            headers: Duration::from_secs(60),
            request: Duration::from_secs(300),
        }
    }
}

/// One request in the Request Log.
#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub uid: String,
    pub timestamp: SystemTime,
    pub method: String,
    pub path: String,
    pub matched: bool,
    pub matched_name: Option<String>,
    pub matched_uid: Option<String>,
    pub trace: Option<Trace>,
    pub status: i64,
    pub error: Option<String>,
    pub delay: u64,
    pub duration: u64,
}

/// What a running server serves and has seen; shared with the UI.
#[derive(Default)]
pub struct Live {
    pub routes: RouteMap,
    pub sorted_keys: Vec<String>,
    pub delay: u64,
    pub log: VecDeque<LogEntry>,
    /// Requests read and not yet answered: the ones Stop lets finish.
    pub answering: usize,
    next_uid: u64,
    /// Changes with each logged request and each clear; unique across
    /// servers, so a copy of the log can tell it is still current.
    pub version: u64,
}

static LOG_VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_version() -> u64 {
    LOG_VERSION.fetch_add(1, Ordering::Relaxed)
}

impl Live {
    pub fn new(routes: RouteMap, delay: u64) -> Self {
        let mut live = Self {
            delay,
            version: next_version(),
            ..Default::default()
        };
        live.set_routes(routes);
        live
    }
    pub fn set_routes(&mut self, routes: RouteMap) {
        let mut keys: Vec<String> = routes.iter().map(|(k, _)| k.clone()).collect();
        keys.sort();
        self.sorted_keys = keys;
        self.routes = routes;
    }
    fn available(&self) -> Vec<String> {
        self.sorted_keys
            .iter()
            .take(MAX_AVAILABLE_ROUTES)
            .cloned()
            .collect()
    }
    fn push(&mut self, mut entry: LogEntry) {
        self.next_uid += 1;
        entry.uid = format!("log-{}", self.next_uid);
        self.log.push_back(entry);
        while self.log.len() > MAX_LOG_ENTRIES {
            self.log.pop_front();
        }
        self.version = next_version();
    }
}

pub type Shared = Arc<Mutex<Live>>;
/// Called after each logged request, so the window can repaint.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Live> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Ports

/// Why a port cannot be used (`checkPortAvailable`'s reasons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortProblem {
    Invalid,
    /// Another running mock server holds it.
    Bruno,
    /// Another mock server of the workspace is set to it.
    BrunoConfig,
    /// Something else on this computer listens there.
    System,
}

/// `getMockServerPortError`.
pub fn port_message(problem: PortProblem, port: u32) -> String {
    match problem {
        PortProblem::System => format!("Port {port} is already in use on this system."),
        PortProblem::Bruno | PortProblem::BrunoConfig => {
            format!("Port {port} is already used by another mock server in Bruno.")
        }
        PortProblem::Invalid => "Port must be between 1 and 65535.".into(),
    }
}

/// `getMockServerPortRangeError` of the port field's text.
pub fn port_range_error(text: &str) -> Option<&'static str> {
    let t = text.trim();
    if t.is_empty() {
        return Some("Port is required");
    }
    let n = super::file::js_number_of_str(t);
    if n.is_nan() || n.fract() != 0. || n.is_infinite() {
        return Some("Port must be a whole number");
    }
    if n < 1. {
        return Some("Port must be at least 1");
    }
    if n > 65535. {
        return Some("Port must be 65535 or less");
    }
    None
}

/// A connect probe, not a bind (as Bruno: on macOS a bind can succeed
/// while another process holds `*:port`).
pub fn port_free(port: u16) -> bool {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    StdStream::connect_timeout(&addr, Duration::from_millis(250)).is_err()
}

// ---------------------------------------------------------------------------
// Servers

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Stopped,
    Running,
    Stopping,
}

pub struct Running {
    pub port: u16,
    pub base_url: String,
    pub live: Shared,
    shutdown: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
    /// The listener is closed (set once Stop reached the server task).
    closed: Arc<AtomicBool>,
}

/// The running mock servers of the app, by mock server uid.
#[derive(Default)]
pub struct Servers {
    running: HashMap<String, Running>,
    /// Stopped servers whose connections are still closing.
    stopping: Vec<(String, tokio::task::JoinHandle<()>)>,
    /// Tests: bind port 0 instead of the configured port.
    pub ephemeral: bool,
    pub timeouts: Timeouts,
}

impl Servers {
    pub fn get(&self, uid: &str) -> Option<&Running> {
        self.running.get(uid)
    }
    pub fn uids(&self) -> Vec<String> {
        self.running.keys().cloned().collect()
    }
    pub fn status(&mut self, uid: &str) -> Status {
        self.stopping.retain(|(_, t)| !t.is_finished());
        if self.running.contains_key(uid) {
            Status::Running
        } else if self.stopping.iter().any(|(u, _)| u == uid) {
            Status::Stopping
        } else {
            Status::Stopped
        }
    }
    fn used_by_other(&self, port: u32, uid: Option<&str>) -> bool {
        self.running
            .iter()
            .any(|(u, r)| u32::from(r.port) == port && Some(u.as_str()) != uid)
    }

    /// `checkPortAvailable`.
    pub fn check_port(
        &self,
        port: u32,
        uid: Option<&str>,
        configured: &[u32],
    ) -> Result<(), PortProblem> {
        if self.check_port_known(port, uid, configured)? && !port_free(port as u16) {
            return Err(PortProblem::System);
        }
        Ok(())
    }

    /// `suggestPort`: from `start`, the first port no server uses or is
    /// set to and nothing listens on.
    pub fn suggest_port(&self, start: u32, configured: &[u32]) -> Result<u32, String> {
        let mut port = if start == 0 { 4000 } else { start };
        loop {
            let used = self.running.values().any(|r| u32::from(r.port) == port)
                || configured.contains(&port);
            if !used && port_free(port as u16) {
                return Ok(port);
            }
            port += 1;
            if port > 65535 {
                return Err("No available ports found for the mock server.".into());
            }
        }
    }

    /// `start`: bind 127.0.0.1:`port` and serve `routes`. A running
    /// server of the same uid is stopped first.
    pub fn start(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        uid: &str,
        port: u32,
        routes: RouteMap,
        delay: u64,
        notify: Notify,
    ) -> Result<(u16, String), String> {
        if uid.is_empty() {
            return Err("Mock server id is required.".into());
        }
        // As `await stop()`: a running server's listener is closed before
        // its port is probed again.
        let closing = self.running.get(uid).map(|r| r.closed.clone());
        self.stop(uid);
        if let Some(closed) = closing {
            let since = Instant::now();
            while !closed.load(Ordering::SeqCst) && since.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let port = if port == 0 { 4000 } else { port };
        match self.check_port(port, Some(uid), &[]) {
            Ok(()) => {}
            Err(PortProblem::Bruno | PortProblem::BrunoConfig) => {
                return Err(format!(
                    "Port {port} is already used by another mock server in Bruno."
                ))
            }
            Err(PortProblem::System) => {
                return Err(format!("Port {port} is already in use on this system."))
            }
            Err(PortProblem::Invalid) => return Err(format!("Port {port} is not available.")),
        }
        let bind_port = if self.ephemeral { 0 } else { port as u16 };
        let listener = StdListener::bind((LOCALHOST, bind_port)).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                format!("Port {port} is already in use. Choose a different port.")
            } else {
                e.to_string()
            }
        })?;
        self.launch(runtime, uid, listener, routes, delay, notify)
    }

    /// Serve on a bound listener.
    pub fn launch(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        uid: &str,
        listener: StdListener,
        routes: RouteMap,
        delay: u64,
        notify: Notify,
    ) -> Result<(u16, String), String> {
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let live: Shared = Arc::new(Mutex::new(Live::new(routes, delay)));
        let (shutdown, watch_rx) = watch::channel(false);
        let closed = Arc::new(AtomicBool::new(false));
        let task = {
            let _guard = runtime.enter();
            let listener = TcpListener::from_std(listener).map_err(|e| e.to_string())?;
            runtime.spawn(serve(
                listener,
                live.clone(),
                watch_rx,
                notify,
                self.timeouts,
                closed.clone(),
            ))
        };
        let base_url = format!("http://localhost:{port}");
        self.running.insert(
            uid.to_owned(),
            Running {
                port,
                base_url: base_url.clone(),
                live,
                shutdown,
                task,
                closed,
            },
        );
        Ok((port, base_url))
    }

    /// `stop`: the listener and idle connections close at once; requests
    /// in flight get three seconds to finish.
    pub fn stop(&mut self, uid: &str) -> bool {
        let Some(running) = self.running.remove(uid) else {
            return false;
        };
        let _ = running.shutdown.send(true);
        self.stopping.push((uid.to_owned(), running.task));
        true
    }

    pub fn stop_all(&mut self) {
        for uid in self.uids() {
            self.stop(&uid);
        }
    }

    /// `refreshRoutes` of a running server.
    pub fn set_routes(&self, uid: &str, routes: RouteMap) {
        if let Some(running) = self.running.get(uid) {
            lock(&running.live).set_routes(routes);
        }
    }

    pub fn log(&self, uid: &str) -> Vec<LogEntry> {
        self.running
            .get(uid)
            .map(|r| lock(&r.live).log.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// The log's version (0 when the server is not running).
    pub fn log_version(&self, uid: &str) -> u64 {
        self.running.get(uid).map_or(0, |r| lock(&r.live).version)
    }

    pub fn clear_log(&self, uid: &str) {
        if let Some(running) = self.running.get(uid) {
            let mut live = lock(&running.live);
            live.log.clear();
            live.version = next_version();
        }
    }

    /// `checkPortAvailable` short of the connect probe: `Ok(true)` when
    /// only a probe can tell whether something else listens there.
    pub fn check_port_known(
        &self,
        port: u32,
        uid: Option<&str>,
        configured: &[u32],
    ) -> Result<bool, PortProblem> {
        if port == 0 || port > 65535 {
            return Err(PortProblem::Invalid);
        }
        if self.used_by_other(port, uid) {
            return Err(PortProblem::Bruno);
        }
        if configured.contains(&port) {
            return Err(PortProblem::BrunoConfig);
        }
        // A running server keeps its own port.
        let own = uid.is_some_and(|u| {
            self.running
                .get(u)
                .is_some_and(|r| u32::from(r.port) == port)
        });
        Ok(!own)
    }

    pub fn delay(&self, uid: &str) -> Option<u64> {
        self.running.get(uid).map(|r| lock(&r.live).delay)
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        self.stop_all();
        for (_, task) in self.stopping.drain(..) {
            task.abort();
        }
    }
}

async fn serve(
    listener: TcpListener,
    live: Shared,
    mut shutdown: watch::Receiver<bool>,
    notify: Notify,
    timeouts: Timeouts,
    closed: Arc<AtomicBool>,
) {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    let live = live.clone();
                    let notify = notify.clone();
                    let shutdown = shutdown.clone();
                    connections.spawn(connection(stream, live, shutdown, notify, timeouts));
                }
            }
            _ = shutdown.changed() => break,
        }
        while connections.try_join_next().is_some() {}
    }
    drop(listener);
    closed.store(true, Ordering::SeqCst);
    // Idle keep-alive connections end at once (Node's server.close()
    // closes them); requests in flight get three seconds.
    let drain = async { while connections.join_next().await.is_some() {} };
    if tokio::time::timeout(FORCE_CLOSE, drain).await.is_err() {
        connections.abort_all();
    }
}

/// A request as read off the wire.
#[derive(Clone, Debug, Default)]
pub struct Incoming {
    pub method: String,
    pub target: String,
    /// Names as sent; values read as latin1, as Node reads them.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// HTTP/1.1 (`1`) or 1.0 (`0`).
    pub minor: u8,
}

impl Incoming {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn keep_alive(&self) -> bool {
        match self.header("connection").map(str::to_ascii_lowercase) {
            Some(c) if c.contains("close") => false,
            Some(c) if c.contains("keep-alive") => true,
            _ => self.minor >= 1,
        }
    }
}

enum Read {
    Request(Incoming),
    /// Node's own answer to a request it cannot take (400, 408, 413,
    /// 431); the connection closes.
    Refused(u16),
    /// An `Expect` other than `100-continue`: Node's 417.
    Expectation,
    /// A body over body-parser's limit: Express's 413 page.
    TooLarge(Incoming),
    Closed,
}

/// How the body is framed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Framing {
    None,
    Length(u64),
    Chunked,
}

struct Head {
    incoming: Incoming,
    consumed: usize,
    framing: Framing,
}

enum Parsed {
    Partial,
    Done(Box<Head>),
    Refused(u16),
    /// CONNECT with no listener: Node drops the socket.
    Closed,
}

/// Node's request methods (`http.METHODS`); llhttp refuses others,
/// lower case included.
const METHODS: [&str; 35] = [
    "ACL",
    "BIND",
    "CHECKOUT",
    "CONNECT",
    "COPY",
    "DELETE",
    "GET",
    "HEAD",
    "LINK",
    "LOCK",
    "M-SEARCH",
    "MERGE",
    "MKACTIVITY",
    "MKCALENDAR",
    "MKCOL",
    "MOVE",
    "NOTIFY",
    "OPTIONS",
    "PATCH",
    "POST",
    "PROPFIND",
    "PROPPATCH",
    "PURGE",
    "PUT",
    "QUERY",
    "REBIND",
    "REPORT",
    "SEARCH",
    "SOURCE",
    "SUBSCRIBE",
    "TRACE",
    "UNBIND",
    "UNLINK",
    "UNLOCK",
    "UNSUBSCRIBE",
];

/// Node takes at most this many header lines (a 1001st is a 431).
const MAX_HEADERS: usize = 1000;

/// Bytes are read as latin1 (Node's `binary` strings).
pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// `method SP+ target SP+ HTTP/1.x` as llhttp reads it.
fn request_line(line: &[u8]) -> Result<(String, String, u8), u16> {
    let space = line.iter().position(|&b| b == b' ').ok_or(400u16)?;
    let method = std::str::from_utf8(&line[..space]).map_err(|_| 400u16)?;
    if !METHODS.contains(&method) {
        return Err(400);
    }
    let rest = &line[space..];
    let rest = &rest[rest.iter().take_while(|&&b| b == b' ').count()..];
    let end = rest.iter().position(|&b| b == b' ').ok_or(400u16)?;
    let target = &rest[..end];
    if target.is_empty() || !target.iter().all(|b| (0x21..=0x7e).contains(b)) {
        return Err(400);
    }
    let rest = &rest[end..];
    let version = &rest[rest.iter().take_while(|&&b| b == b' ').count()..];
    let minor = match version {
        b"HTTP/1.1" => 1,
        b"HTTP/1.0" => 0,
        _ => return Err(400),
    };
    Ok((method.to_owned(), latin1(target), minor))
}

/// The bytes Node counts against its 16 KiB limit in a header line:
/// the name and the value without the separator.
fn counted(line: &[u8]) -> usize {
    match line.iter().position(|&b| b == b':') {
        Some(colon) => {
            let value = &line[colon + 1..];
            let skip = value
                .iter()
                .take_while(|&&b| b == b' ' || b == b'\t')
                .count();
            colon + value.len() - skip
        }
        None => line.len(),
    }
}

/// The head off the front of `buffer`: llhttp's rules (CRLF line ends,
/// known methods, 16 KiB and 1000 header lines, one Content-Length, no
/// Content-Length beside Transfer-Encoding, chunked last).
fn parse_head(buffer: &[u8]) -> Parsed {
    let skip = buffer
        .iter()
        .take_while(|&&b| b == b'\r' || b == b'\n')
        .count();
    let data = &buffer[skip..];
    // The request line, then header lines, to the empty line.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    let mut count = 0usize;
    let mut done = None;
    while let Some(i) = data[start..].iter().position(|&b| b == b'\n') {
        let end = start + i;
        if end == start || data[end - 1] != b'\r' {
            return Parsed::Refused(400);
        }
        let line = (start, end - 1);
        if lines.is_empty() {
            let target = data[start..end - 1]
                .split(|&b| b == b' ')
                .filter(|p| !p.is_empty())
                .nth(1)
                .map_or(0, <[u8]>::len);
            count += target;
        } else if line.0 == line.1 {
            done = Some(end + 1);
            break;
        } else {
            count += counted(&data[line.0..line.1]);
        }
        lines.push(line);
        start = end + 1;
        if count >= HEADER_LIMIT || lines.len() > MAX_HEADERS + 1 {
            return Parsed::Refused(431);
        }
    }
    let Some(end) = done else {
        // A partial line counts as it arrives.
        let partial = &data[start..];
        let more = if lines.is_empty() {
            partial.len()
        } else {
            counted(partial)
        };
        if count + more >= HEADER_LIMIT || buffer.len() > 4 * HEADER_LIMIT {
            return Parsed::Refused(431);
        }
        return Parsed::Partial;
    };
    let (method, target, minor) = match request_line(&data[lines[0].0..lines[0].1]) {
        Ok(parts) => parts,
        Err(code) => return Parsed::Refused(code),
    };
    let area = &data[lines[0].1 + 2..end];
    let mut slots = vec![httparse::EMPTY_HEADER; lines.len()];
    let headers = match httparse::parse_headers(area, &mut slots) {
        Ok(httparse::Status::Complete((_, headers))) => headers,
        _ => return Parsed::Refused(400),
    };
    let headers: Vec<(String, String)> = headers
        .iter()
        .map(|h| (h.name.to_owned(), latin1(h.value)))
        .collect();
    let framing = match framing(&headers) {
        Ok(framing) => framing,
        Err(code) => return Parsed::Refused(code),
    };
    if method == "CONNECT" {
        return Parsed::Closed;
    }
    Parsed::Done(Box::new(Head {
        incoming: Incoming {
            method,
            target,
            headers,
            body: Vec::new(),
            minor,
        },
        consumed: skip + end,
        framing,
    }))
}

fn framing(headers: &[(String, String)]) -> Result<Framing, u16> {
    let mut length = None;
    let mut codings: Vec<String> = Vec::new();
    let mut encoded = false;
    for (name, value) in headers {
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(400);
            }
            length = Some(value.parse::<u64>().map_err(|_| 400u16)?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            encoded = true;
            codings.extend(value.split(',').map(|c| c.trim().to_ascii_lowercase()));
        }
    }
    if encoded {
        let chunked_last = codings.last().is_some_and(|c| c == "chunked");
        let chunked_before = codings[..codings.len().saturating_sub(1)]
            .iter()
            .any(|c| c == "chunked");
        if length.is_some() || !chunked_last || chunked_before {
            return Err(400);
        }
        return Ok(Framing::Chunked);
    }
    Ok(length.map_or(Framing::None, Framing::Length))
}

enum Stop {
    Eof,
    Timeout,
}

async fn read_more(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    by: tokio::time::Instant,
) -> Result<(), Stop> {
    let mut chunk = [0u8; 16 * 1024];
    match tokio::time::timeout_at(by, stream.read(&mut chunk)).await {
        Ok(Ok(0)) | Ok(Err(_)) => Err(Stop::Eof),
        Err(_) => Err(Stop::Timeout),
        Ok(Ok(n)) => {
            buffer.extend_from_slice(&chunk[..n]);
            Ok(())
        }
    }
}

/// Why a body could not be read.
enum BodyError {
    Refused(u16),
    TooLarge,
}

impl From<Stop> for BodyError {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Eof => Self::Refused(400),
            Stop::Timeout => Self::Refused(408),
        }
    }
}

async fn fill(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    want: usize,
    by: tokio::time::Instant,
) -> Result<(), BodyError> {
    while buffer.len() < want {
        read_more(stream, buffer, by).await?;
    }
    Ok(())
}

/// Read `count` bytes and drop them (a body no parser reads).
async fn skip(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    mut count: u64,
    by: tokio::time::Instant,
) -> Result<(), BodyError> {
    loop {
        let take = usize::try_from(count)
            .unwrap_or(usize::MAX)
            .min(buffer.len());
        buffer.drain(..take);
        count -= take as u64;
        if count == 0 {
            return Ok(());
        }
        read_more(stream, buffer, by).await?;
    }
}

/// The end of the CRLF-ended line at the front of `buffer` (its CR),
/// scanning only bytes not seen yet; past `cap` bytes it is `over`.
async fn line_end(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    by: tokio::time::Instant,
    cap: usize,
    over: u16,
) -> Result<usize, BodyError> {
    let mut scanned = 0;
    loop {
        if let Some(i) = buffer[scanned..].iter().position(|&b| b == b'\n') {
            let lf = scanned + i;
            if lf == 0 || buffer[lf - 1] != b'\r' {
                return Err(BodyError::Refused(400));
            }
            if lf - 1 > cap {
                return Err(BodyError::Refused(over));
            }
            return Ok(lf - 1);
        }
        scanned = buffer.len();
        if scanned > cap {
            return Err(BodyError::Refused(over));
        }
        read_more(stream, buffer, by).await?;
    }
}

/// A chunked body: sizes in hex (no spaces, no overflow), extensions up
/// to 16 KiB (Node's 413), trailers within the header limit (431).
async fn read_chunked(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    keep: bool,
    by: tokio::time::Instant,
    body: &mut Vec<u8>,
) -> Result<(), BodyError> {
    loop {
        let end = line_end(stream, buffer, by, HEADER_LIMIT, 413).await?;
        let line = &buffer[..end];
        let digits = &line[..line.iter().position(|&b| b == b';').unwrap_or(line.len())];
        if digits.is_empty() {
            return Err(BodyError::Refused(400));
        }
        let mut size: u64 = 0;
        for &d in digits {
            let v = char::from(d).to_digit(16).ok_or(BodyError::Refused(400))?;
            size = size
                .checked_mul(16)
                .and_then(|s| s.checked_add(u64::from(v)))
                .ok_or(BodyError::Refused(400))?;
        }
        buffer.drain(..end + 2);
        if size == 0 {
            let mut total = 0usize;
            loop {
                let end = line_end(stream, buffer, by, HEADER_LIMIT - total, 431).await?;
                total += end;
                buffer.drain(..end + 2);
                if end == 0 {
                    return Ok(());
                }
                if total >= HEADER_LIMIT {
                    return Err(BodyError::Refused(431));
                }
            }
        }
        if keep {
            let within = (body.len() as u64)
                .checked_add(size)
                .is_some_and(|t| t <= BODY_LIMIT as u64);
            if !within {
                return Err(BodyError::TooLarge);
            }
            let size = size as usize;
            fill(stream, buffer, size + 2, by).await?;
            if &buffer[size..size + 2] != b"\r\n" {
                return Err(BodyError::Refused(400));
            }
            body.extend_from_slice(&buffer[..size]);
            buffer.drain(..size + 2);
        } else {
            skip(stream, buffer, size, by).await?;
            fill(stream, buffer, 2, by).await?;
            if &buffer[..2] != b"\r\n" {
                return Err(BodyError::Refused(400));
            }
            buffer.drain(..2);
        }
    }
}

/// Node's `continueExpression`: `100-continue` as a word.
fn continue_expected(expect: &str) -> bool {
    let lower = expect.to_ascii_lowercase();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    lower.match_indices("100-continue").any(|(i, m)| {
        !word(lower[..i].chars().next_back()) && !word(lower[i + m.len()..].chars().next())
    })
}

/// One request off the connection. `first`: nothing was read on it yet.
async fn read_request(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    timeouts: Timeouts,
    first: bool,
    shutdown: &mut watch::Receiver<bool>,
) -> Read {
    if buffer.is_empty() {
        // Idle: the keep-alive time (the head's time for a new
        // connection); Stop ends it at once.
        let idle = if first {
            timeouts.headers
        } else {
            timeouts.keep_alive
        };
        let mut chunk = [0u8; 16 * 1024];
        tokio::select! {
            read = tokio::time::timeout(idle, stream.read(&mut chunk)) => match read {
                Ok(Ok(n)) if n > 0 => buffer.extend_from_slice(&chunk[..n]),
                _ => return Read::Closed,
            },
            _ = shutdown.wait_for(|stopped| *stopped) => return Read::Closed,
        }
    }
    let begun = tokio::time::Instant::now();
    let request_by = begun + timeouts.request;
    let headers_by = (begun + timeouts.headers).min(request_by);
    let head = loop {
        match parse_head(buffer) {
            Parsed::Done(head) => break head,
            Parsed::Refused(code) => return Read::Refused(code),
            Parsed::Closed => return Read::Closed,
            Parsed::Partial => {}
        }
        match read_more(stream, buffer, headers_by).await {
            Ok(()) => {}
            Err(Stop::Eof) => return Read::Refused(400),
            Err(Stop::Timeout) => return Read::Refused(408),
        }
    };
    let Head {
        mut incoming,
        consumed,
        framing,
    } = *head;
    buffer.drain(..consumed);
    if incoming.minor == 1 {
        if let Some(expect) = incoming.header("expect") {
            if !continue_expected(expect) {
                return Read::Expectation;
            }
            let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
        }
    }
    // body-parser reads a body with a valid media type; others are
    // drained unread.
    let keep = incoming
        .header("content-type")
        .is_some_and(|t| media_typer_type(t).is_some());
    let read = match framing {
        Framing::None => Ok(()),
        Framing::Length(n) if keep => {
            if n > BODY_LIMIT as u64 {
                return Read::TooLarge(incoming);
            }
            let n = n as usize;
            match fill(stream, buffer, n, request_by).await {
                Ok(()) => {
                    incoming.body = buffer.drain(..n).collect();
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        Framing::Length(n) => skip(stream, buffer, n, request_by).await,
        Framing::Chunked => {
            let mut body = Vec::new();
            let read = read_chunked(stream, buffer, keep, request_by, &mut body).await;
            incoming.body = body;
            read
        }
    };
    match read {
        Ok(()) => Read::Request(incoming),
        Err(BodyError::Refused(code)) => Read::Refused(code),
        Err(BodyError::TooLarge) => Read::TooLarge(incoming),
    }
}

/// Close after an answer to a request that was not read to its end:
/// stop writing, then take what the client still sends for a moment, so
/// that it reads the answer before the socket goes away.
async fn close_after(stream: &mut TcpStream) {
    let _ = stream.shutdown().await;
    let until = tokio::time::Instant::now() + Duration::from_millis(500);
    let mut chunk = [0u8; 16 * 1024];
    let mut taken = 0usize;
    while taken < 1 << 20 {
        match tokio::time::timeout_at(until, stream.read(&mut chunk)).await {
            Ok(Ok(n)) if n > 0 => taken += n,
            _ => break,
        }
    }
}

async fn connection(
    mut stream: TcpStream,
    live: Shared,
    mut shutdown: watch::Receiver<bool>,
    notify: Notify,
    timeouts: Timeouts,
) {
    let mut buffer = Vec::new();
    let mut first = true;
    loop {
        if *shutdown.borrow() {
            return;
        }
        let read = read_request(&mut stream, &mut buffer, timeouts, first, &mut shutdown).await;
        first = false;
        let request = match read {
            Read::Request(r) => r,
            Read::Refused(code) => {
                let head = format!(
                    "HTTP/1.1 {code} {}\r\nConnection: close\r\n\r\n",
                    status_text(code)
                );
                let _ = stream.write_all(head.as_bytes()).await;
                close_after(&mut stream).await;
                return;
            }
            Read::Expectation => {
                let head = format!(
                    "HTTP/1.1 417 Expectation Failed\r\nDate: {}\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
                    http_date(SystemTime::now())
                );
                let _ = stream.write_all(head.as_bytes()).await;
                close_after(&mut stream).await;
                return;
            }
            Read::TooLarge(request) => {
                let reply = too_large(&request);
                let head = request.method == "HEAD";
                let _ = stream.write_all(&reply.bytes(head, false)).await;
                close_after(&mut stream).await;
                return;
            }
            Read::Closed => return,
        };
        let answering = Answering::new(&live);
        let reply = answer(&live, &request, &notify).await;
        // A 1xx answer is not final, so the client would wait on it;
        // the connection closes after it.
        let keep =
            request.keep_alive() && !*shutdown.borrow() && !(100..200).contains(&reply.status);
        let head = request.method == "HEAD";
        let written = stream.write_all(&reply.bytes(head, keep)).await;
        drop(answering);
        if written.is_err() || !keep {
            let _ = stream.shutdown().await;
            return;
        }
    }
}

/// Counts one request in [`Live::answering`] while it lives, also when
/// a stop force-closes its connection.
struct Answering(Shared);

impl Answering {
    fn new(live: &Shared) -> Self {
        lock(live).answering += 1;
        Self(live.clone())
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        lock(&self.0).answering -= 1;
    }
}

// ---------------------------------------------------------------------------
// Answers

/// A response before it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Express's `end()` without a length (204 and OPTIONS answers write
    /// their own headers only).
    pub ended: bool,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn set(&mut self, name: &str, value: String) {
        match self
            .headers
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            Some(slot) => slot.1 = value,
            None => self.headers.push((name.into(), value)),
        }
    }

    fn remove(&mut self, name: &str) {
        self.headers.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
    }

    fn bytes(&self, head: bool, keep: bool) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {} {}\r\n", self.status, status_text(self.status));
        for (name, value) in &self.headers {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
        let bodiless =
            self.status == 204 || self.status == 304 || (100..200).contains(&self.status);
        if !bodiless && !self.ended && self.header("content-length").is_none() {
            out.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        // Node's own Date unless the response set one.
        if self.header("date").is_none() {
            out.push_str(&format!("Date: {}\r\n", http_date(SystemTime::now())));
        }
        if keep {
            out.push_str("Connection: keep-alive\r\nKeep-Alive: timeout=5\r\n");
        } else {
            out.push_str("Connection: close\r\n");
        }
        out.push_str("\r\n");
        let mut bytes = out.into_bytes();
        if !head && !bodiless {
            bytes.extend_from_slice(&self.body);
        }
        bytes
    }
}

/// Node's `STATUS_CODES`, `unknown` for others.
pub fn status_text(code: u16) -> &'static str {
    match code {
        418 => "I'm a Teapot",
        425 => "Too Early",
        509 => "Bandwidth Limit Exceeded",
        _ => crate::response::format::status_phrase(code).unwrap_or("unknown"),
    }
}

/// An IMF-fixdate (`Date` header).
pub fn http_date(at: SystemTime) -> String {
    let c = bruno_http::clock::civil(at, 0);
    let secs = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"]
        [(secs.div_euclid(86_400)).rem_euclid(7) as usize];
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][(c.month as usize).saturating_sub(1).min(11)];
    format!(
        "{weekday}, {:02} {month} {} {:02}:{:02}:{:02} GMT",
        c.day, c.year, c.hour, c.minute, c.second
    )
}

/// Express's weak ETag: `W/"<length hex>-<sha1 base64, 27 chars>"`.
pub fn weak_etag(body: &[u8]) -> String {
    use base64::Engine;
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, body);
    let hash = base64::engine::general_purpose::STANDARD.encode(digest.as_ref());
    format!("W/\"{:x}-{}\"", body.len(), &hash[..27])
}

fn ct_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+.^_`|~-".contains(c)
}

/// One `; *name *= *(quoted|token) *` parameter at `at` (the `;`), as
/// the packages' PARAM_REGEXP reads it: where it ends, the lowercased
/// name and the value (unquoted, escapes undone).
fn param_at(
    chars: &[char],
    at: usize,
    quoted: fn(u32) -> bool,
    escaped: fn(u32) -> bool,
) -> Option<(usize, String, String)> {
    let mut i = at;
    if chars.get(i) != Some(&';') {
        return None;
    }
    i += 1;
    let spaces = |i: &mut usize| {
        while chars.get(*i) == Some(&' ') {
            *i += 1;
        }
    };
    spaces(&mut i);
    let name_start = i;
    while chars.get(i).is_some_and(|c| ct_token(*c)) {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let name: String = chars[name_start..i].iter().collect();
    spaces(&mut i);
    if chars.get(i) != Some(&'=') {
        return None;
    }
    i += 1;
    spaces(&mut i);
    let value = if chars.get(i) == Some(&'"') {
        let mut j = i + 1;
        let mut value = String::new();
        loop {
            match chars.get(j) {
                Some('"') => break,
                Some('\\') if chars.get(j + 1).is_some_and(|c| escaped(*c as u32)) => {
                    value.push(chars[j + 1]);
                    j += 2;
                }
                Some(c) if quoted(*c as u32) => {
                    value.push(*c);
                    j += 1;
                }
                _ => return None,
            }
        }
        i = j + 1;
        value
    } else {
        let start = i;
        while chars.get(i).is_some_and(|c| ct_token(*c)) {
            i += 1;
        }
        if i == start {
            return None;
        }
        chars[start..i].iter().collect()
    };
    spaces(&mut i);
    Some((i, name.to_ascii_lowercase(), value))
}

/// The parameters from the `;` at `at` to the end; any other text is
/// "invalid parameter format".
fn params_from(
    chars: &[char],
    mut at: usize,
    quoted: fn(u32) -> bool,
    escaped: fn(u32) -> bool,
) -> Result<BTreeMap<String, String>, String> {
    let mut params = BTreeMap::new();
    while at < chars.len() {
        let (end, name, value) = param_at(chars, at, quoted, escaped)
            .ok_or_else(|| "invalid parameter format".to_owned())?;
        params.insert(name, value);
        at = end;
    }
    Ok(params)
}

/// The `content-type` package's parse, then its format with
/// `charset=utf-8` (Express's `setCharset`): an invalid media type or
/// parameter is an error, as `res.send` throws it.
pub fn with_charset(value: &str) -> Result<String, String> {
    let chars: Vec<char> = value.chars().collect();
    let semi = chars.iter().position(|c| *c == ';');
    let media: String = chars[..semi.unwrap_or(chars.len())].iter().collect();
    let media = media.trim();
    let ok = media.split_once('/').is_some_and(|(t, s)| {
        !t.is_empty() && !s.is_empty() && t.chars().all(ct_token) && s.chars().all(ct_token)
    });
    if !ok {
        return Err("invalid media type".into());
    }
    let mut params = match semi {
        Some(at) => params_from(
            &chars,
            at,
            |c| matches!(c, 0x0b | 0x20 | 0x21 | 0x23..=0x5b | 0x5d..=0x7e | 0x80..=0xff),
            |c| c == 0x0b || (0x20..=0xff).contains(&c),
        )?,
        None => BTreeMap::new(),
    };
    params.insert("charset".into(), "utf-8".into());
    let mut out = media.to_ascii_lowercase();
    for (key, value) in params {
        let shown = if !value.is_empty() && value.chars().all(ct_token) {
            value
        } else {
            let text = value
                .chars()
                .all(|c| matches!(c as u32, 0x0b | 0x20..=0x7e | 0x80..=0xff));
            if !value.is_empty() && !text {
                return Err("invalid parameter value".into());
            }
            format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
        };
        out.push_str(&format!("; {key}={shown}"));
    }
    Ok(out)
}

/// `media-typer`'s parse (type-is): the `type/subtype` of a valid
/// Content-Type, lowercased; body-parser reads no body without one.
pub fn media_typer_type(value: &str) -> Option<String> {
    let chars: Vec<char> = value.chars().collect();
    let semi = chars.iter().position(|c| *c == ';');
    let media: String = chars[..semi.unwrap_or(chars.len())].iter().collect();
    let media = media.trim_matches(' ').to_ascii_lowercase();
    let (t, s) = media.split_once('/')?;
    let part = |p: &str, extra: &str| {
        let mut cs = p.chars();
        cs.next().is_some_and(|c| c.is_ascii_alphanumeric())
            && p.chars().count() <= 127
            && cs.all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    if !part(t, "!#$&^_-") || !part(s, "!#$&^_.+-") {
        return None;
    }
    if let Some(at) = semi {
        params_from(
            &chars,
            at,
            |c| matches!(c, 0x20 | 0x21 | 0x23..=0x5b | 0x5d..=0x7e | 0x80..=0xff),
            |c| (0x20..=0x7e).contains(&c),
        )
        .ok()?;
    }
    Some(media)
}

/// Express's `req.path`.
pub fn request_path(target: &str) -> String {
    let path = if target.starts_with("http://") || target.starts_with("https://") {
        url::Url::parse(target).map_or_else(|_| "/".into(), |u| u.path().to_owned())
    } else {
        target.split(['?', '#']).next().unwrap_or("/").to_owned()
    };
    // mock-server's `normalizePath`.
    let mut p = if path.is_empty() {
        "/".to_owned()
    } else {
        path
    };
    if p.len() > 1 && p.ends_with('/') {
        p.pop();
    }
    p
}

fn query_string(target: &str) -> &str {
    target
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(""))
        .unwrap_or("")
}

/// Express's default query parser (`qs.parse`, see `qs`).
pub fn parse_query(query: &str) -> serde_json::Map<String, serde_json::Value> {
    super::qs::parse(query)
}

/// Node's `req.headers`: lowercased names; repeated headers joined (a
/// few singletons keep the first).
pub fn header_map(headers: &[(String, String)]) -> BTreeMap<String, String> {
    const SINGLE: [&str; 18] = [
        "age",
        "authorization",
        "content-length",
        "content-type",
        "etag",
        "expires",
        "from",
        "host",
        "if-modified-since",
        "if-unmodified-since",
        "last-modified",
        "location",
        "max-forwards",
        "proxy-authorization",
        "referer",
        "retry-after",
        "server",
        "user-agent",
    ];
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        match out.get_mut(&name) {
            Some(_) if SINGLE.contains(&name.as_str()) => {}
            Some(existing) => {
                existing.push_str(if name == "cookie" { "; " } else { ", " });
                existing.push_str(value);
            }
            None => {
                out.insert(name, value.clone());
            }
        }
    }
    out
}

/// `express.json()` then `express.text({ type: '*/*' })`: the parsed body,
/// `{}` without one, or the status of a body that cannot be read.
pub fn parse_body(request: &Incoming) -> Result<rules::Js, (u16, String)> {
    use serde_json::Value;
    let has_body = request.header("transfer-encoding").is_some()
        || request
            .header("content-length")
            .is_some_and(|l| l.trim().parse::<u64>().is_ok());
    let empty = Some(Value::Object(Default::default()));
    if !has_body {
        return Ok(empty);
    }
    let Some(media) = request.header("content-type").and_then(media_typer_type) else {
        return Ok(empty);
    };
    // raw-body's limit counts the inflated bytes.
    let inflate = |reader: &mut dyn std::io::Read, what: &str| {
        let mut out = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(reader, BODY_LIMIT as u64 + 1),
            &mut out,
        )
        .map_err(|_| (400, format!("invalid {what} body")))?;
        if out.len() > BODY_LIMIT {
            return Err((413, TOO_LARGE.to_owned()));
        }
        Ok(out)
    };
    let bytes = match request
        .header("content-encoding")
        .map(|e| e.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("identity") | Some("") => request.body.clone(),
        Some("gzip") => inflate(&mut flate2::read::GzDecoder::new(&request.body[..]), "gzip")?,
        Some("deflate") => inflate(
            &mut flate2::read::ZlibDecoder::new(&request.body[..]),
            "deflate",
        )?,
        Some(other) => return Err((415, format!("unsupported content encoding \"{other}\""))),
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if media == "application/json" {
        // Strict mode: only an empty body is `{}`; blank text is an error.
        if text.is_empty() {
            return Ok(empty);
        }
        let first = text
            .trim_start_matches([' ', '\t', '\n', '\r'])
            .chars()
            .next();
        if !matches!(first, Some('{' | '[')) {
            return Err((
                400,
                format!(
                    "Unexpected token in JSON: {}",
                    text.chars().take(20).collect::<String>()
                ),
            ));
        }
        return serde_json::from_str::<Value>(&text)
            .map(Some)
            .map_err(|e| (400, format!("SyntaxError: {e}")));
    }
    Ok(Some(Value::String(text)))
}

/// The `cors` middleware (origin `*`, the asked method or the default
/// list, the asked headers reflected; `Vary` on every OPTIONS).
fn cors(reply: &mut Reply, request: &Incoming) {
    reply.set("X-Powered-By", "Express".into());
    reply.set("Access-Control-Allow-Origin", "*".into());
    if request.method == "OPTIONS" {
        let headers = header_map(&request.headers);
        let methods = headers
            .get("access-control-request-method")
            .filter(|m| !m.is_empty())
            .map_or_else(|| DEFAULT_CORS_METHODS.to_owned(), Clone::clone);
        reply.set("Access-Control-Allow-Methods", methods);
        reply.set("Vary", "Access-Control-Request-Headers".into());
        if let Some(asked) = headers
            .get("access-control-request-headers")
            .filter(|h| !h.is_empty())
        {
            reply.set("Access-Control-Allow-Headers", asked.clone());
        }
    }
}

const TOO_LARGE: &str = "PayloadTooLargeError: request entity too large";

/// finalhandler's error page (after `cors` ran).
fn error_page(reply: &mut Reply, status: u16, message: &str) {
    reply.status = status;
    reply.set("Content-Security-Policy", "default-src 'none'".into());
    reply.set("X-Content-Type-Options", "nosniff".into());
    reply.set("Content-Type", "text/html; charset=utf-8".into());
    reply.body = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Error</title>\n</head>\n<body>\n<pre>{}</pre>\n</body>\n</html>\n",
        html_escape(message)
    )
    .into_bytes();
}

/// body-parser's 413 for a body over the limit, as Express sends it.
fn too_large(request: &Incoming) -> Reply {
    let mut reply = empty_reply();
    cors(&mut reply, request);
    error_page(&mut reply, 413, TOO_LARGE);
    reply
}

fn empty_reply() -> Reply {
    Reply {
        status: 200,
        headers: Vec::new(),
        body: Vec::new(),
        ended: false,
    }
}

/// Express's `res.send(text)`: the charset, an ETag, a 304 when the
/// client's copy is fresh, no body for 204 and 304.
fn send(reply: &mut Reply, request: &Incoming, text: &str) -> Result<(), String> {
    if reply.header("content-type").is_none() {
        reply.set("Content-Type", "text/html".into());
    }
    let ct = reply.header("content-type").unwrap_or_default().to_owned();
    reply.set("Content-Type", with_charset(&ct)?);
    reply.body = text.as_bytes().to_vec();
    reply.set("Content-Length", reply.body.len().to_string());
    if reply.header("etag").is_none() {
        let tag = weak_etag(&reply.body);
        reply.set("ETag", tag);
    }
    if fresh(request, reply) {
        reply.status = 304;
    }
    if reply.status == 204 || reply.status == 304 {
        reply.remove("Content-Type");
        reply.remove("Content-Length");
        reply.remove("Transfer-Encoding");
        reply.body.clear();
    }
    Ok(())
}

/// Express's `req.fresh`: GET and HEAD only, 2xx or 304.
fn fresh(request: &Incoming, reply: &Reply) -> bool {
    if request.method != "GET" && request.method != "HEAD" {
        return false;
    }
    if !((200..300).contains(&reply.status) || reply.status == 304) {
        return false;
    }
    let Some(none_match) = request.header("if-none-match") else {
        return false;
    };
    if request
        .header("cache-control")
        .is_some_and(|c| c.contains("no-cache"))
    {
        return false;
    }
    if none_match.trim() == "*" {
        return true;
    }
    let strip = |t: &str| t.trim().trim_start_matches("W/").to_owned();
    let Some(tag) = reply.header("etag").map(strip) else {
        return false;
    };
    none_match.split(',').any(|t| strip(t) == tag)
}

fn json_reply(reply: &mut Reply, request: &Incoming, status: u16, value: &serde_json::Value) {
    reply.status = status;
    if reply.header("content-type").is_none() {
        reply.set("Content-Type", "application/json".into());
    }
    let _ = send(reply, request, &value.to_string());
}

/// One request through the mock server: the reply, logged.
pub async fn answer(live: &Shared, request: &Incoming, notify: &Notify) -> Reply {
    let start = Instant::now();
    let mut reply = empty_reply();
    cors(&mut reply, request);
    let body = match parse_body(request) {
        Ok(body) => body,
        Err((status, message)) => {
            error_page(&mut reply, status, &message);
            return reply;
        }
    };
    let path = request_path(&request.target);
    let method = request.method.to_uppercase();
    let route_key = format!("{method} {path}");
    let decided = {
        let live = lock(live);
        let matches = routes::find_matches(&live.routes, &method, &path);
        if matches.is_empty() {
            Decision::NoRoute(live.available())
        } else {
            let context_of = |params: &BTreeMap<String, String>| Context {
                headers: header_map(&request.headers),
                query: parse_query(query_string(&request.target)),
                body: body.clone(),
                path: params.clone(),
            };
            let contexts: Vec<Context> = matches.iter().map(|m| context_of(&m.params)).collect();
            let entries: Vec<(&rules::Candidate, &Context)> = matches
                .iter()
                .zip(&contexts)
                .flat_map(|(m, ctx)| m.candidates.iter().map(move |c| (c, ctx)))
                .collect();
            let (selected, mut trace) = rules::evaluate_candidates(&entries);
            trace.route_key = route_key.clone();
            match selected {
                Some(candidate) => {
                    Decision::Serve(Box::new((candidate.clone(), trace, live.delay)))
                }
                None => Decision::NoRule(trace, live.available()),
            }
        }
    };
    let entry = |matched: bool, name: Option<String>, trace: Option<Trace>, status: i64| LogEntry {
        uid: String::new(),
        timestamp: SystemTime::now(),
        method: request.method.clone(),
        path: path.clone(),
        matched,
        matched_name: name,
        matched_uid: None,
        trace,
        status,
        error: None,
        delay: 0,
        duration: 0,
    };
    let options = method == "OPTIONS";
    let log = |e: LogEntry| {
        lock(live).push(e);
        notify();
    };
    let options_trace = match &decided {
        Decision::NoRoute(_) if options => Some(None),
        Decision::NoRule(trace, _) if options => {
            let mut trace = trace.clone();
            trace.failure_reason = None;
            Some(Some(trace))
        }
        _ => None,
    };
    if let Some(trace) = options_trace {
        let preflight = request.header("origin").is_some()
            && request.header("access-control-request-method").is_some();
        let name = if preflight {
            "CORS preflight"
        } else {
            "Automatic OPTIONS response"
        };
        let mut e = entry(true, Some(name.into()), trace, 204);
        e.duration = start.elapsed().as_millis() as u64;
        log(e);
        reply.status = 204;
        reply.set("Content-Length", "0".into());
        reply.ended = true;
        return reply;
    }
    match decided {
        Decision::NoRoute(available) => {
            let trace = Trace {
                route_key,
                failure_reason: Some("no_route"),
                available_routes: available.clone(),
                ..Default::default()
            };
            let mut e = entry(false, None, Some(trace), 404);
            e.duration = start.elapsed().as_millis() as u64;
            log(e);
            json_reply(
                &mut reply,
                request,
                404,
                &serde_json::json!({
                    "error": "No mock response found",
                    "method": request.method,
                    "path": path,
                    "hint": "Create a mock response for this route",
                    "availableRoutes": available,
                }),
            );
            reply
        }
        Decision::NoRule(trace, available) => {
            let mut e = entry(false, None, Some(trace), 404);
            e.duration = start.elapsed().as_millis() as u64;
            log(e);
            json_reply(
                &mut reply,
                request,
                404,
                &serde_json::json!({
                    "error": "No matching mock response",
                    "method": request.method,
                    "path": path,
                    "hint": "Add or adjust mock response rules for this route",
                    "availableRoutes": available,
                }),
            );
            reply
        }
        Decision::Serve(boxed) => {
            let (candidate, trace, delay) = *boxed;
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            let status = candidate.response.status;
            let mut e = entry(
                true,
                Some(candidate.response_name.clone()),
                Some(trace),
                status,
            );
            e.matched_uid = Some(candidate.response_uid.clone()).filter(|u| !u.is_empty());
            e.delay = delay;
            match serve_response(&mut reply, request, &candidate.response) {
                Ok(()) => {}
                Err(message) => {
                    e.status = 500;
                    e.error = Some(message.clone());
                    reply = empty_reply();
                    cors(&mut reply, request);
                    json_reply(
                        &mut reply,
                        request,
                        500,
                        &serde_json::json!({ "error": message }),
                    );
                }
            }
            e.duration = start.elapsed().as_millis() as u64;
            log(e);
            reply
        }
    }
}

enum Decision {
    NoRoute(Vec<String>),
    NoRule(Trace, Vec<String>),
    Serve(Box<(rules::Candidate, Trace, u64)>),
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// mock-server's `sendResponse`.
fn serve_response(
    reply: &mut Reply,
    request: &Incoming,
    response: &routes::Served,
) -> Result<(), String> {
    if !(100..=999).contains(&response.status) {
        return Err(format!("Invalid status code: {}", response.status));
    }
    reply.status = response.status as u16;
    for (name, value) in &response.headers {
        if name.is_empty() || value.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "transfer-encoding" | "content-length" | "content-encoding" | "connection"
        ) {
            continue;
        }
        if http::HeaderName::from_bytes(name.as_bytes()).is_err() {
            return Err(format!(
                "Header name must be a valid HTTP token [\"{name}\"]"
            ));
        }
        // Node's checkInvalidHeaderChar: tab, visible ASCII and latin1.
        if !value
            .chars()
            .all(|c| matches!(c as u32, 0x09 | 0x20..=0x7e | 0x80..=0xff))
        {
            return Err(format!("Invalid character in header content [\"{name}\"]"));
        }
        reply.set(name, value.clone());
    }
    if reply.header("content-type").is_none() {
        let kind = match response.body_type.as_str() {
            "json" => "application/json",
            "xml" => "application/xml",
            "html" => "text/html",
            _ => "text/plain",
        };
        reply.set("content-type", kind.into());
    }
    if reply.status == 204 {
        reply.ended = true;
        return Ok(());
    }
    send(reply, request, &response.content)
}

// ---------------------------------------------------------------------------
// Try

/// What the mock answered to Try (`tryMockRequest`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TryResult {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub url: String,
}

/// Send a Try request: `localhost` goes to 127.0.0.1, 30 s at most.
pub async fn try_request(request: routes::TryRequest) -> Result<TryResult, String> {
    let mut url = url::Url::parse(&request.url).map_err(|_| "Invalid try URL".to_owned())?;
    if url.host_str() == Some("localhost") {
        let _ = url.set_host(Some(LOCALHOST));
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let method = reqwest::Method::from_bytes(request.method.to_uppercase().as_bytes())
        .map_err(|e| e.to_string())?;
    let mut builder = client.request(method, url);
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    let response = builder.send().await.map_err(|e| {
        if e.is_timeout() {
            "Try request timed out".to_owned()
        } else {
            e.to_string()
        }
    })?;
    let status = response.status();
    let headers = response
        .headers()
        .iter()
        .map(|(n, v)| {
            (
                n.as_str().to_owned(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let body = response.text().await.map_err(|e| e.to_string())?;
    Ok(TryResult {
        status: status.as_u16(),
        status_text: status_text(status.as_u16()).into(),
        headers,
        body,
        url: request.url,
    })
}

//! Bruno's Devtools (`components/Devtools`): the Console with every
//! script's `console.*` lines, the Network list of every request sent, and
//! the Performance cards. The engine and the timeline recorder write into
//! one app-wide store; the panel reads it.

mod perf;
mod ui;

use crate::response::timeline::Exchange;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

pub use perf::mark_start;
pub use ui::Panel;
#[cfg(test)]
use ui::Tab;

/// Bruno keeps the last 1000 console lines (`MAX_LOGS`).
pub const MAX_LOGS: usize = 1000;
/// The Network list keeps the most recent requests.
pub const MAX_REQUESTS: usize = 500;
/// Request and response bodies kept for the Network list; older entries
/// keep their metadata only.
const KEPT_BODY_BYTES: usize = 64 * 1024 * 1024;

/// A console method, in the order of Bruno's "Filter by Type" list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    Info,
    Warn,
    Error,
    Debug,
    Log,
}

impl Level {
    pub const ALL: [Level; 5] = [
        Level::Info,
        Level::Warn,
        Level::Error,
        Level::Debug,
        Level::Log,
    ];

    pub fn parse(name: &str) -> Self {
        match name {
            "info" => Level::Info,
            "warn" => Level::Warn,
            "error" => Level::Error,
            "debug" => Level::Debug,
            _ => Level::Log,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
            Level::Debug => "debug",
            Level::Log => "log",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub id: u64,
    pub level: Level,
    pub text: String,
    pub at: SystemTime,
}

/// What the Devtools show; `generation` grows with every change.
#[derive(Default)]
pub struct Store {
    pub logs: VecDeque<Arc<LogEntry>>,
    pub requests: VecDeque<Arc<Exchange>>,
    next: u64,
    pub generation: u64,
}

impl Store {
    pub fn log(&mut self, level: Level, text: String, at: SystemTime) {
        self.next += 1;
        self.logs.push_back(Arc::new(LogEntry {
            id: self.next,
            level,
            text,
            at,
        }));
        while self.logs.len() > MAX_LOGS {
            self.logs.pop_front();
        }
        self.generation += 1;
    }

    pub fn request(&mut self, exchange: Arc<Exchange>) {
        self.requests.push_back(exchange);
        while self.requests.len() > MAX_REQUESTS {
            self.requests.pop_front();
        }
        // Older bodies go first once the budget is spent.
        let mut kept = 0usize;
        for entry in self.requests.iter_mut().rev() {
            let size = entry.body.len() + entry.response.as_ref().map_or(0, |r| r.body.len());
            if kept + size > KEPT_BODY_BYTES && size > 0 {
                let mut light = (**entry).clone();
                light.body = Arc::from(&[][..]);
                if let Some(answer) = &mut light.response {
                    answer.body = Arc::from(&[][..]);
                }
                *entry = Arc::new(light);
            } else {
                kept += size;
            }
        }
        self.generation += 1;
    }

    pub fn clear_logs(&mut self) {
        self.logs.clear();
        self.generation += 1;
    }

    pub fn clear_requests(&mut self) {
        self.requests.clear();
        self.generation += 1;
    }

    /// Lines per level, for the filter's counts.
    pub fn counts(&self) -> [usize; 5] {
        let mut counts = [0; 5];
        for entry in &self.logs {
            counts[Level::ALL
                .iter()
                .position(|l| *l == entry.level)
                .unwrap_or(4)] += 1;
        }
        counts
    }

    /// Error lines, for the status bar's "Dev Tools" badge.
    pub fn errors(&self) -> usize {
        self.logs.iter().filter(|e| e.level == Level::Error).count()
    }
}

/// The app-wide store.
pub fn store() -> std::sync::MutexGuard<'static, Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Record a script's console lines: `levels` pairs each line with its
/// method and time in milliseconds since the epoch.
pub fn script_logs(logs: &[String], levels: &[(String, u64)]) {
    let mut store = store();
    for (i, text) in logs.iter().enumerate() {
        let (level, at) = match levels.get(i) {
            Some((level, ms)) => (
                Level::parse(level),
                SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(*ms),
            ),
            None => (Level::Log, SystemTime::now()),
        };
        store.log(level, text.clone(), at);
    }
}

/// Whether `newest`, the id of the newest line shown, is newer than
/// `last`, which it then becomes: the console scrolls down when it is.
pub fn arrived(last: &mut Option<u64>, newest: Option<u64>) -> bool {
    let newer = newest > *last;
    *last = newest;
    newer
}

/// Record requests that went out (or failed), for the Network list.
pub fn requests(exchanges: &[Arc<Exchange>]) {
    let mut store = store();
    for exchange in exchanges {
        store.request(exchange.clone());
    }
}

/// A Network column, in Bruno's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Method,
    Status,
    Domain,
    Path,
    Time,
    Duration,
    Size,
}

impl Column {
    pub const ALL: [Column; 7] = [
        Column::Method,
        Column::Status,
        Column::Domain,
        Column::Path,
        Column::Time,
        Column::Duration,
        Column::Size,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Column::Method => "Method",
            Column::Status => "Status",
            Column::Domain => "Domain",
            Column::Path => "Path",
            Column::Time => "Time",
            Column::Duration => "Duration",
            Column::Size => "Size",
        }
    }

    pub fn width(self) -> f32 {
        match self {
            Column::Method => 80.,
            Column::Status => 70.,
            Column::Domain => 180.,
            Column::Path => 300.,
            Column::Time => 110.,
            Column::Duration => 100.,
            Column::Size => 80.,
        }
    }

    pub fn right(self) -> bool {
        matches!(self, Column::Duration | Column::Size)
    }
}

/// The methods of Bruno's "Filter by Method" list; requests with other
/// methods are filtered out, as in Bruno.
pub const METHODS: [&str; 7] = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];

pub fn domain(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| url.to_owned())
}

pub fn path(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => {
            let mut out = u.path().to_owned();
            // As `new URL(…).search`, a bare `?` is no query.
            if let Some(query) = u.query().filter(|q| !q.is_empty()) {
                out.push('?');
                out.push_str(query);
            }
            out
        }
        Err(_) => url.to_owned(),
    }
}

/// JavaScript's `Number.prototype.toFixed` for a finite `x` ≥ 0: a value
/// exactly halfway rounds up, where Rust's formatting rounds to even.
pub fn to_fixed(x: f64, digits: usize) -> String {
    let plain = format!("{x:.digits$}");
    // A tie ends in exactly one 5 after `digits` places, so a longer exact
    // expansion shows that 5 followed by zeros only.
    let long = format!("{x:.*}", digits + 40);
    let tail = &long[long.len() - 40..];
    if !(tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0')) {
        return plain;
    }
    let mut kept: Vec<u8> = long[..long.len() - 40].bytes().collect();
    // Round the kept digits up, carrying through 9s (and past the point).
    let mut i = kept.len();
    loop {
        if i == 0 {
            kept.insert(0, b'1');
            break;
        }
        i -= 1;
        match kept[i] {
            b'.' => continue,
            b'9' => kept[i] = b'0',
            digit => {
                kept[i] = digit + 1;
                break;
            }
        }
    }
    let mut out = String::from_utf8(kept).unwrap_or(plain);
    if out.ends_with('.') {
        out.pop();
    }
    out
}

/// Bruno's `formatSize`.
pub fn size_text(size: usize) -> String {
    if size == 0 {
        "-".into()
    } else if size < 1024 {
        format!("{size}B")
    } else if size < 1024 * 1024 {
        format!("{}KB", to_fixed(size as f64 / 1024., 1))
    } else {
        format!("{}MB", to_fixed(size as f64 / (1024. * 1024.), 1))
    }
}

/// Bruno's `formatDuration`.
pub fn duration_text(ms: f64) -> String {
    let rounded = (ms + 0.5).floor();
    if rounded < 1000. {
        format!("{rounded}ms")
    } else {
        format!("{}s", to_fixed(rounded / 1000., 2))
    }
}

fn duration_ms(entry: &Exchange) -> f64 {
    entry
        .response
        .as_ref()
        .and_then(|r| r.elapsed)
        .map_or(0., |d| d.as_secs_f64() * 1000.)
}

fn status(entry: &Exchange) -> u16 {
    entry.response.as_ref().map_or(0, |r| r.status)
}

fn size(entry: &Exchange) -> usize {
    entry.response.as_ref().map_or(0, |r| r.size)
}

/// Bruno's `sortRequests`: stable, ascending or descending.
pub fn sort(requests: &mut [Arc<Exchange>], column: Column, ascending: bool) {
    use std::cmp::Ordering;
    requests.sort_by(|a, b| {
        let order = match column {
            Column::Method => a.method.to_uppercase().cmp(&b.method.to_uppercase()),
            Column::Status => status(a).cmp(&status(b)),
            Column::Domain => domain(&a.url).cmp(&domain(&b.url)),
            Column::Path => path(&a.url).cmp(&path(&b.url)),
            Column::Time => a.at.cmp(&b.at),
            Column::Duration => duration_ms(a)
                .partial_cmp(&duration_ms(b))
                .unwrap_or(Ordering::Equal),
            Column::Size => size(a).cmp(&size(b)),
        };
        if ascending {
            order
        } else {
            order.reverse()
        }
    });
}

/// The next sort after a click on `column`: ascending, descending, none.
pub fn next_sort(current: Option<(Column, bool)>, column: Column) -> Option<(Column, bool)> {
    match current {
        Some((c, true)) if c == column => Some((column, false)),
        Some((c, false)) if c == column => None,
        _ => Some((column, true)),
    }
}

/// The filter trigger's text: "All" or "shown/total".
pub fn filter_summary(enabled: &[bool]) -> String {
    let on = enabled.iter().filter(|e| **e).count();
    if on == enabled.len() {
        "All".into()
    } else {
        format!("{on}/{}", enabled.len())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod devtools_qa_tests;

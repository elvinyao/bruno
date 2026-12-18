//! An optional record of one execution, for Bruno's Timeline: the network
//! log of every hop, the request that reached the server and the response
//! it returned. Recording costs nothing unless [`crate::Request::trace`] is set.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The most request body bytes a trace keeps.
pub const BODY_BYTES: usize = 1024 * 1024;
/// The most request body bytes the network log's data line shows.
pub const LOG_BYTES: usize = 64 * 1024;

/// The kinds of Bruno's network log lines; each has its own colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    /// A rule between hops.
    Separator,
    Info,
    /// The request line.
    Request,
    RequestData,
    RequestHeader,
    /// The status line.
    Response,
    ResponseHeader,
    Tls,
    Timing,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub kind: LogKind,
    pub message: String,
}

/// The request as it went out on its last hop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// At most [`BODY_BYTES`] of the body.
    pub body: Arc<[u8]>,
}

/// The final response's head; its body is the caller's [`crate::Response`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    pub status: u16,
    /// The HTTP version as Bruno writes it: "1.0", "1.1" or "2.0".
    pub version: String,
    pub headers: Vec<(String, String)>,
    /// From the start of the execution to the end of the body.
    pub elapsed: Duration,
}

#[derive(Clone, Debug, Default)]
pub struct TraceData {
    /// When the execution started.
    pub started: Option<SystemTime>,
    pub log: Vec<LogLine>,
    pub sent: Option<Sent>,
    pub received: Option<Received>,
}

/// A shared recorder. Clones write to the same record.
#[derive(Clone, Default)]
pub struct Trace(Arc<Mutex<TraceData>>);

impl Trace {
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy of what has been recorded so far.
    pub fn snapshot(&self) -> TraceData {
        self.lock().clone()
    }

    /// What has been recorded, leaving the record empty.
    pub fn take(&self) -> TraceData {
        std::mem::take(&mut *self.lock())
    }

    pub fn push(&self, kind: LogKind, message: impl Into<String>) {
        self.lock().log.push(LogLine {
            kind,
            message: message.into(),
        });
    }

    pub(crate) fn update(&self, change: impl FnOnce(&mut TraceData)) {
        change(&mut self.lock());
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, TraceData> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Bruno's `Date.toISOString()`: UTC with milliseconds.
pub fn iso8601(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs();
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60,
        since.subsec_millis()
    )
}

/// Bruno's version text for its status line: "HTTP/{version}".
pub(crate) fn version_text(version: reqwest::Version) -> &'static str {
    match version {
        reqwest::Version::HTTP_09 => "0.9",
        reqwest::Version::HTTP_10 => "1.0",
        reqwest::Version::HTTP_2 => "2.0",
        reqwest::Version::HTTP_3 => "3.0",
        _ => "1.1",
    }
}

/// Header pairs with lossy UTF-8 values.
/// Header names and values as text.
pub fn header_list(headers: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates_match_javascript() {
        assert_eq!(iso8601(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        let at = UNIX_EPOCH + Duration::from_millis(1_766_016_000_123);
        assert_eq!(iso8601(at), "2025-12-18T00:00:00.123Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400 + 3_661);
        assert_eq!(iso8601(leap), "2000-02-29T01:01:01.000Z");
    }

    #[test]
    fn clones_share_one_record() {
        let trace = Trace::new();
        trace.clone().push(LogKind::Info, "a");
        assert_eq!(trace.snapshot().log[0].message, "a");
    }
}

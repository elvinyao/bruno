//! The Performance tab's figures for this process (Bruno's
//! `renderer:start-system-monitoring`, sampled every two seconds).

use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Percent of one core over the last interval.
    pub cpu: f64,
    /// Resident memory in bytes.
    pub memory: u64,
    /// Seconds since the app started.
    pub uptime: f64,
    pub pid: u32,
}

fn started() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Note the app's start time (call once at launch).
pub fn mark_start() {
    started();
}

#[derive(Default)]
pub struct Monitor {
    last: Option<(Instant, u64)>,
    sample: Sample,
    at: Option<Instant>,
}

/// CPU ticks (user + system) and resident pages, where the OS tells.
fn read_proc() -> Option<(u64, u64)> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        // Fields after the parenthesised command name.
        let rest = &stat[stat.rfind(')')? + 2..];
        let fields: Vec<&str> = rest.split_whitespace().collect();
        let utime: u64 = fields.get(11)?.parse().ok()?;
        let stime: u64 = fields.get(12)?.parse().ok()?;
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        Some((utime + stime, pages))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

impl Monitor {
    /// The latest sample, taken again once [`INTERVAL`] has passed.
    pub fn sample(&mut self) -> Sample {
        let now = Instant::now();
        if self.at.is_some_and(|at| now - at < INTERVAL) {
            return self.sample;
        }
        self.at = Some(now);
        let mut sample = Sample {
            uptime: (now - started()).as_secs_f64(),
            pid: std::process::id(),
            ..self.sample
        };
        if let Some((ticks, pages)) = read_proc() {
            sample.memory = pages * 4096;
            if let Some((at, before)) = self.last {
                let seconds = (now - at).as_secs_f64();
                if seconds > 0. {
                    // Linux reports in USER_HZ, 100 on every common build.
                    sample.cpu = (ticks.saturating_sub(before) as f64 / 100.) / seconds * 100.;
                }
            }
            self.last = Some((now, ticks));
        }
        self.sample = sample;
        sample
    }
}

/// Bruno's `formatBytes`.
pub fn bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 Bytes".into();
    }
    const SIZES: [&str; 4] = ["Bytes", "KB", "MB", "GB"];
    let i = ((bytes as f64).ln() / 1024f64.ln()).floor() as usize;
    let i = i.min(SIZES.len() - 1);
    let value = bytes as f64 / 1024f64.powi(i as i32);
    // `parseFloat(x.toFixed(2))` drops trailing zeros.
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} {}", SIZES[i])
}

/// Bruno's `formatUptime`.
pub fn uptime(seconds: f64) -> String {
    let total = seconds.max(0.) as u64;
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

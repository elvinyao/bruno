//! Preferences > Proxy > System: the read-only System Proxy panel. As
//! Bruno's `getSystemProxy`, proxy environment variables come first and
//! the operating system's settings fill the rest. On Windows those are the
//! Internet Options and the user's environment in the registry, read with
//! `reg query`; elsewhere only the environment is read (decision D38).
use crate::theme::*;
use eframe::egui::{self, *};
use std::{
    sync::mpsc::{channel, Receiver},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemProxy {
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub no_proxy: Option<String>,
    pub pac_url: Option<String>,
    pub source: String,
}

/// Bruno's `normalizeProxyUrl`: `http://` when no scheme is given.
pub fn normalize_proxy_url(proxy: &str) -> String {
    let scheme = proxy.split_once("://").is_some_and(|(scheme, _)| {
        let mut chars = scheme.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    if proxy.is_empty() || scheme {
        proxy.to_owned()
    } else {
        format!("http://{proxy}")
    }
}

/// Bruno's `normalizeNoProxy`: entries split on `;`, `,` or white space,
/// joined with commas.
pub fn normalize_no_proxy(no_proxy: &str) -> Option<String> {
    let joined = no_proxy
        .split(|c: char| c == ';' || c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    (!joined.is_empty()).then_some(joined)
}

/// Bruno's `getEnvironmentVariables`, reading names through `get`.
pub fn from_environment(get: impl Fn(&str) -> Option<String>) -> SystemProxy {
    let first = |names: &[&str]| {
        names
            .iter()
            .filter_map(|name| get(name))
            .find(|value| !value.is_empty())
    };
    let http = first(&["http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"]);
    let https = first(&["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"]);
    SystemProxy {
        http_proxy: http.map(|p| normalize_proxy_url(&p)),
        https_proxy: https.map(|p| normalize_proxy_url(&p)),
        no_proxy: first(&["no_proxy", "NO_PROXY"]).and_then(|p| normalize_no_proxy(&p)),
        pac_url: None,
        source: "environment".into(),
    }
}

/// Bruno's `getSystemProxy`: environment values win, the system fills
/// what is left, and the source names both when the environment has a
/// proxy. Without system settings, the environment alone.
pub fn merge(environment: SystemProxy, system: Option<SystemProxy>) -> SystemProxy {
    let Some(system) = system else {
        return environment;
    };
    let has_environment = environment.http_proxy.is_some() || environment.https_proxy.is_some();
    SystemProxy {
        http_proxy: environment.http_proxy.or(system.http_proxy),
        https_proxy: environment.https_proxy.or(system.https_proxy),
        no_proxy: environment.no_proxy.or(system.no_proxy),
        pac_url: system.pac_url,
        source: if has_environment {
            format!("{} + environment", system.source)
        } else {
            system.source
        },
    }
}

/// The value after `name  REG_xx  ` on a `reg query` line.
#[cfg_attr(not(windows), allow(dead_code))]
fn reg_value<'a>(line: &'a str, name: &str, kind: &str) -> Option<&'a str> {
    let (found, rest) = line.trim().split_once(char::is_whitespace)?;
    if !found.eq_ignore_ascii_case(name) {
        return None;
    }
    let value = rest.trim_start().strip_prefix(kind)?;
    if !value.is_empty() && !value.starts_with(char::is_whitespace) {
        return None;
    }
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

/// Bruno's `parseProxyString`: one proxy for all, or `http=…;https=…`.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_proxy_server(server: &str, bypass: Option<&str>) -> SystemProxy {
    let (mut http, mut https) = (None, None);
    if server.contains('=') {
        for part in server.split(';') {
            let mut it = part.split('=');
            let (Some(proto), Some(value)) = (it.next(), it.next()) else {
                continue;
            };
            if proto.is_empty() || value.is_empty() {
                continue;
            }
            match proto {
                "http" => http = Some(normalize_proxy_url(value)),
                "https" => https = Some(normalize_proxy_url(value)),
                _ => {}
            }
        }
    } else {
        let proxy = normalize_proxy_url(server);
        http = Some(proxy.clone());
        https = Some(proxy);
    }
    SystemProxy {
        http_proxy: http,
        https_proxy: https,
        no_proxy: bypass
            .filter(|b| *b != "(none)")
            .and_then(normalize_no_proxy),
        pac_url: None,
        source: "windows-system".into(),
    }
}

/// Bruno's `getInternetOptions`: `reg query` of the user's Internet
/// Settings. A PAC address counts even without a manual proxy.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_internet_options(output: &str) -> Option<SystemProxy> {
    let (mut enabled, mut server, mut bypass, mut pac) = (false, None, None, None);
    for line in output.lines() {
        if let Some(v) = reg_value(line, "ProxyEnable", "REG_DWORD") {
            enabled = v == "0x1" || v == "1";
        }
        server = reg_value(line, "ProxyServer", "REG_SZ").or(server);
        bypass = reg_value(line, "ProxyOverride", "REG_SZ").or(bypass);
        pac = reg_value(line, "AutoConfigURL", "REG_SZ").or(pac);
    }
    let manual = server
        .filter(|_| enabled)
        .map(|server| parse_proxy_server(server, bypass));
    if let Some(pac) = pac {
        let mut config = manual.unwrap_or(SystemProxy {
            source: "windows-system".into(),
            ..Default::default()
        });
        config.pac_url = Some(pac.to_owned());
        return Some(config);
    }
    manual
}

/// Bruno's `getUserEnvironmentProxy`: HTTP(S)_PROXY and NO_PROXY in the
/// user's registry environment.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_registry_environment(output: &str) -> Option<SystemProxy> {
    let (mut http, mut https, mut no) = (None, None, None);
    for line in output.lines() {
        http = reg_value(line, "HTTP_PROXY", "REG_SZ").or(http);
        https = reg_value(line, "HTTPS_PROXY", "REG_SZ").or(https);
        no = reg_value(line, "NO_PROXY", "REG_SZ").or(no);
    }
    (http.is_some() || https.is_some()).then(|| SystemProxy {
        http_proxy: http.map(normalize_proxy_url),
        https_proxy: https.map(normalize_proxy_url),
        no_proxy: no.and_then(normalize_no_proxy),
        pac_url: None,
        source: "windows-system".into(),
    })
}

#[cfg(windows)]
fn reg_query(key: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // By full path, so a `reg.exe` in the working folder or on PATH is
    // never run in its place.
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let reg = std::path::Path::new(&root).join("System32").join("reg.exe");
    let output = std::process::Command::new(reg)
        .args(["query", key])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The operating system's own proxy settings, where the port reads them.
fn system() -> Option<SystemProxy> {
    #[cfg(windows)]
    {
        reg_query(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings")
            .and_then(|out| parse_internet_options(&out))
            .or_else(|| {
                reg_query(r"HKCU\Environment").and_then(|out| parse_registry_environment(&out))
            })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// A proxy URL as the panel shows it: the password of `user:pass@` is
/// replaced with `****`, so it never shows on screen.
pub fn mask_password(value: &str) -> String {
    let Some((scheme, rest)) = value.split_once("://") else {
        return value.to_owned();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let Some(at) = rest[..authority_end].rfind('@') else {
        return value.to_owned();
    };
    match rest[..at].split_once(':') {
        Some((user, _)) => format!("{scheme}://{user}:****{}", &rest[at..]),
        None => value.to_owned(),
    }
}

/// Reads the panel's values. Blocking: run it off the UI thread.
pub fn detect() -> SystemProxy {
    merge(from_environment(|name| std::env::var(name).ok()), system())
}

/// Bruno's `formatProxyTimestamp`: `27 Dec 2026, 09:05 PM` in local time
/// (UTC on Windows, where the port has no time zone source).
pub fn format_timestamp(at: SystemTime) -> String {
    let ms = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    #[cfg(unix)]
    let offset = crate::wsops::local_offset(ms);
    #[cfg(not(unix))]
    let offset = 0;
    format_at(ms, offset)
}

pub fn format_at(ms: u64, offset: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let secs = i64::try_from(ms / 1000).unwrap_or(i64::MAX);
    let local = u64::try_from(secs.saturating_add(offset)).unwrap_or(0);
    let (y, m, d) = crate::workspaces::civil(local * 1000);
    let day = local % 86_400;
    let (hour, minute) = (day / 3600, (day / 60) % 60);
    let (h12, half) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    let month = MONTHS[(m as usize).clamp(1, 12) - 1];
    format!("{d:02} {month} {y}, {h12:02}:{minute:02} {half}")
}

/// The panel's state: the values, whether a read is running and when the
/// last one finished.
#[derive(Default)]
pub struct Panel {
    values: Option<SystemProxy>,
    error: Option<String>,
    refreshed: Option<SystemTime>,
    pending: Option<Receiver<SystemProxy>>,
}

impl Panel {
    pub fn fetching(&self) -> bool {
        self.pending.is_some()
    }

    fn fetch(&mut self, ctx: &Context) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.error = None;
        let spawned = std::thread::Builder::new()
            .name("system-proxy".into())
            .spawn(move || {
                let _ = tx.send(detect());
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.pending = Some(rx),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(values) => {
                self.values = Some(values);
                self.refreshed = Some(SystemTime::now());
                self.pending = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.error = Some("The system proxy could not be read".into());
                self.pending = None;
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        // Bruno reads once on mount and keeps the values until Refresh.
        if self.values.is_none() && self.pending.is_none() && self.error.is_none() {
            self.fetch(ui.ctx());
        }
        self.poll(ui.ctx());
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.label(RichText::new("System Proxy").size(12.).color(ink()));
            if self.fetching() {
                ui.add(egui::Spinner::new().size(14.));
            }
        });
        ui.label(
            RichText::new("Below values are sourced from your system proxy settings.")
                .small()
                .color(muted()),
        );
        ui.add_space(8.);
        if let Some(error) = &self.error {
            Frame::new()
                .fill(red().gamma_multiply(0.12))
                .corner_radius(4)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("Error loading system proxy settings: {error}"))
                            .small()
                            .color(red()),
                    );
                });
            ui.add_space(6.);
        }
        let values = self.values.clone().unwrap_or_default();
        if !values.source.is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Proxy source:")
                        .small()
                        .strong()
                        .color(muted()),
                );
                ui.label(RichText::new(&values.source).small().strong().color(ink()));
            });
            ui.add_space(6.);
        }
        ui.label(
            RichText::new(
                "These values cannot be directly updated in Bruno. Please refer to your OS documentation to update these.",
            )
            .small()
            .color(muted()),
        );
        ui.add_space(8.);
        Grid::new("system-proxy-values")
            .num_columns(2)
            .spacing([16., 4.])
            .show(ui, |ui| {
                for (label, value) in [
                    ("http_proxy", &values.http_proxy),
                    ("https_proxy", &values.https_proxy),
                    ("no_proxy", &values.no_proxy),
                    ("pac_url", &values.pac_url),
                ] {
                    ui.label(RichText::new(label).color(muted()));
                    ui.label(value.as_deref().map_or_else(|| "-".into(), mask_password));
                    ui.end_row();
                }
            });
        ui.add_space(8.);
        ui.horizontal(|ui| {
            if refresh_link(ui, "Refresh").clicked() && !self.fetching() {
                self.fetch(ui.ctx());
            }
            if let Some(at) = self.refreshed {
                ui.label(
                    RichText::new(format!("Last refreshed: {}", format_timestamp(at)))
                        .small()
                        .color(muted()),
                );
            }
        });
    }
}

/// Bruno's text link with a refresh icon ("Refresh", PAC "Refetch").
pub fn refresh_link(ui: &mut Ui, label: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(13.), accent());
    let size = vec2(18. + galley.size().x, galley.size().y.max(16.));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    Icon::Refresh.paint(ui, rect.left_center() + vec2(7., 0.), 14., accent());
    let text = rect.left_top() + vec2(18., (rect.height() - galley.size().y) / 2.);
    if response.hovered() {
        let y = text.y + galley.size().y;
        ui.painter().hline(
            text.x..=text.x + galley.size().x,
            y,
            Stroke::new(1_f32, accent()),
        );
    }
    ui.painter().galley(text, galley, accent());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, ui.is_enabled(), label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn environment_follows_bruno_precedence_and_normalizes() {
        let env: HashMap<&str, &str> = [
            ("HTTP_PROXY", "upper:1"),
            ("all_proxy", "socks5://all:2"),
            ("NO_PROXY", "localhost; 127.0.0.1 ,example.com"),
        ]
        .into();
        let found = from_environment(|n| env.get(n).map(|v| v.to_string()));
        assert_eq!(found.http_proxy.as_deref(), Some("http://upper:1"));
        assert_eq!(found.https_proxy.as_deref(), Some("socks5://all:2"));
        assert_eq!(
            found.no_proxy.as_deref(),
            Some("localhost,127.0.0.1,example.com")
        );
        assert_eq!(found.source, "environment");
        let none = from_environment(|_| None);
        assert_eq!(none.http_proxy, None);
        assert_eq!(normalize_proxy_url("https://a:1"), "https://a:1");
        assert_eq!(normalize_proxy_url("1a://x"), "http://1a://x");
        assert_eq!(normalize_no_proxy(" ;, "), None);
    }

    #[test]
    fn system_values_fill_in_behind_the_environment() {
        let system = SystemProxy {
            http_proxy: Some("http://sys:1".into()),
            https_proxy: Some("http://sys:2".into()),
            no_proxy: Some("corp".into()),
            pac_url: Some("http://wpad/proxy.pac".into()),
            source: "windows-system".into(),
        };
        let env = SystemProxy {
            http_proxy: Some("http://env:1".into()),
            source: "environment".into(),
            ..Default::default()
        };
        let merged = merge(env, Some(system.clone()));
        assert_eq!(merged.http_proxy.as_deref(), Some("http://env:1"));
        assert_eq!(merged.https_proxy.as_deref(), Some("http://sys:2"));
        assert_eq!(merged.no_proxy.as_deref(), Some("corp"));
        assert_eq!(merged.pac_url.as_deref(), Some("http://wpad/proxy.pac"));
        assert_eq!(merged.source, "windows-system + environment");
        let quiet = merge(
            SystemProxy {
                source: "environment".into(),
                ..Default::default()
            },
            Some(system),
        );
        assert_eq!(quiet.source, "windows-system");
        let alone = merge(
            SystemProxy {
                source: "environment".into(),
                ..Default::default()
            },
            None,
        );
        assert_eq!(alone.source, "environment");
    }

    #[test]
    fn windows_registry_output_is_read_like_bruno() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\r\n    ProxyEnable    REG_DWORD    0x1\r\n    ProxyServer    REG_SZ    http=web:80;https=secure:443\r\n    ProxyOverride    REG_SZ    <local>;*.corp\r\n";
        let found = parse_internet_options(out).unwrap();
        assert_eq!(found.http_proxy.as_deref(), Some("http://web:80"));
        assert_eq!(found.https_proxy.as_deref(), Some("http://secure:443"));
        assert_eq!(found.no_proxy.as_deref(), Some("<local>,*.corp"));
        assert_eq!(found.source, "windows-system");
        // Disabled proxy: nothing, unless a PAC address is set.
        let off = "    ProxyEnable    REG_DWORD    0x0\n    ProxyServer    REG_SZ    one:8080\n";
        assert_eq!(parse_internet_options(off), None);
        let pac = format!("{off}    AutoConfigURL    REG_SZ    http://wpad/x.pac\n");
        let found = parse_internet_options(&pac).unwrap();
        assert_eq!(found.http_proxy, None);
        assert_eq!(found.pac_url.as_deref(), Some("http://wpad/x.pac"));
        let single = "    ProxyEnable    REG_DWORD    1\n    ProxyServer    REG_SZ    one:8080\n";
        let found = parse_internet_options(single).unwrap();
        assert_eq!(found.https_proxy.as_deref(), Some("http://one:8080"));
        let env = "    Path    REG_SZ    C:\\x\n    https_proxy    REG_SZ    h:1\n";
        let found = parse_registry_environment(env).unwrap();
        assert_eq!(found.https_proxy.as_deref(), Some("http://h:1"));
        assert_eq!(
            parse_registry_environment("    Path    REG_SZ    C:\\x\n"),
            None
        );
    }

    #[test]
    fn proxy_passwords_are_masked_in_the_panel() {
        assert_eq!(
            mask_password("http://user:s3cr%40t@proxy:8080"),
            "http://user:****@proxy:8080"
        );
        assert_eq!(
            mask_password("http://u:p@proxy:8080/path@x"),
            "http://u:****@proxy:8080/path@x"
        );
        assert_eq!(
            mask_password("http://user@proxy:8080"),
            "http://user@proxy:8080"
        );
        assert_eq!(mask_password("http://proxy:8080"), "http://proxy:8080");
        assert_eq!(mask_password("localhost,.corp"), "localhost,.corp");
    }

    #[test]
    fn timestamps_read_like_bruno() {
        // 2026-12-27 21:05 UTC.
        let ms = 1_798_405_500_000;
        assert_eq!(format_at(ms, 0), "27 Dec 2026, 09:05 PM");
        assert_eq!(format_at(ms, 9 * 3600), "28 Dec 2026, 06:05 AM");
        assert_eq!(format_at(ms - 21 * 3600 * 1000, 0), "27 Dec 2026, 12:05 AM");
        assert_eq!(format_at(ms - 9 * 3600 * 1000, 0), "27 Dec 2026, 12:05 PM");
    }
}

//! One bounded PAC download per session and TTL. The only native callbacks
//! supply IPv4 information for the current URL. No arbitrary DNS, socket,
//! filesystem, process, cookie or identity APIs are exposed to scripts.
//!
//! Classic PAC helpers use the first IPv4 address (no IPv6/Ex extensions).
//! Only the destination can trigger a system lookup. IP literals and localhost
//! are handled locally. myIpAddress uses the route to the destination, with
//! loopback as the fallback. Date helpers use QuickJS local time or explicit GMT.
//! Request cancellation drops the waiting future. A running blocking evaluation
//! can finish within its own budget. OS resolver calls cannot be cancelled, so
//! timed-out calls retain their limited worker slot until they actually exit.
use crate::{Error, Network, Proxy, TlsPolicy};
use reqwest::Url;
use rquickjs::{Context, Function, Runtime};
use std::{
    fs::File,
    io::Read,
    net::{IpAddr, Ipv4Addr, ToSocketAddrs, UdpSocket},
    path::Path,
    sync::{mpsc, Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore};

use Error::Network as Invalid;
#[cfg(test)]
mod tests;

const MAX_BYTES: usize = 1024 * 1024;
const TTL: Duration = Duration::from_secs(300);
const SCRIPT_BUDGET: Duration = Duration::from_millis(100);
const DNS_BUDGET: Duration = Duration::from_millis(500);
static DNS_SLOTS: Semaphore = Semaphore::const_new(4);
const READ_ERROR: &str = "Could not load PAC script (maximum 1 MiB)";

impl Proxy {
    pub fn pac(source: &str) -> Result<Self, Error> {
        let source = source.trim();
        let invalid = || Invalid("Choose an absolute PAC file path or a file, HTTP or HTTPS URL");
        let url = if Path::new(source).is_absolute() {
            Url::from_file_path(source).map_err(|_| invalid())?
        } else {
            Url::parse(source).map_err(|_| invalid())?
        };
        if !matches!(url.scheme(), "file" | "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || (url.scheme() == "file" && url.to_file_path().is_err())
        {
            return Err(invalid());
        }
        Ok(Self::Pac(url))
    }
}

#[derive(Default)]
pub(crate) struct Cache(Mutex<Option<(Instant, Arc<str>)>>);

impl Cache {
    /// Whether a downloaded script is kept (true while a load holds it).
    pub fn cached(&self) -> bool {
        self.0.try_lock().map_or(true, |entry| entry.is_some())
    }

    /// Forget the script, so the next request loads it again. False when
    /// a load holds the cache right now.
    pub fn clear(&self) -> bool {
        match self.0.try_lock() {
            Ok(mut entry) => {
                *entry = None;
                true
            }
            Err(_) => false,
        }
    }

    /// The PAC script at `source`. An HTTPS download trusts what requests
    /// trust: the custom CA bundle and Preferences > General's TLS checks.
    pub async fn load(
        &self,
        source: &Url,
        ca: Option<&Path>,
        tls: TlsPolicy,
    ) -> Result<Arc<str>, Error> {
        let mut entry = self.0.lock().await;
        if let Some((when, text)) = entry.as_ref() {
            if when.elapsed() < TTL {
                return Ok(text.clone());
            }
        }
        let bytes = if source.scheme() == "file" {
            let path = source.to_file_path().map_err(|_| Invalid(READ_ERROR))?;
            tokio::task::spawn_blocking(move || {
                let mut bytes = Vec::new();
                if !path.is_file() {
                    return Err(Invalid(READ_ERROR));
                }
                File::open(path)
                    .and_then(|f| f.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes))
                    .map_err(|_| Invalid(READ_ERROR))?;
                Ok(bytes)
            })
            .await
            .map_err(|_| Invalid(READ_ERROR))??
        } else {
            let network = Network {
                proxy: Proxy::Direct,
                ca_bundle: ca.map(Path::to_owned),
                tls,
                ..Default::default()
            };
            let client =
                tokio::task::spawn_blocking(move || network.build(Arc::default(), None, false))
                    .await
                    .map_err(|_| Invalid(READ_ERROR))??;
            let mut response = client
                .get(source.clone())
                .timeout(Duration::from_secs(5))
                .send()
                .await
                .map_err(|_| Invalid(READ_ERROR))?;
            if !response.status().is_success() {
                return Err(Invalid(READ_ERROR));
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| Invalid(READ_ERROR))? {
                if bytes.len() + chunk.len() > MAX_BYTES {
                    return Err(Invalid(READ_ERROR));
                }
                bytes.extend_from_slice(&chunk);
            }
            bytes
        };
        if bytes.len() > MAX_BYTES {
            return Err(Invalid(READ_ERROR));
        }
        let script: Arc<str> = String::from_utf8(bytes)
            .map_err(|_| Invalid(READ_ERROR))?
            .into();
        *entry = Some((Instant::now(), script.clone()));
        Ok(script)
    }
}

// One OS lookup at most per evaluation. Keep the slot on the worker so
// repeated timeouts cannot accumulate an unbounded number of resolver threads.
fn lookup_ipv4(host: String) -> Result<(Option<Ipv4Addr>, Duration), ()> {
    let started = Instant::now();
    let slot = DNS_SLOTS.try_acquire().map_err(|_| ())?;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("pac-dns".into())
        .spawn(move || {
            let _slot = slot;
            let addresses = (host.as_str(), 0).to_socket_addrs();
            let address = addresses.ok().and_then(|mut addresses| {
                addresses.find_map(|address| match address.ip() {
                    IpAddr::V4(ip) => Some(ip),
                    IpAddr::V6(_) => None,
                })
            });
            let _ = tx.send(address);
        })
        .map_err(|_| ())?;
    let address = rx.recv_timeout(DNS_BUDGET).map_err(|_| ())?;
    Ok((address, started.elapsed()))
}

struct Destination {
    host: String,
    started: Instant,
    lookup: OnceLock<Result<(Option<Ipv4Addr>, Duration), ()>>,
    local: OnceLock<Ipv4Addr>,
}

impl Destination {
    fn new(url: &Url) -> Self {
        Self {
            host: url.host_str().unwrap_or_default().to_owned(),
            started: Instant::now(),
            lookup: OnceLock::new(),
            local: OnceLock::new(),
        }
    }

    fn expired(&self) -> bool {
        let waited = match self.lookup.get() {
            Some(Ok((_, waited))) => *waited,
            Some(Err(())) => return true,
            None => Duration::ZERO,
        };
        self.started.elapsed() >= SCRIPT_BUDGET + waited.min(DNS_BUDGET)
    }

    fn resolve(&self, name: &str) -> Option<Ipv4Addr> {
        let name = name.strip_suffix('.').unwrap_or(name);
        if let Ok(ip) = name.parse() {
            return Some(ip);
        }
        if name.eq_ignore_ascii_case("localhost") {
            return Some(Ipv4Addr::LOCALHOST);
        }
        let target = self.host.strip_suffix('.').unwrap_or(&self.host);
        if name.is_empty() || name.contains(':') || !name.eq_ignore_ascii_case(target) {
            return None;
        }
        // Never pass script input to the OS resolver, even after comparison.
        let result = self.lookup.get_or_init(|| lookup_ipv4(self.host.clone()));
        result.as_ref().ok().and_then(|(address, _)| *address)
    }

    fn local_address(&self) -> Ipv4Addr {
        *self.local.get_or_init(|| {
            let Some(ip) = self.resolve(&self.host) else {
                return Ipv4Addr::LOCALHOST;
            };
            if ip.is_loopback() {
                return Ipv4Addr::LOCALHOST;
            }
            // UDP connect asks the kernel for the source interface without
            // transmitting a datagram. The script cannot choose the endpoint.
            let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|socket| {
                socket.connect((ip, 9))?;
                socket.local_addr()
            });
            match route.map(|addr| addr.ip()) {
                Ok(IpAddr::V4(local)) => local,
                _ => Ipv4Addr::LOCALHOST,
            }
        })
    }
}

fn evaluate(script: &str, url: &Url) -> rquickjs::Result<String> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(8 * 1024 * 1024);
    runtime.set_max_stack_size(256 * 1024);
    let destination = Arc::new(Destination::new(url));
    let timer = destination.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || timer.expired())));
    let result = Context::full(&runtime)?.with(|ctx| {
        let dns = destination.clone();
        let local = destination.clone();
        let setup: Function = ctx.eval(include_str!("pac.js"))?;
        let resolve = Function::new(ctx.clone(), move |name: String| {
            dns.resolve(&name).map(|ip| ip.to_string())
        })?;
        let address = Function::new(ctx.clone(), move || local.local_address().to_string())?;
        setup.call::<_, ()>((resolve, address))?;
        ctx.eval::<(), _>(script)?;
        let resolve: Function = ctx.globals().get("FindProxyForURL")?;
        resolve.call((url.as_str(), url.host_str().unwrap_or_default()))
    });
    // Even a script that immediately returns after a DNS timeout must not
    // silently turn an exhausted budget into a DIRECT decision.
    if destination.expired() {
        return Err(rquickjs::Error::new_from_js("expired PAC", "route"));
    }
    result
}

pub(crate) fn routes(script: &str, url: &Url) -> Result<Vec<Proxy>, Error> {
    let routes = evaluate(script, url)
        .map_err(|_| Invalid("PAC evaluation failed or exceeded its time limit"))?;
    let mut result = Vec::new();
    for entry in routes
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        if result.len() == 16 {
            return Err(Invalid("PAC returned more than 16 routes"));
        }
        result.push(parse_route(entry)?);
    }
    if result.is_empty() {
        return Err(Invalid("PAC returned no routes"));
    }
    Ok(result)
}

fn parse_route(entry: &str) -> Result<Proxy, Error> {
    let invalid = || Invalid("Expected DIRECT or a PAC proxy with a host and port");
    if entry.eq_ignore_ascii_case("DIRECT") {
        return Ok(Proxy::Direct);
    }
    let (kind, address) = entry.split_once(char::is_whitespace).ok_or_else(invalid)?;
    let scheme = match kind.to_ascii_uppercase().as_str() {
        "PROXY" | "HTTP" => "http",
        "HTTPS" => "https",
        "SOCKS" | "SOCKS5" => "socks5h",
        "SOCKS4" => "socks4",
        _ => return Err(invalid()),
    };
    let (host, port) = address.trim().rsplit_once(':').ok_or_else(invalid)?;
    let port = port.parse().map_err(|_| invalid())?;
    Proxy::manual(scheme, host, Some(port), None, "")
}

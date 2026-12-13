//! One bounded PAC download per session and TTL. The resolver gets no host
//! bindings, application cookies, client identity or collection scripts.
use crate::{Error, Network, Proxy};
use reqwest::Url;
use rquickjs::{Context, Function, Runtime};
use std::{
    fs::File,
    io::Read,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

use Error::Network as Invalid;
const MAX_BYTES: usize = 1024 * 1024;
const TTL: Duration = Duration::from_secs(300);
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
    pub async fn load(&self, source: &Url, ca: Option<&Path>) -> Result<Arc<str>, Error> {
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
                ..Default::default()
            };
            let client = tokio::task::spawn_blocking(move || network.build(Arc::default(), None))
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

fn evaluate(script: &str, url: &Url) -> rquickjs::Result<String> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(8 * 1024 * 1024);
    runtime.set_max_stack_size(256 * 1024);
    let deadline = Instant::now() + Duration::from_millis(100);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    Context::full(&runtime)?.with(|ctx| {
        ctx.eval::<(), _>(include_str!("pac.js"))?;
        ctx.eval::<(), _>(script)?;
        let resolve: Function = ctx.globals().get("FindProxyForURL")?;
        resolve.call((url.as_str(), url.host_str().unwrap_or_default()))
    })
}

pub(crate) fn route(script: &str, url: &Url) -> Result<Proxy, Error> {
    let routes = evaluate(script, url)
        .map_err(|_| Invalid("PAC evaluation failed or exceeded its time limit"))?;
    let invalid = || Invalid("Expected DIRECT or a PAC proxy with a host and port");
    let first = routes
        .split(';')
        .map(str::trim)
        .find(|s| !s.is_empty())
        .ok_or_else(invalid)?;
    if first.eq_ignore_ascii_case("DIRECT") {
        return Ok(Proxy::Direct);
    }
    let (kind, address) = first.split_once(char::is_whitespace).ok_or_else(invalid)?;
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

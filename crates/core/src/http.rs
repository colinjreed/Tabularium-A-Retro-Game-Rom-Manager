//! Minimal blocking HTTP client used by the scrapers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};
use ureq::tls::{RootCerts, TlsConfig};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    Status(u16),
    Transport(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::Status(c) => write!(f, "HTTP {c}"),
            HttpError::Transport(e) => write!(f, "network error: {e}"),
        }
    }
}

/// GET a URL: Ok(None) on 404, Ok(Some(body)) on success.
pub type Fetcher = Arc<dyn Fn(&str) -> Result<Option<Vec<u8>>, HttpError> + Send + Sync>;

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .user_agent(concat!("tabularium/", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(Duration::from_secs(45)))
            .http_status_as_error(false)
            // Use the operating system's certificate store.
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into()
    })
}

fn host_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Hosts that just failed at the network level, and when. They're skipped
/// for a short while so one unreachable mirror doesn't slow every request
/// down, then tried again: a blip during a long run shouldn't cut a host
/// off until the app is restarted.
fn dead_hosts() -> &'static Mutex<HashMap<String, Instant>> {
    static DEAD: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    DEAD.get_or_init(|| Mutex::new(HashMap::new()))
}

const DEAD_FOR: Duration = Duration::from_secs(60);

fn is_dead(host: &str) -> bool {
    let mut dead = dead_hosts().lock().unwrap();
    match dead.get(host) {
        Some(t) if t.elapsed() < DEAD_FOR => true,
        Some(_) => {
            dead.remove(host);
            false
        }
        None => false,
    }
}

pub fn get(url: &str) -> Result<Option<Vec<u8>>, HttpError> {
    let host = host_of(url);
    if is_dead(&host) {
        return Err(HttpError::Transport(format!("{host} is unreachable")));
    }
    let mut last = HttpError::Transport("no attempt".into());
    let mut transport_failures = 0;
    for attempt in 0..3u32 {
        if transport_failures >= 2 {
            break;
        }
        if attempt > 0 {
            sleep(Duration::from_secs(1 << attempt));
        }
        match agent().get(url).call() {
            Ok(mut resp) => {
                let code = resp.status().as_u16();
                if code == 404 {
                    return Ok(None);
                }
                if (200..300).contains(&code) {
                    return resp
                        .body_mut()
                        .with_config()
                        .limit(64 * 1024 * 1024)
                        .read_to_vec()
                        .map(Some)
                        .map_err(|e| HttpError::Transport(e.to_string()));
                }
                last = HttpError::Status(code);
                if !(code == 429 || code >= 500) {
                    return Err(last);
                }
            }
            Err(e) => {
                transport_failures += 1;
                last = HttpError::Transport(e.to_string());
            }
        }
    }
    if transport_failures >= 2 {
        dead_hosts().lock().unwrap().insert(host, Instant::now());
    }
    Err(last)
}

pub fn default_fetcher() -> Fetcher {
    Arc::new(get)
}

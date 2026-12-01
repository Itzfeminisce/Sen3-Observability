//! Optional self-reporting: this server's own panics and 5xx responses, sent
//! to a DSN the operator sets in `SEN3_SELF_DSN` (normally a project on the
//! same server). Unset means no client, no network, nothing captured.
//!
//! Only an error class, a message the server wrote and an incident id leave
//! the process: no request data, headers, cookies, IPs or users.
//! `log::error!` lines are not forwarded: a 5xx already logs one and is
//! captured here, and a log hook would report the same failure twice.

use crate::config::Config;
use crate::error::AppError;
use sentry::protocol::Event;
use sentry::{ClientInitGuard, ClientOptions, Level};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Reports sent per window. A self-report that fails to ingest raises another
/// 5xx; this caps that loop however fast it spins.
const MAX_EVENTS_PER_WINDOW: u32 = 30;
const WINDOW: Duration = Duration::from_secs(60);

/// Starts the SDK when `SEN3_SELF_DSN` is set. Keep the guard alive.
pub fn init(config: &Config) -> Option<ClientInitGuard> {
    let dsn = config
        .self_dsn
        .as_ref()
        .map(crate::config::Secret::expose)?;
    let Ok(dsn) = dsn.parse() else {
        log::warn!("SEN3_SELF_DSN is not a valid DSN; self-reporting is off");
        return None;
    };
    let mut options = options();
    options.dsn = Some(dsn);
    options.environment = config.self_environment.clone().map(Into::into);
    log::info!("Self-reporting is on (SEN3_SELF_DSN)");
    Some(sentry::init(options))
}

/// Client options without a DSN: PII off, hooks that scrub and rate-limit.
pub fn options() -> ClientOptions {
    let limiter = Arc::new(Mutex::new((Instant::now(), 0u32)));
    let mut options = ClientOptions::default();
    options.release = Some(env!("CARGO_PKG_VERSION").into());
    options.send_default_pii = false;
    options.before_send = Some(Arc::new(move |event| {
        let event = scrub(event);
        let mut window = limiter.lock().ok()?;
        if window.0.elapsed() >= WINDOW {
            *window = (Instant::now(), 0);
        }
        window.1 += 1;
        (window.1 <= MAX_EVENTS_PER_WINDOW).then_some(event)
    }));
    options
}

/// Drops everything that could carry request or user data.
pub fn scrub(mut event: Event<'static>) -> Event<'static> {
    event.request = None;
    event.user = None;
    event.server_name = None;
    event.breadcrumbs = Default::default();
    event.extra.clear();
    event
}

/// Reports a 5xx response; a no-op when self-reporting is off.
pub fn capture_server_error(incident_id: &str, error: &AppError) {
    if sentry::Hub::current().client().is_none() {
        return;
    }
    let mut event = Event {
        message: Some(error.to_string()),
        level: Level::Error,
        ..Default::default()
    };
    event.tags.insert("incident_id".into(), incident_id.into());
    event
        .tags
        .insert("error_type".into(), error.error_type().to_string());
    sentry::capture_event(event);
}

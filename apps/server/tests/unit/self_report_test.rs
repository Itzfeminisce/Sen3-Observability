//! Self-reporting: the DSN comes from the environment, 5xx responses are
//! captured, 4xx are not, and nothing request-shaped is sent.

use crate::common::EnvGuard;
use actix_web::ResponseError;
use rustrak::config::Config;
use rustrak::error::AppError;
use rustrak::self_report;
use sentry::protocol::{Event, Request, User};
use sentry::test::with_captured_events_options;

#[test]
fn self_dsn_unset_is_off() {
    let mut env = EnvGuard::new();
    env.remove("SEN3_SELF_DSN");
    env.remove("SEN3_SELF_ENVIRONMENT");
    let config = Config::from_env().unwrap();
    assert!(config.self_dsn.is_none());
    assert_eq!(config.self_environment, None);
    assert!(self_report::init(&config).is_none());
}

#[test]
fn self_dsn_is_read_from_the_environment() {
    let mut env = EnvGuard::new();
    env.set("SEN3_SELF_DSN", "https://key@example.com/1");
    env.set("SEN3_SELF_ENVIRONMENT", "production");
    let config = Config::from_env().unwrap();
    assert_eq!(
        config.self_dsn.as_ref().map(|s| s.expose()),
        Some("https://key@example.com/1")
    );
    assert_eq!(config.self_environment.as_deref(), Some("production"));
}

#[test]
fn server_error_is_captured_and_client_error_is_not() {
    let events = with_captured_events_options(
        || {
            // `error_response` is where the capture happens.
            let _ = AppError::Internal("boom".into()).error_response();
            let _ = AppError::NotFound("nope".into()).error_response();
            let _ = AppError::Validation("bad".into()).error_response();
        },
        self_report::options(),
    );
    assert_eq!(events.len(), 1);
    assert!(events[0].tags.contains_key("incident_id"));
    assert_eq!(
        events[0].release.as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn request_and_user_data_are_stripped() {
    let events = with_captured_events_options(
        || {
            let event = Event {
                message: Some("x".into()),
                request: Some(Request {
                    url: "https://example.com/secret".parse().ok(),
                    data: Some("body".into()),
                    cookies: Some("sid=1".into()),
                    headers: [("Authorization".to_string(), "Bearer t".to_string())].into(),
                    ..Default::default()
                }),
                user: Some(User {
                    ip_address: Some("1.2.3.4".parse().unwrap()),
                    email: Some("a@b.c".into()),
                    ..Default::default()
                }),
                server_name: Some("host".into()),
                ..Default::default()
            };
            sentry::capture_event(event);
        },
        self_report::options(),
    );
    assert_eq!(events.len(), 1);
    assert!(events[0].request.is_none());
    assert!(events[0].user.is_none());
    assert!(events[0].server_name.is_none());
}

#[test]
fn reports_are_rate_limited() {
    let events = with_captured_events_options(
        || {
            for _ in 0..100 {
                sentry::capture_message("loop", sentry::Level::Error);
            }
        },
        self_report::options(),
    );
    assert_eq!(events.len(), 30);
}

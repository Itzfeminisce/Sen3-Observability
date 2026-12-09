//! OTLP/HTTP JSON logs (`ExportLogsServiceRequest`) as Sentry log entries
//! (Relay's `OurLog`), the format Rustrak already stores logs in. Resource
//! and scope are read as for traces, so a log and its span agree on release,
//! environment and service.

use super::{KeyValue, Resource, Scope};
use super::{attributes, containers, is_hex_id, nanos, plain, resource_derived, typed_str};
use crate::error::{AppError, AppResult};
use bytes::Bytes;
use chrono::SecondsFormat;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// `content_type` of a Sentry log item container.
pub const LOG_CONTENT_TYPE: &str = "application/vnd.sentry.items.log+json";

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ExportRequest {
    resource_logs: Vec<ResourceLogs>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ResourceLogs {
    resource: Resource,
    scope_logs: Vec<ScopeLogs>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ScopeLogs {
    scope: Scope,
    log_records: Vec<LogRecord>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct LogRecord {
    time_unix_nano: Option<Value>,
    observed_time_unix_nano: Option<Value>,
    severity_number: Option<Value>,
    severity_text: Option<String>,
    body: Option<Value>,
    attributes: Vec<KeyValue>,
    trace_id: Option<String>,
    span_id: Option<String>,
}

/// What a request converts to.
#[derive(Debug, Default)]
pub struct Conversion {
    pub logs: Vec<Value>,
    pub rejected: u64,
    pub error_message: Option<String>,
}

/// Converts an OTLP logs JSON body. A malformed record is counted in
/// `rejected` and the rest are kept; a body that is not an export request is
/// an error.
pub fn convert(body: &[u8]) -> AppResult<Conversion> {
    let request: ExportRequest = serde_json::from_slice(body)
        .map_err(|e| AppError::Validation(format!("Invalid OTLP JSON: {e}")))?;
    let mut out = Conversion::default();
    for resource_logs in request.resource_logs {
        let resource = attributes(&resource_logs.resource.attributes);
        let derived = resource_derived(&resource);
        for scope_logs in resource_logs.scope_logs {
            for record in scope_logs.log_records {
                match convert_record(record, &resource, &derived, &scope_logs.scope) {
                    Ok(log) => out.logs.push(log),
                    Err(reason) => {
                        out.rejected += 1;
                        out.error_message.get_or_insert(reason);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// An envelope of log item containers, which the envelope pipeline ingests.
pub fn envelope(logs: &[Value]) -> Bytes {
    containers(
        logs.iter().cloned(),
        r#"{"items":["#,
        json!({ "type": "log", "content_type": LOG_CONTENT_TYPE }),
    )
}

fn convert_record(
    record: LogRecord,
    resource: &Map<String, Value>,
    derived: &Map<String, Value>,
    scope: &Scope,
) -> Result<Value, String> {
    // Sentry requires a trace; a log sent outside one gets its own, as an
    // SDK's propagation context would give it.
    let trace_id = match record.trace_id.unwrap_or_default().to_ascii_lowercase() {
        empty if empty.is_empty() => uuid::Uuid::new_v4().simple().to_string(),
        id if is_hex_id(&id, 32) => id,
        id => return Err(format!("log record: traceId {id:?} is not hex")),
    };
    let span_id = record
        .span_id
        .map(|id| id.to_ascii_lowercase())
        .filter(|id| is_hex_id(id, 16));
    let Some(at) = record
        .time_unix_nano
        .as_ref()
        .and_then(nanos)
        .or_else(|| record.observed_time_unix_nano.as_ref().and_then(nanos))
    else {
        return Err("log record: no timeUnixNano or observedTimeUnixNano".into());
    };
    let number = record.severity_number.as_ref().and_then(severity_number);
    let text = record.severity_text.filter(|t| !t.is_empty());
    let level = number
        .and_then(level_of_number)
        .or_else(|| text.as_deref().and_then(level_of_text))
        .unwrap_or("info");

    // Resource first, then what it implies, then the record's own.
    let mut attrs = resource.clone();
    for (key, value) in derived {
        attrs.insert(key.clone(), value.clone());
    }
    if let Some(name) = &scope.name {
        attrs.insert("otel.scope.name".into(), typed_str(name));
    }
    if let Some(version) = &scope.version {
        attrs.insert("otel.scope.version".into(), typed_str(version));
    }
    if let Some(text) = &text {
        attrs.insert("sentry.severity_text".into(), typed_str(text));
    }
    if let Some(number) = number.filter(|n| *n > 0) {
        attrs.insert(
            "sentry.severity_number".into(),
            json!({ "type": "integer", "value": number }),
        );
    }
    if let Some(observed) = record.observed_time_unix_nano.as_ref().and_then(nanos_text) {
        attrs.insert(
            "sentry.observed_timestamp_nanos".into(),
            typed_str(&observed),
        );
    }
    attrs.extend(attributes(&record.attributes));

    Ok(json!({
        "timestamp": at.to_rfc3339_opts(SecondsFormat::Nanos, true),
        "trace_id": trace_id,
        "span_id": span_id,
        "level": level,
        "body": record.body.as_ref().map(body_text).unwrap_or_default(),
        "attributes": attrs,
    }))
}

/// A body is text: a string as sent, anything else as its JSON.
fn body_text(any: &Value) -> String {
    match plain(any) {
        Some(Value::String(s)) => s,
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// `severityNumber`, as a number or its enum name.
fn severity_number(raw: &Value) -> Option<u64> {
    raw.as_u64().or_else(|| {
        let name = raw.as_str()?.strip_prefix("SEVERITY_NUMBER_")?;
        let digits = name.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        let base = match &name[..name.len() - digits.len()] {
            "TRACE" => 1,
            "DEBUG" => 5,
            "INFO" => 9,
            "WARN" => 13,
            "ERROR" => 17,
            "FATAL" => 21,
            _ => return Some(0),
        };
        let step: u64 = if digits.is_empty() {
            1
        } else {
            digits.parse().ok()?
        };
        (1..=4).contains(&step).then_some(base + step - 1)
    })
}

/// OTel's severity ranges as the six levels the log store keeps.
fn level_of_number(number: u64) -> Option<&'static str> {
    Some(match number {
        1..=4 => "trace",
        5..=8 => "debug",
        9..=12 => "info",
        13..=16 => "warn",
        17..=20 => "error",
        21..=24 => "fatal",
        _ => return None,
    })
}

fn level_of_text(text: &str) -> Option<&'static str> {
    Some(match text.to_ascii_lowercase().as_str() {
        "trace" => "trace",
        "debug" => "debug",
        "info" | "information" => "info",
        "warn" | "warning" => "warn",
        "error" | "err" => "error",
        "fatal" | "critical" | "crit" => "fatal",
        _ => return None,
    })
}

/// The nanoseconds as sent, once they read as a time.
fn nanos_text(raw: &Value) -> Option<String> {
    nanos(raw)?;
    Some(match raw {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    })
}

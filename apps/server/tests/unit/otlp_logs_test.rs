//! OTLP/HTTP JSON logs as the Sentry log entries they are stored as.

use rustrak::ingest::otlp::{self, logs};
use serde_json::{json, Value};

const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";
const SPAN: &str = "b7ad6b7169203331";

fn kv(key: &str, value: Value) -> Value {
    json!({ "key": key, "value": value })
}

fn record(extra: Value) -> Value {
    let mut record = json!({
        "timeUnixNano": "1700000000250000000",
        "observedTimeUnixNano": "1700000001000000000",
        "severityNumber": 9,
        "severityText": "INFO",
        "body": { "stringValue": "run started" },
        "attributes": [kv("run.id", json!({ "stringValue": "fake-run" }))],
        "traceId": TRACE,
        "spanId": SPAN
    });
    for (key, value) in extra.as_object().unwrap() {
        record[key] = value.clone();
    }
    record
}

fn request(records: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "resourceLogs": [{
            "resource": { "attributes": [
                kv("service.name", json!({ "stringValue": "kosmos" })),
                kv("service.version", json!({ "stringValue": "1.2.3" })),
                kv("deployment.environment.name", json!({ "stringValue": "staging" }))
            ] },
            "scopeLogs": [{ "scope": { "name": "effect" }, "logRecords": records }]
        }]
    }))
    .unwrap()
}

fn one(extra: Value) -> Value {
    let batch = logs::convert(&request(vec![record(extra)])).unwrap();
    assert_eq!(batch.rejected, 0, "{:?}", batch.error_message);
    assert_eq!(batch.logs.len(), 1);
    batch.logs[0].clone()
}

fn attr(log: &Value, key: &str) -> Value {
    log["attributes"][key]["value"].clone()
}

#[test]
fn otlp_log_keeps_its_trace_span_body_time_and_attributes() {
    let log = one(json!({}));
    assert_eq!(log["trace_id"], TRACE);
    assert_eq!(log["span_id"], SPAN);
    assert_eq!(log["level"], "info");
    assert_eq!(log["body"], "run started");
    assert_eq!(log["timestamp"], "2023-11-14T22:13:20.250000000Z");
    assert_eq!(attr(&log, "run.id"), "fake-run");
    assert_eq!(attr(&log, "service.name"), "kosmos");
    assert_eq!(attr(&log, "sentry.release"), "kosmos@1.2.3");
    assert_eq!(attr(&log, "sentry.environment"), "staging");
    assert_eq!(attr(&log, "otel.scope.name"), "effect");
    assert_eq!(attr(&log, "sentry.severity_text"), "INFO");
    assert_eq!(attr(&log, "sentry.severity_number"), 9);
    assert_eq!(
        attr(&log, "sentry.observed_timestamp_nanos"),
        "1700000001000000000"
    );
}

#[test]
fn otlp_log_level_comes_from_the_severity_number_range() {
    for (number, level) in [
        (1, "trace"),
        (4, "trace"),
        (5, "debug"),
        (12, "info"),
        (13, "warn"),
        (17, "error"),
        (20, "error"),
        (21, "fatal"),
        (24, "fatal"),
    ] {
        let log = one(json!({ "severityNumber": number, "severityText": "" }));
        assert_eq!(log["level"], level, "severityNumber {number}");
    }
    let log = one(json!({ "severityNumber": "SEVERITY_NUMBER_WARN2" }));
    assert_eq!(log["level"], "warn");
}

#[test]
fn otlp_log_level_falls_back_to_the_severity_text_then_info() {
    let no_number = |text: &str| one(json!({ "severityNumber": 0, "severityText": text }));
    assert_eq!(no_number("WARNING")["level"], "warn");
    assert_eq!(no_number("Error")["level"], "error");
    assert_eq!(no_number("critical")["level"], "fatal");
    assert_eq!(no_number("debug")["level"], "debug");
    assert_eq!(no_number("")["level"], "info");
    assert_eq!(no_number("notice")["level"], "info");
}

#[test]
fn otlp_log_body_kvlist_and_scalars_become_text() {
    let log = one(json!({ "body": { "kvlistValue": { "values": [
        kv("event", json!({ "stringValue": "login" })),
        kv("ok", json!({ "boolValue": true }))
    ] } } }));
    let body: Value = serde_json::from_str(log["body"].as_str().unwrap()).unwrap();
    assert_eq!(body, json!({ "event": "login", "ok": true }));
    assert_eq!(one(json!({ "body": { "intValue": "42" } }))["body"], "42");
    let missing = one(json!({ "body": null }));
    assert_eq!(missing["body"], "");
}

#[test]
fn otlp_log_time_falls_back_to_the_observed_time() {
    let log = one(json!({ "timeUnixNano": "0" }));
    assert_eq!(log["timestamp"], "2023-11-14T22:13:21.000000000Z");
}

#[test]
fn otlp_log_without_a_trace_gets_one_and_a_bad_one_is_rejected() {
    let log = one(json!({ "traceId": "", "spanId": "" }));
    let trace = log["trace_id"].as_str().unwrap();
    assert_eq!(trace.len(), 32);
    assert!(trace.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(log["span_id"].is_null());

    let batch = logs::convert(&request(vec![
        record(json!({ "traceId": "not-hex" })),
        record(json!({ "timeUnixNano": null, "observedTimeUnixNano": null })),
        record(json!({})),
    ]))
    .unwrap();
    assert_eq!(batch.rejected, 2);
    assert_eq!(batch.logs.len(), 1);
    assert!(batch.error_message.is_some());
}

#[test]
fn otlp_log_body_that_is_not_an_export_request_is_an_error() {
    assert!(logs::convert(b"[1,2]").is_err());
}

#[test]
fn otlp_log_envelope_carries_counted_log_containers() {
    let batch = logs::convert(&request(vec![record(json!({})), record(json!({}))])).unwrap();
    let envelope = logs::envelope(&batch.logs);
    let lines: Vec<&[u8]> = envelope.split(|b| *b == b'\n').collect();
    let header: Value = serde_json::from_slice(lines[1]).unwrap();
    assert_eq!(header["type"], "log");
    assert_eq!(
        header["content_type"],
        "application/vnd.sentry.items.log+json"
    );
    assert_eq!(header["item_count"], 2);
    let body: Value = serde_json::from_slice(lines[2]).unwrap();
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
}

#[test]
fn otlp_containers_split_by_size_as_well_as_count() {
    let big = "x".repeat(1024 * 1024);
    let records = (0..20)
        .map(|_| record(json!({ "body": { "stringValue": big } })))
        .collect();
    let batch = logs::convert(&request(records)).unwrap();
    let envelope = logs::envelope(&batch.logs);
    let headers: Vec<Value> = envelope
        .split(|b| *b == b'\n')
        .skip(1)
        .step_by(2)
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect();
    assert!(headers.len() > 1, "one container of {} MiB", 20);
    let total: u64 = headers
        .iter()
        .map(|h| h["item_count"].as_u64().unwrap())
        .sum();
    assert_eq!(total, 20);
    for header in &headers {
        assert!(header["length"].as_u64().unwrap() <= otlp::CONTAINER_BYTES as u64);
    }
}

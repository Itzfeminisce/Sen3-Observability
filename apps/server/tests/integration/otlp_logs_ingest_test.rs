//! OTLP/HTTP JSON logs through `POST /api/{project_id}/otlp/v1/logs` to the
//! Logs page, found again by their trace.

use crate::common::{TestDb, create_ingest_project, create_test_token};
use actix_web::test;
use rustrak::db::DbPool;
use serde_json::{Value, json};

const TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const OTHER_TRACE: &str = "5cf92f3577b34da6a3ce929d0e0e4737";
const SPAN: &str = "00f067aa0ba902b7";

fn kv(key: &str, value: Value) -> Value {
    json!({ "key": key, "value": value })
}

fn record(trace: &str, severity: u8, body: Value) -> Value {
    // A minute ago: listings default to a recent period.
    let at = (chrono::Utc::now().timestamp_millis() - 60_000) as u64 * 1_000_000;
    json!({
        "timeUnixNano": at.to_string(),
        "observedTimeUnixNano": at.to_string(),
        "severityNumber": severity,
        "severityText": "",
        "body": body,
        "attributes": [kv("run.id", json!({ "stringValue": "fake-run" }))],
        "droppedAttributesCount": 0,
        "flags": 1,
        "traceId": trace,
        "spanId": SPAN
    })
}

fn export(records: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "resourceLogs": [{
            "resource": {
                "attributes": [
                    kv("service.name", json!({ "stringValue": "kosmos-test" })),
                    kv("deployment.environment.name", json!({ "stringValue": "test" }))
                ],
                "droppedAttributesCount": 0
            },
            "scopeLogs": [{ "scope": { "name": "kosmos-test" }, "logRecords": records }]
        }]
    }))
    .unwrap()
}

async fn post(pool: &DbPool, project_id: i32, auth: &str, ct: &str, body: Vec<u8>) -> (u16, Value) {
    let app = crate::common::app(pool).await;
    let req = test::TestRequest::post()
        .uri(&format!("/api/{project_id}/otlp/v1/logs"))
        .insert_header(("X-Sentry-Auth", auth.to_string()))
        .insert_header(("Content-Type", ct))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status().as_u16();
    let body = test::read_body(resp).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn get(pool: &DbPool, token: &str, uri: String) -> Value {
    let app = crate::common::app(pool).await;
    let req = test::TestRequest::get()
        .uri(&uri)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "{uri}");
    test::read_body_json(resp).await
}

#[actix_web::test]
async fn otlp_logs_are_stored_and_found_by_their_trace() {
    let db = TestDb::new().await;
    let token = create_test_token(&db.pool).await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP logs").await;
    let auth = format!("Sentry sentry_key={key}");

    let body = export(vec![
        record(TRACE, 17, json!({ "stringValue": "fake failure" })),
        record(
            TRACE,
            9,
            json!({ "kvlistValue": { "values": [kv("step", json!({ "stringValue": "plan" }))] } }),
        ),
        record(OTHER_TRACE, 9, json!({ "stringValue": "elsewhere" })),
    ]);
    let (status, response) = post(&db.pool, project_id, &auth, "application/json", body).await;
    assert_eq!(status, 200, "{response}");
    assert_eq!(response, json!({}));

    let listed = get(
        &db.pool,
        &token,
        format!("/api/projects/{project_id}/logs?trace_id={TRACE}"),
    )
    .await;
    assert_eq!(listed["total_count"], 2, "{listed}");
    let items = listed["items"].as_array().unwrap();
    let error = items.iter().find(|l| l["level"] == "error").unwrap();
    assert_eq!(error["body"], "fake failure");
    assert_eq!(error["trace_id"], TRACE);
    assert_eq!(error["span_id"], SPAN);
    assert_eq!(error["severity_number"], 17);
    assert_eq!(error["environment"], "test");
    assert_eq!(error["attributes"]["run.id"]["value"], "fake-run");
    assert_eq!(error["attributes"]["service.name"]["value"], "kosmos-test");
    let info = items.iter().find(|l| l["level"] == "info").unwrap();
    assert_eq!(info["body"], r#"{"step":"plan"}"#);
}

#[actix_web::test]
async fn otlp_logs_refuse_a_wrong_key_and_protobuf() {
    let db = TestDb::new().await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP logs").await;
    let body = || export(vec![record(TRACE, 9, json!({ "stringValue": "x" }))]);
    let wrong = "Sentry sentry_key=00000000-0000-4000-8000-000000000000";
    let (status, _) = post(&db.pool, project_id, wrong, "application/json", body()).await;
    assert_eq!(status, 401);
    let auth = format!("Sentry sentry_key={key}");
    let (status, _) = post(
        &db.pool,
        project_id,
        &auth,
        "application/x-protobuf",
        body(),
    )
    .await;
    assert_eq!(status, 415);
}

#[actix_web::test]
async fn otlp_rejected_logs_are_a_partial_success() {
    let db = TestDb::new().await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP logs").await;
    let auth = format!("Sentry sentry_key={key}");
    let body = export(vec![record("not-hex", 9, json!({ "stringValue": "x" }))]);
    let (status, body) = post(&db.pool, project_id, &auth, "application/json", body).await;
    assert_eq!(status, 200);
    assert_eq!(body["partialSuccess"]["rejectedLogRecords"], "1");
    assert!(body["partialSuccess"]["errorMessage"].is_string());
}

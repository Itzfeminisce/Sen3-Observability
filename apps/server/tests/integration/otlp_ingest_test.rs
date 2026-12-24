//! OTLP/HTTP JSON traces, as Effect's `OtlpTracer` sends them, through
//! `POST /api/{project_id}/otlp/v1/traces` to Performance and the Agents page.

use crate::common::{TestDb, create_ingest_project, create_test_token};
use actix_web::test;
use rustrak::db::DbPool;
use serde_json::{Value, json};

const TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const ROOT: &str = "00f067aa0ba902b7";
const LOAD: &str = "a3ce929d0e0e4736";
const AGENT: &str = "b7ad6b7169203331";
const TOOL: &str = "53995c3f42cd8ad8";

fn kv(key: &str, value: Value) -> Value {
    json!({ "key": key, "value": value })
}

fn span(id: &str, parent: Option<&str>, name: &str, kind: u8, start_ms: u64, end_ms: u64) -> Value {
    // A minute ago: listings default to a recent period.
    let base = (chrono::Utc::now().timestamp_millis() - 60_000) as u64;
    let mut span = json!({
        "traceId": TRACE,
        "spanId": id,
        "name": name,
        "kind": kind,
        "startTimeUnixNano": ((base + start_ms) * 1_000_000).to_string(),
        "endTimeUnixNano": ((base + end_ms) * 1_000_000).to_string(),
        "attributes": [],
        "droppedAttributesCount": 0,
        "events": [],
        "droppedEventsCount": 0,
        "status": { "code": 1 },
        "links": [],
        "droppedLinksCount": 0
    });
    if let Some(parent) = parent {
        span["parentSpanId"] = json!(parent);
    }
    span
}

fn export(spans: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "resourceSpans": [{
            "resource": {
                "attributes": [
                    kv("service.name", json!({ "stringValue": "kosmos-test" })),
                    kv("service.version", json!({ "stringValue": "0.0.1" })),
                    kv("deployment.environment.name", json!({ "stringValue": "test" }))
                ],
                "droppedAttributesCount": 0
            },
            "scopeSpans": [{ "scope": { "name": "kosmos-test" }, "spans": spans }]
        }]
    }))
    .unwrap()
}

/// The children end first, so Effect exports them in an earlier batch than
/// the root: the AI run, the tool call that failed in it, and a plain span.
fn children() -> Vec<u8> {
    let mut load = span(LOAD, Some(ROOT), "loadProject", 1, 5, 40);
    load["attributes"] = json!([kv("project.slug", json!({ "stringValue": "fake" }))]);
    let mut agent = span(AGENT, Some(ROOT), "invoke_agent planner", 3, 50, 400);
    agent["attributes"] = json!([
        kv(
            "gen_ai.operation.name",
            json!({ "stringValue": "invoke_agent" })
        ),
        kv("gen_ai.agent.name", json!({ "stringValue": "planner" })),
        kv(
            "gen_ai.request.model",
            json!({ "stringValue": "fake-model-1" })
        ),
        kv("gen_ai.usage.input_tokens", json!({ "intValue": "120" })),
        kv("gen_ai.usage.output_tokens", json!({ "intValue": 30 }))
    ]);
    let mut tool = span(TOOL, Some(AGENT), "execute_tool search", 1, 100, 200);
    tool["attributes"] = json!([
        kv(
            "gen_ai.operation.name",
            json!({ "stringValue": "execute_tool" })
        ),
        kv("gen_ai.tool.name", json!({ "stringValue": "search" }))
    ]);
    tool["status"] = json!({ "code": 2, "message": "fake failure" });
    tool["events"] = json!([{
        "name": "exception",
        "timeUnixNano": "1",
        "attributes": [
            kv("exception.type", json!({ "stringValue": "FakeError" })),
            kv("exception.message", json!({ "stringValue": "fake failure" }))
        ]
    }]);
    export(vec![load, tool, agent])
}

fn root() -> Vec<u8> {
    let mut root = span(ROOT, None, "POST /runs", 2, 0, 500);
    root["attributes"] = json!([
        kv("http.request.method", json!({ "stringValue": "POST" })),
        kv("http.response.status_code", json!({ "intValue": 200 }))
    ]);
    export(vec![root])
}

async fn post(
    pool: &DbPool,
    project_id: i32,
    auth: &str,
    content_type: &str,
    body: Vec<u8>,
) -> (u16, Value) {
    let app = crate::common::app(pool).await;
    let req = test::TestRequest::post()
        .uri(&format!("/api/{project_id}/otlp/v1/traces"))
        .insert_header(("X-Sentry-Auth", auth.to_string()))
        .insert_header(("Content-Type", content_type))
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
async fn otlp_trace_shows_as_a_transaction_with_its_spans_and_an_agent_run() {
    let db = TestDb::new().await;
    let token = create_test_token(&db.pool).await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP").await;
    let auth = format!("Sentry sentry_key={key}");

    let (status, body) = post(&db.pool, project_id, &auth, "application/json", children()).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, json!({}));
    let (status, body) = post(&db.pool, project_id, &auth, "application/json", root()).await;
    assert_eq!(status, 200, "{body}");

    let listed = get(
        &db.pool,
        &token,
        format!("/api/projects/{project_id}/transactions"),
    )
    .await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{listed}");
    let txn = &items[0];
    assert_eq!(txn["transaction_name"], "POST /runs");
    assert_eq!(txn["status"], "ok");
    assert_eq!(txn["release"], "kosmos-test@0.0.1");
    assert_eq!(txn["environment"], "test");
    assert_eq!(txn["duration_ms"], 500.0);

    let id = txn["id"].as_str().unwrap();
    let detail = get(
        &db.pool,
        &token,
        format!("/api/projects/{project_id}/transactions/{id}"),
    )
    .await;
    assert_eq!(detail["data"]["contexts"]["trace"]["op"], "http.server");
    let spans = detail["data"]["spans"].as_array().unwrap();
    let mut ids: Vec<&str> = spans
        .iter()
        .map(|s| s["span_id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    let mut expected = [TOOL, LOAD, AGENT];
    expected.sort_unstable();
    assert_eq!(ids, expected);
    let tool = spans.iter().find(|s| s["span_id"] == TOOL).unwrap();
    assert_eq!(tool["status"], "error");
    assert_eq!(tool["parent_span_id"], AGENT);
    assert_eq!(tool["data"]["exception.type"], "FakeError");
    let load = spans.iter().find(|s| s["span_id"] == LOAD).unwrap();
    assert_eq!(load["data"]["project.slug"], "fake");

    let traces = get(
        &db.pool,
        &token,
        format!("/api/projects/{project_id}/agents/traces"),
    )
    .await;
    assert_eq!(traces["total_count"], 1, "{traces}");
    let run = &traces["items"][0];
    assert_eq!(run["trace_id"], TRACE);
    assert_eq!(run["agent_names"], json!(["planner"]));
    assert_eq!(run["tool_call_count"], 1);
}

#[actix_web::test]
async fn otlp_wrong_key_is_refused_like_the_envelope_endpoint() {
    let db = TestDb::new().await;
    let (project_id, _) = create_ingest_project(&db.pool, "OTLP").await;
    let wrong = "Sentry sentry_key=00000000-0000-4000-8000-000000000000";
    let (status, _) = post(&db.pool, project_id, wrong, "application/json", root()).await;
    assert_eq!(status, 401);
    let app = crate::common::app(&db.pool).await;
    let req = test::TestRequest::post()
        .uri(&format!("/api/{project_id}/otlp/v1/traces"))
        .insert_header(("Content-Type", "application/json"))
        .set_payload(root())
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 401);
}

#[actix_web::test]
async fn otlp_protobuf_is_unsupported_media_type() {
    let db = TestDb::new().await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP").await;
    let auth = format!("Sentry sentry_key={key}");
    let (status, body) = post(
        &db.pool,
        project_id,
        &auth,
        "application/x-protobuf",
        vec![0x0a, 0x00],
    )
    .await;
    assert_eq!(status, 415);
    assert!(
        body["error"]["message"].as_str().unwrap().contains("JSON"),
        "{body}"
    );
}

#[actix_web::test]
async fn otlp_rejected_spans_are_a_partial_success() {
    let db = TestDb::new().await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP").await;
    let auth = format!("Sentry sentry_key={key}");
    let mut bad = span(ROOT, None, "bad", 1, 0, 10);
    bad["spanId"] = json!("not-hex");
    let (status, body) = post(
        &db.pool,
        project_id,
        &auth,
        "application/json",
        export(vec![bad]),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["partialSuccess"]["rejectedSpans"], "1");
    assert!(body["partialSuccess"]["errorMessage"].is_string());
}

/// An LLM call's prompt and reply, 64 KB a field and several fields, are
/// stored whole: nothing on the way cuts a gen_ai attribute.
#[actix_web::test]
async fn otlp_gen_ai_fields_of_64_kb_are_stored_intact() {
    let db = TestDb::new().await;
    let token = create_test_token(&db.pool).await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP").await;
    let auth = format!("Sentry sentry_key={key}");

    let field = |fill: char| {
        let text: String = std::iter::repeat_n(fill, 64 * 1024 - 32).collect();
        json!([{ "role": "user", "parts": [{ "type": "text", "content": text }] }]).to_string()
    };
    let fields = [
        ("gen_ai.input.messages", field('a')),
        ("gen_ai.output.messages", field('b')),
        ("gen_ai.system_instructions", field('c')),
        ("gen_ai.tool.definitions", field('d')),
    ];
    let mut agent = span(AGENT, Some(ROOT), "chat fake-model-1", 3, 50, 400);
    let mut attributes = vec![
        kv("gen_ai.operation.name", json!({ "stringValue": "chat" })),
        kv(
            "gen_ai.request.model",
            json!({ "stringValue": "fake-model-1" }),
        ),
    ];
    for (name, value) in &fields {
        assert!(
            value.len() >= 64 * 1024 - 16,
            "{name} is {} bytes",
            value.len()
        );
        attributes.push(kv(name, json!({ "stringValue": value })));
    }
    agent["attributes"] = json!(attributes);
    let root = span(ROOT, None, "POST /runs", 2, 0, 500);

    let (status, body) = post(
        &db.pool,
        project_id,
        &auth,
        "application/json",
        export(vec![agent, root]),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, json!({}));

    let listed = get(
        &db.pool,
        &token,
        format!("/api/projects/{project_id}/transactions"),
    )
    .await;
    let id = listed["items"][0]["id"].as_str().unwrap();
    let detail = get(
        &db.pool,
        &token,
        format!("/api/projects/{project_id}/transactions/{id}"),
    )
    .await;
    let spans = detail["data"]["spans"].as_array().unwrap();
    let stored = spans.iter().find(|s| s["span_id"] == AGENT).unwrap();
    for (name, value) in &fields {
        assert_eq!(
            stored["data"][name].as_str().map(str::len),
            Some(value.len()),
            "{name}"
        );
        assert_eq!(stored["data"][name], json!(value), "{name}");
    }
}

const CHAT: &str = "1111111111111111";
const TURN_A: &str = "aaaaaaaaaaaaaaa1";
const STEP_A: &str = "aaaaaaaaaaaaaaa2";
const LATE_A: &str = "aaaaaaaaaaaaaaa3";
const TURN_B: &str = "bbbbbbbbbbbbbbb1";
const STEP_B: &str = "bbbbbbbbbbbbbbb2";
const STRAY: &str = "ccccccccccccccc2";

/// An AI turn as Kosmos sends it: a child of the chat's span, which is never
/// exported, linked to the request that started it.
fn turn(id: &str, name: &str, start_ms: u64) -> Value {
    let mut turn = span(id, Some(CHAT), name, 1, start_ms, start_ms + 300);
    turn["links"] = json!([{ "traceId": TRACE, "spanId": "2222222222222222" }]);
    turn
}

#[actix_web::test]
async fn otlp_each_linked_ai_turn_of_one_trace_is_its_own_transaction() {
    let db = TestDb::new().await;
    let token = create_test_token(&db.pool).await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP turns").await;
    let auth = format!("Sentry sentry_key={key}");

    let batches = [
        export(vec![
            span(STEP_A, Some(TURN_A), "llm.call", 1, 10, 50),
            span(STEP_B, Some(TURN_B), "build.step", 1, 1010, 1050),
            span(STRAY, Some("ccccccccccccccc1"), "stray", 1, 0, 5),
        ]),
        export(vec![turn(TURN_A, "ai.reply", 0)]),
        export(vec![turn(TURN_B, "ai.run", 1000)]),
        export(vec![span(LATE_A, Some(TURN_A), "llm.late", 1, 60, 90)]),
    ];
    for body in batches {
        let (status, body) = post(&db.pool, project_id, &auth, "application/json", body).await;
        assert_eq!(status, 200, "{body}");
    }

    let listed = get(
        &db.pool,
        &token,
        format!("/api/projects/{project_id}/transactions"),
    )
    .await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{listed}");
    for (name, expected) in [("ai.reply", vec![STEP_A, LATE_A]), ("ai.run", vec![STEP_B])] {
        let txn = items
            .iter()
            .find(|t| t["transaction_name"] == name)
            .unwrap_or_else(|| panic!("no {name} in {listed}"));
        let id = txn["id"].as_str().unwrap();
        let detail = get(
            &db.pool,
            &token,
            format!("/api/projects/{project_id}/transactions/{id}"),
        )
        .await;
        let mut ids: Vec<&str> = detail["data"]["spans"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["span_id"].as_str().unwrap())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, expected, "{name}");
    }
}

/// A provider call that failed with a 400, under an OK root.
fn failed_call() -> Vec<u8> {
    let root = span(ROOT, None, "POST /runs", 2, 0, 500);
    let mut call = span(AGENT, Some(ROOT), "chat fake-model-1", 3, 50, 400);
    call["attributes"] = json!([
        kv("gen_ai.agent.name", json!({ "stringValue": "planner" })),
        kv(
            "gen_ai.request.model",
            json!({ "stringValue": "fake-model-1" })
        ),
        kv("gen_ai.provider.name", json!({ "stringValue": "fakeai" }))
    ]);
    call["status"] = json!({ "code": 2, "message": "Bad Request" });
    call["events"] = json!([{
        "name": "exception",
        "timeUnixNano": "1",
        "attributes": [
            kv("exception.type", json!({ "stringValue": "AI_APICallError" })),
            kv("exception.message", json!({ "stringValue": "Bad Request: fake" }))
        ]
    }]);
    export(vec![root, call])
}

#[actix_web::test]
async fn otlp_error_span_becomes_one_issue_linked_to_its_trace() {
    let db = TestDb::new().await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP").await;
    let dir = tempfile::TempDir::new().unwrap();
    let app =
        crate::common::app_with_config(&db.pool, crate::common::config_with_ingest_dir(dir.path()))
            .await;
    for body in [root(), failed_call()] {
        let req = test::TestRequest::post()
            .uri(&format!("/api/{project_id}/otlp/v1/traces"))
            .insert_header(("X-Sentry-Auth", format!("Sentry sentry_key={key}")))
            .insert_header(("Content-Type", "application/json"))
            .set_payload(body)
            .to_request();
        assert_eq!(test::call_service(&app, req).await.status(), 200);
    }

    let issues: Vec<(String, String)> = crate::common::eventually(|| async {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT calculated_type, calculated_value FROM issues WHERE project_id = $1",
        )
        .bind(project_id)
        .fetch_all(&db.pool)
        .await
        .unwrap();
        (!rows.is_empty() && !crate::common::has_files(dir.path())).then_some(rows)
    })
    .await;
    assert_eq!(
        issues,
        vec![(
            "AI_APICallError".to_string(),
            "Bad Request: fake".to_string()
        )]
    );
    let ids: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM events WHERE project_id = $1")
        .bind(project_id)
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert_eq!(ids.len(), 1, "OK spans make no event");
    let event = crate::common::stored_json(&db.pool, "events", ids[0]).await;
    assert_eq!(event["contexts"]["trace"]["trace_id"], TRACE);
    assert_eq!(event["contexts"]["trace"]["span_id"], AGENT);
    assert_eq!(event["release"], "kosmos-test@0.0.1");
    assert_eq!(event["environment"], "test");
    assert_eq!(event["tags"]["gen_ai.request.model"], "fake-model-1");
}

#[actix_web::test]
async fn otlp_spans_go_through_the_projects_data_scrubbing() {
    let db = TestDb::new().await;
    let (project_id, key) = create_ingest_project(&db.pool, "OTLP").await;
    let config = rustrak::config::Config {
        scrub_data: true,
        scrub_defaults: true,
        ..crate::common::config()
    };
    let app = crate::common::app_with_config(&db.pool, config).await;
    let mut call = span(ROOT, None, "POST /login", 2, 0, 500);
    call["attributes"] = json!([
        kv("password", json!({ "stringValue": "hunter2-secret" })),
        kv("plan", json!({ "stringValue": "yearly-plan" }))
    ]);
    let req = test::TestRequest::post()
        .uri(&format!("/api/{project_id}/otlp/v1/traces"))
        .insert_header(("X-Sentry-Auth", format!("Sentry sentry_key={key}")))
        .insert_header(("Content-Type", "application/json"))
        .set_payload(export(vec![call]))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 200);

    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM transactions WHERE project_id = $1")
        .bind(project_id)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    let stored = crate::common::stored_json(&db.pool, "transactions", id)
        .await
        .to_string();
    assert!(stored.contains("yearly-plan"), "{stored}");
    assert!(!stored.contains("hunter2-secret"), "{stored}");
}

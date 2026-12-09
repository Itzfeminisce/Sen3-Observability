//! OTLP/HTTP JSON traces as the Spans Protocol v2 entries they are stored as.

use rustrak::ingest::otlp::{self, OtlpSpan};
use serde_json::{Value, json};

const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";
const ROOT: &str = "b7ad6b7169203331";
const CHILD: &str = "00f067aa0ba902b7";
const GRANDCHILD: &str = "53995c3f42cd8ad8";

fn span(span_id: &str, parent: Option<&str>, name: &str, extra: Value) -> Value {
    let mut span = json!({
        "traceId": TRACE,
        "spanId": span_id,
        "name": name,
        "kind": 1,
        "startTimeUnixNano": "1700000000000000000",
        "endTimeUnixNano": "1700000000250000000",
        "attributes": [],
        "status": { "code": 1 }
    });
    if let Some(parent) = parent {
        span["parentSpanId"] = json!(parent);
    }
    for (key, value) in extra.as_object().unwrap() {
        span[key] = value.clone();
    }
    span
}

fn request(spans: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "resourceSpans": [{
            "resource": { "attributes": [
                { "key": "service.name", "value": { "stringValue": "kosmos" } },
                { "key": "service.version", "value": { "stringValue": "1.2.3" } },
                { "key": "deployment.environment.name", "value": { "stringValue": "staging" } }
            ] },
            "scopeSpans": [{ "scope": { "name": "effect" }, "spans": spans }]
        }]
    }))
    .unwrap()
}

fn by_id<'a>(spans: &'a [OtlpSpan], id: &str) -> &'a OtlpSpan {
    spans.iter().find(|s| s.span_id == id).unwrap()
}

fn attr(entry: &Value, key: &str) -> Value {
    entry["attributes"][key]["value"].clone()
}

#[test]
fn otlp_root_span_is_a_segment_with_the_resource_as_release_and_environment() {
    let batch = otlp::convert(&request(vec![span(
        ROOT,
        None,
        "GET /runs",
        json!({ "kind": 2, "attributes": [
            { "key": "http.request.method", "value": { "stringValue": "GET" } },
            { "key": "http.response.status_code", "value": { "intValue": "200" } }
        ] }),
    )]))
    .unwrap();
    assert_eq!(batch.rejected, 0);
    let root = by_id(&batch.spans, ROOT);
    assert!(root.is_segment);
    assert_eq!(root.segment_id.as_deref(), Some(ROOT));
    let entry = root.entry();
    assert_eq!(entry["trace_id"], TRACE);
    assert_eq!(entry["name"], "GET /runs");
    assert_eq!(entry["is_segment"], true);
    assert_eq!(entry["status"], "ok");
    assert_eq!(entry["start_timestamp"], "2023-11-14T22:13:20.000000000Z");
    assert_eq!(entry["end_timestamp"], "2023-11-14T22:13:20.250000000Z");
    assert_eq!(attr(&entry, "sentry.release"), "kosmos@1.2.3");
    assert_eq!(attr(&entry, "sentry.environment"), "staging");
    assert_eq!(attr(&entry, "sentry.segment.id"), ROOT);
    assert_eq!(attr(&entry, "sentry.kind"), "server");
    assert_eq!(attr(&entry, "service.name"), "kosmos");
    assert_eq!(attr(&entry, "http.response.status_code"), 200);
    assert_eq!(
        entry["attributes"]["http.response.status_code"]["type"],
        "integer"
    );
}

#[test]
fn otlp_children_find_their_segment_through_their_parents_in_the_batch() {
    let batch = otlp::convert(&request(vec![
        span(GRANDCHILD, Some(CHILD), "db.query", json!({})),
        span(CHILD, Some(ROOT), "handler", json!({})),
        span(ROOT, None, "GET /runs", json!({})),
    ]))
    .unwrap();
    for id in [CHILD, GRANDCHILD] {
        let child = by_id(&batch.spans, id);
        assert!(!child.is_segment);
        assert_eq!(child.segment_id.as_deref(), Some(ROOT));
        assert_eq!(child.missing_parent, None);
        assert_eq!(attr(&child.entry(), "sentry.segment.id"), ROOT);
    }
    assert_eq!(otlp::roots(&batch.spans), vec![(TRACE, ROOT)]);
}

#[test]
fn otlp_a_span_whose_parent_is_not_in_the_batch_names_the_missing_parent() {
    let batch = otlp::convert(&request(vec![
        span(GRANDCHILD, Some(CHILD), "db.query", json!({})),
        span(CHILD, Some(ROOT), "handler", json!({})),
    ]))
    .unwrap();
    for id in [CHILD, GRANDCHILD] {
        let span = by_id(&batch.spans, id);
        assert_eq!(span.segment_id, None);
        assert_eq!(span.missing_parent.as_deref(), Some(ROOT));
        assert!(
            span.entry()["attributes"]
                .get("sentry.segment.id")
                .is_none()
        );
    }
    assert!(otlp::roots(&batch.spans).is_empty());
}

#[test]
fn otlp_error_status_and_exception_event_are_kept() {
    let batch = otlp::convert(&request(vec![span(
        CHILD,
        Some(ROOT),
        "tool.fail",
        json!({
            "status": { "code": 2, "message": "boom" },
            "events": [{
                "name": "exception",
                "timeUnixNano": "1700000000100000000",
                "attributes": [
                    { "key": "exception.type", "value": { "stringValue": "FakeError" } },
                    { "key": "exception.message", "value": { "stringValue": "boom" } }
                ]
            }]
        }),
    )]))
    .unwrap();
    let entry = batch.spans[0].entry();
    assert_eq!(entry["status"], "error");
    assert_eq!(attr(&entry, "sentry.status.message"), "boom");
    assert_eq!(attr(&entry, "exception.type"), "FakeError");
    assert_eq!(attr(&entry, "exception.message"), "boom");
}

#[test]
fn otlp_gen_ai_attributes_pass_through_typed() {
    let batch = otlp::convert(&request(vec![span(
        CHILD,
        Some(ROOT),
        "invoke_agent planner",
        json!({ "attributes": [
            { "key": "gen_ai.operation.name", "value": { "stringValue": "invoke_agent" } },
            { "key": "gen_ai.agent.name", "value": { "stringValue": "planner" } },
            { "key": "gen_ai.request.model", "value": { "stringValue": "fake-model-1" } },
            { "key": "gen_ai.usage.input_tokens", "value": { "intValue": 12 } },
            { "key": "gen_ai.usage.output_tokens", "value": { "intValue": "34" } },
            { "key": "temperature", "value": { "doubleValue": 0.5 } },
            { "key": "streamed", "value": { "boolValue": true } },
            { "key": "tags", "value": { "arrayValue": { "values": [
                { "stringValue": "a" }, { "stringValue": "b" }
            ] } } },
            { "key": "nested", "value": { "kvlistValue": { "values": [
                { "key": "k", "value": { "stringValue": "v" } }
            ] } } }
        ] }),
    )]))
    .unwrap();
    let entry = batch.spans[0].entry();
    let attrs = &entry["attributes"];
    assert_eq!(
        attrs["gen_ai.operation.name"],
        json!({"type": "string", "value": "invoke_agent"})
    );
    assert_eq!(
        attrs["gen_ai.usage.input_tokens"],
        json!({"type": "integer", "value": 12})
    );
    assert_eq!(
        attrs["gen_ai.usage.output_tokens"],
        json!({"type": "integer", "value": 34})
    );
    assert_eq!(
        attrs["temperature"],
        json!({"type": "double", "value": 0.5})
    );
    assert_eq!(attrs["streamed"], json!({"type": "boolean", "value": true}));
    assert_eq!(attrs["tags"], json!({"type": "array", "value": ["a", "b"]}));
    assert_eq!(
        attrs["nested"],
        json!({"type": "string", "value": "{\"k\":\"v\"}"})
    );
}

#[test]
fn otlp_spans_with_bad_ids_or_times_are_rejected_alone() {
    let batch = otlp::convert(&request(vec![
        span("nothex", None, "bad id", json!({})),
        span(CHILD, None, "ends first", json!({ "endTimeUnixNano": "1" })),
        span(ROOT, None, "fine", json!({})),
    ]))
    .unwrap();
    assert_eq!(batch.rejected, 2);
    assert!(batch.error_message.is_some());
    assert_eq!(batch.spans.len(), 1);
}

#[test]
fn otlp_body_that_is_not_an_export_request_is_an_error() {
    assert!(otlp::convert(b"not json").is_err());
    assert!(otlp::convert(b"{}").unwrap().spans.is_empty());
}

#[test]
fn otlp_envelope_carries_one_span_v2_item() {
    let batch = otlp::convert(&request(vec![span(ROOT, None, "GET /runs", json!({}))])).unwrap();
    let envelope = otlp::envelope(&batch.spans);
    let text = std::str::from_utf8(&envelope).unwrap();
    let mut lines = text.splitn(3, '\n');
    assert_eq!(lines.next(), Some("{}"));
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(header["type"], "span");
    assert_eq!(header["item_count"], 1);
    assert_eq!(
        header["content_type"],
        "application/vnd.sentry.items.span.v2+json"
    );
    let body: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
}

#[test]
fn otlp_platform_prefers_the_runtime_over_the_sdk_language() {
    let body = serde_json::to_vec(&json!({
        "resourceSpans": [{
            "resource": { "attributes": [
                { "key": "service.name", "value": { "stringValue": "kosmos" } },
                { "key": "telemetry.sdk.language", "value": { "stringValue": "nodejs" } },
                { "key": "process.runtime.name", "value": { "stringValue": "bun" } }
            ] },
            "scopeSpans": [{ "scope": { "name": "effect" }, "spans": [span(ROOT, None, "job.export", json!({}))] }]
        }]
    }))
    .unwrap();
    let batch = otlp::convert(&body).unwrap();
    assert_eq!(
        attr(&by_id(&batch.spans, ROOT).entry(), "sentry.platform"),
        "bun"
    );

    let batch = otlp::convert(&request(vec![span(ROOT, None, "job.export", json!({}))])).unwrap();
    assert_eq!(
        attr(&by_id(&batch.spans, ROOT).entry(), "sentry.platform"),
        "other"
    );
}

#[test]
fn otlp_a_server_span_named_by_method_takes_its_route() {
    let batch = otlp::convert(&request(vec![span(
        ROOT,
        None,
        "POST",
        json!({ "kind": 2, "attributes": [
            { "key": "http.route", "value": { "stringValue": "/api/v1/projects/:id/chat" } }
        ] }),
    )]))
    .unwrap();
    assert_eq!(
        by_id(&batch.spans, ROOT).entry()["name"],
        "POST /api/v1/projects/:id/chat"
    );

    let batch = otlp::convert(&request(vec![span(ROOT, None, "job.export", json!({}))])).unwrap();
    assert_eq!(by_id(&batch.spans, ROOT).entry()["name"], "job.export");
}

const EXTERNAL: &str = "1111111111111111";
const TURN_A: &str = "aaaaaaaaaaaaaaa1";
const TURN_B: &str = "bbbbbbbbbbbbbbb1";
const STEP_A: &str = "aaaaaaaaaaaaaaa2";
const STEP_B: &str = "bbbbbbbbbbbbbbb2";

fn link() -> Value {
    json!({ "links": [{ "traceId": TRACE, "spanId": "2222222222222222" }] })
}

fn settled(spans: Vec<Value>, stored: &[(&str, Option<&str>)]) -> Vec<OtlpSpan> {
    let mut batch = otlp::convert(&request(spans)).unwrap();
    let stored = stored
        .iter()
        .map(|(id, seg)| ((TRACE.to_owned(), id.to_string()), seg.map(str::to_owned)))
        .collect();
    otlp::settle(&mut batch.spans, &stored);
    batch.spans
}

#[test]
fn otlp_linked_turns_under_an_unexported_parent_are_each_a_segment() {
    let spans = settled(
        vec![
            span(STEP_A, Some(TURN_A), "llm.call", json!({})),
            span(TURN_A, Some(EXTERNAL), "ai.reply", link()),
            span(STEP_B, Some(TURN_B), "build.step", json!({})),
            span(TURN_B, Some(EXTERNAL), "ai.run", link()),
        ],
        &[],
    );
    for (turn, step) in [(TURN_A, STEP_A), (TURN_B, STEP_B)] {
        let root = by_id(&spans, turn);
        assert!(root.is_segment);
        assert_eq!(root.segment_id.as_deref(), Some(turn));
        assert_eq!(root.entry()["is_segment"], true);
        let child = by_id(&spans, step);
        assert!(!child.is_segment);
        assert_eq!(child.segment_id.as_deref(), Some(turn));
        assert_eq!(child.missing_parent, None);
    }
    assert_eq!(otlp::roots(&spans), vec![(TRACE, TURN_A), (TRACE, TURN_B)]);
}

#[test]
fn otlp_a_remote_parent_flag_still_makes_a_segment() {
    let spans = settled(
        vec![span(
            TURN_A,
            Some(EXTERNAL),
            "ai.reply",
            json!({ "flags": 0x300 }),
        )],
        &[],
    );
    assert!(by_id(&spans, TURN_A).is_segment);
}

#[test]
fn otlp_a_plain_orphan_stays_without_a_segment() {
    let spans = settled(vec![span(STEP_A, Some(TURN_A), "llm.call", json!({}))], &[]);
    let orphan = by_id(&spans, STEP_A);
    assert!(!orphan.is_segment);
    assert_eq!(orphan.segment_id, None);
    assert_eq!(orphan.missing_parent.as_deref(), Some(TURN_A));
    assert!(otlp::roots(&spans).is_empty());
}

#[test]
fn otlp_a_linked_span_with_a_stored_parent_joins_its_segment() {
    let spans = settled(
        vec![span(TURN_A, Some(EXTERNAL), "ai.reply", link())],
        &[(EXTERNAL, Some(ROOT))],
    );
    let span = by_id(&spans, TURN_A);
    assert!(!span.is_segment);
    assert_eq!(span.segment_id.as_deref(), Some(ROOT));
}

#[test]
fn otlp_orphans_are_claimed_only_by_the_root_their_parents_reach() {
    let spans = settled(vec![span(TURN_A, Some(EXTERNAL), "ai.reply", link())], &[]);
    let orphans = vec![
        (GRANDCHILD.to_owned(), Some(STEP_A.to_owned())),
        (STEP_A.to_owned(), Some(TURN_A.to_owned())),
        (STEP_B.to_owned(), Some(TURN_B.to_owned())),
        (CHILD.to_owned(), Some(EXTERNAL.to_owned())),
    ];
    let mut claims = otlp::claims(TRACE, &orphans, &spans);
    claims.sort_unstable();
    assert_eq!(
        claims,
        vec![
            (GRANDCHILD.to_owned(), TURN_A.to_owned()),
            (STEP_A.to_owned(), TURN_A.to_owned()),
        ]
    );
}

fn kv(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}

#[test]
fn otlp_error_span_maps_to_one_sentry_error_event() {
    let batch = otlp::convert(&request(vec![span(
        CHILD,
        Some(ROOT),
        "chat fake-model",
        json!({
            "attributes": [
                kv("gen_ai.agent.name", "planner"),
                kv("gen_ai.request.model", "fake-model-1"),
                kv("gen_ai.provider.name", "fakeai"),
                kv("error.type", "ShadowedType")
            ],
            "status": { "code": 2, "message": "status says 400" },
            "events": [
                { "name": "exception", "attributes": [
                    kv("exception.type", "AI_APICallError"),
                    kv("exception.message", "Bad Request: fake"),
                    kv("exception.stacktrace", "AI_APICallError: Bad Request\n    at call (fake.js:1:1)")
                ] },
                { "name": "exception", "attributes": [kv("exception.type", "Second")] }
            ]
        }),
    )]))
    .unwrap();
    let failed = by_id(&batch.spans, CHILD);
    let event = failed
        .error_event()
        .expect("an error span maps to an event");
    assert_eq!(event["level"], "error");
    assert_eq!(event["exception"]["values"].as_array().unwrap().len(), 1);
    assert_eq!(event["exception"]["values"][0]["type"], "AI_APICallError");
    assert_eq!(
        event["exception"]["values"][0]["value"],
        "Bad Request: fake"
    );
    assert_eq!(
        event["extra"]["exception.stacktrace"],
        "AI_APICallError: Bad Request\n    at call (fake.js:1:1)"
    );
    assert_eq!(event["contexts"]["trace"]["trace_id"], TRACE);
    assert_eq!(event["contexts"]["trace"]["span_id"], CHILD);
    assert_eq!(event["contexts"]["trace"]["parent_span_id"], ROOT);
    assert_eq!(event["release"], "kosmos@1.2.3");
    assert_eq!(event["environment"], "staging");
    assert_eq!(event["platform"], "other");
    assert_eq!(event["transaction"], "chat fake-model");
    assert_eq!(event["tags"]["gen_ai.agent.name"], "planner");
    assert_eq!(event["tags"]["gen_ai.request.model"], "fake-model-1");
    assert_eq!(event["tags"]["gen_ai.provider.name"], "fakeai");
    assert_eq!(event["timestamp"], "2023-11-14T22:13:20.250000000Z");
    let id = event["event_id"].as_str().unwrap();
    assert_eq!(id.len(), 32);
    // Deterministic, so a retried export does not double the event.
    let again = otlp::convert(&request(vec![span(
        CHILD,
        Some(ROOT),
        "x",
        json!({ "status": { "code": 2 } }),
    )]))
    .unwrap();
    assert_eq!(
        by_id(&again.spans, CHILD).error_event().unwrap()["event_id"],
        id
    );
}

#[test]
fn otlp_error_event_falls_back_to_error_type_then_span_name() {
    let batch = otlp::convert(&request(vec![
        span(
            CHILD,
            Some(ROOT),
            "call provider",
            json!({
                "attributes": [kv("error.type", "HttpError")],
                "status": { "code": "STATUS_CODE_ERROR", "message": "400 Bad Request" }
            }),
        ),
        span(
            GRANDCHILD,
            Some(ROOT),
            "call provider",
            json!({ "status": { "code": 2 } }),
        ),
    ]))
    .unwrap();
    let typed = by_id(&batch.spans, CHILD).error_event().unwrap();
    assert_eq!(typed["exception"]["values"][0]["type"], "HttpError");
    assert_eq!(typed["exception"]["values"][0]["value"], "400 Bad Request");
    assert!(typed.get("extra").is_none());
    let named = by_id(&batch.spans, GRANDCHILD).error_event().unwrap();
    assert_eq!(named["exception"]["values"][0]["type"], "call provider");
    assert!(named["exception"]["values"][0].get("value").is_none());
}

#[test]
fn otlp_exception_event_on_an_ok_span_still_maps_and_ok_spans_do_not() {
    let batch = otlp::convert(&request(vec![
        span(
            CHILD,
            Some(ROOT),
            "work",
            json!({ "events": [{ "name": "exception", "attributes": [kv("exception.type", "Boom")] }] }),
        ),
        span(GRANDCHILD, Some(ROOT), "fine", json!({})),
        span(ROOT, None, "unset", json!({ "status": {} })),
    ]))
    .unwrap();
    let event = by_id(&batch.spans, CHILD).error_event().unwrap();
    assert_eq!(event["exception"]["values"][0]["type"], "Boom");
    assert!(by_id(&batch.spans, GRANDCHILD).error_event().is_none());
    assert!(by_id(&batch.spans, ROOT).error_event().is_none());
}

#[test]
fn otlp_error_event_text_is_clipped_and_wrapped_in_an_event_envelope() {
    let long = "é".repeat(200_000);
    let batch = otlp::convert(&request(vec![span(
        CHILD,
        Some(ROOT),
        "work",
        json!({
            "status": { "code": 2, "message": long },
            "events": [{ "name": "exception", "attributes": [kv("exception.stacktrace", &long)] }]
        }),
    )]))
    .unwrap();
    let event = by_id(&batch.spans, CHILD).error_event().unwrap();
    let value = event["exception"]["values"][0]["value"].as_str().unwrap();
    assert!(value.len() <= otlp::ERROR_VALUE_BYTES);
    let stack = event["extra"]["exception.stacktrace"].as_str().unwrap();
    assert!(stack.len() <= otlp::ERROR_STACKTRACE_BYTES);

    let envelope = otlp::error_envelope(event);
    let text = std::str::from_utf8(&envelope).unwrap();
    let mut lines = text.lines();
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(header["event_id"], event["event_id"]);
    let item: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(item["type"], "event");
    let body = lines.next().unwrap();
    assert_eq!(item["length"], body.len());
    assert_eq!(serde_json::from_str::<Value>(body).unwrap(), *event);
}

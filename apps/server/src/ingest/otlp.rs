//! OTLP/HTTP JSON traces (`ExportTraceServiceRequest`, the OTel spec's JSON
//! mapping) as Spans Protocol v2 entries, the format Rustrak already stores
//! standalone spans in. Pure: the route resolves what a batch cannot.
//!
//! A span with no parent (or a remote one) is a segment root, which the v2
//! processor stores as a transaction; the others carry `sentry.segment.id`
//! when their parent chain reaches a root in the same batch.

use crate::error::{AppError, AppResult};
use crate::ingest::envelope::SPAN_V2_CONTENT_TYPE;
use bytes::Bytes;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub mod logs;

/// Entries per container, the most one container may hold.
const CONTAINER_ENTRIES: usize = crate::models::MAX_CONTAINER_ITEMS;

/// Bytes per container, under Relay's 12 MiB `max_container_size` that the
/// envelope parser holds each item to.
pub const CONTAINER_BYTES: usize = 8 * 1024 * 1024;

/// `SPAN_FLAGS_CONTEXT_HAS_IS_REMOTE_MASK | SPAN_FLAGS_CONTEXT_IS_REMOTE_MASK`.
const REMOTE_PARENT: u32 = 0x300;

/// Bytes kept of a failed span's exception message.
pub const ERROR_VALUE_BYTES: usize = 8 * 1024;

/// Bytes kept of a failed span's raw stack trace.
pub const ERROR_STACKTRACE_BYTES: usize = 64 * 1024;

/// Span attributes a failed span's error event carries as tags.
const ERROR_TAGS: [&str; 4] = [
    "gen_ai.agent.name",
    "gen_ai.request.model",
    "gen_ai.provider.name",
    "gen_ai.system",
];

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ExportRequest {
    resource_spans: Vec<ResourceSpans>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ResourceSpans {
    resource: Resource,
    scope_spans: Vec<ScopeSpans>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Resource {
    attributes: Vec<KeyValue>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ScopeSpans {
    scope: Scope,
    spans: Vec<Span>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Scope {
    name: Option<String>,
    version: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Span {
    trace_id: String,
    span_id: String,
    parent_span_id: Option<String>,
    flags: Option<u32>,
    name: Option<String>,
    kind: Option<Value>,
    start_time_unix_nano: Option<Value>,
    end_time_unix_nano: Option<Value>,
    attributes: Vec<KeyValue>,
    events: Vec<Event>,
    status: Option<Status>,
    links: Vec<Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Event {
    name: String,
    attributes: Vec<KeyValue>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Status {
    code: Option<Value>,
    message: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct KeyValue {
    key: String,
    value: Option<Value>,
}

/// One converted span, and what is known about its segment.
#[derive(Debug, Clone)]
pub struct OtlpSpan {
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub is_segment: bool,
    /// The root it belongs to, when the batch says.
    pub segment_id: Option<String>,
    /// The first ancestor missing from the batch, when the chain leaves it.
    pub missing_parent: Option<String>,
    /// Carries a span link, as a unit of work started under a parent that is
    /// never exported does: Kosmos links each AI turn to the request that
    /// started it.
    linked: bool,
    entry: Value,
    error_event: Option<Value>,
}

impl OtlpSpan {
    /// The Spans Protocol v2 entry, with `sentry.segment.id` once known.
    pub fn entry(&self) -> Value {
        let mut entry = self.entry.clone();
        if let Some(segment) = &self.segment_id {
            entry["attributes"]
                .as_object_mut()
                .map(|attrs| attrs.insert("sentry.segment.id".into(), typed_str(segment)));
        }
        entry
    }

    /// The Sentry error event a failed span also becomes, so it groups into
    /// an issue.
    pub fn error_event(&self) -> Option<&Value> {
        self.error_event.as_ref()
    }
}

/// What a request converts to.
#[derive(Debug, Default)]
pub struct Conversion {
    pub spans: Vec<OtlpSpan>,
    pub rejected: u64,
    pub error_message: Option<String>,
}

/// Converts an OTLP JSON body. A malformed span is counted in `rejected`
/// and the rest are kept; a body that is not an export request is an error.
pub fn convert(body: &[u8]) -> AppResult<Conversion> {
    let request: ExportRequest = serde_json::from_slice(body)
        .map_err(|e| AppError::Validation(format!("Invalid OTLP JSON: {e}")))?;
    let mut out = Conversion::default();
    for resource_spans in request.resource_spans {
        let resource = attributes(&resource_spans.resource.attributes);
        let derived = resource_derived(&resource);
        for scope_spans in resource_spans.scope_spans {
            for span in scope_spans.spans {
                match convert_span(span, &resource, &derived, &scope_spans.scope) {
                    Ok(span) => out.spans.push(span),
                    Err(reason) => {
                        out.rejected += 1;
                        out.error_message.get_or_insert(reason);
                    }
                }
            }
        }
    }
    resolve_segments(&mut out.spans);
    Ok(out)
}

/// The segment roots in the batch, by trace.
pub fn roots(spans: &[OtlpSpan]) -> Vec<(&str, &str)> {
    let mut roots: Vec<_> = spans
        .iter()
        .filter(|s| s.is_segment)
        .map(|s| (s.trace_id.as_str(), s.span_id.as_str()))
        .collect();
    roots.sort_unstable();
    roots
}

/// Settles the spans whose chain leaves the batch, given `stored`: for each
/// missing parent found in storage, the segment it was stored with.
///
/// A linked span whose parent is in neither roots its own segment, and its
/// descendants in the batch join it: the parent is one no exporter sends,
/// shared by every turn of a chat. The rest take their stored parent's
/// segment.
pub fn settle(spans: &mut [OtlpSpan], stored: &HashMap<(String, String), Option<String>>) {
    let mut promoted = false;
    for span in spans.iter_mut().filter(|s| !s.is_segment && s.linked) {
        let Some(parent) = span.missing_parent.clone() else {
            continue;
        };
        if span.parent_span_id.as_ref() == Some(&parent)
            && !stored.contains_key(&(span.trace_id.clone(), parent))
        {
            span.is_segment = true;
            span.segment_id = Some(span.span_id.clone());
            span.missing_parent = None;
            span.entry["is_segment"] = Value::Bool(true);
            promoted = true;
        }
    }
    if promoted {
        resolve_segments(spans);
    }
    for span in spans.iter_mut().filter(|s| s.segment_id.is_none()) {
        if let Some(parent) = &span.missing_parent {
            span.segment_id = stored
                .get(&(span.trace_id.clone(), parent.clone()))
                .cloned()
                .flatten();
        }
    }
}

/// Which of `orphans` (stored span id and parent, with no segment) the batch
/// settles: those whose parent chain, through other orphans, reaches a span
/// of the batch that has a segment, take that segment. Each turn of a trace
/// claims its own spans and no other turn's.
pub fn claims(
    trace_id: &str,
    orphans: &[(String, Option<String>)],
    spans: &[OtlpSpan],
) -> Vec<(String, String)> {
    let parents: HashMap<&str, Option<&str>> = orphans
        .iter()
        .map(|(id, parent)| (id.as_str(), parent.as_deref()))
        .collect();
    let segments: HashMap<&str, &str> = spans
        .iter()
        .filter(|s| s.trace_id == trace_id)
        .filter_map(|s| Some((s.span_id.as_str(), s.segment_id.as_deref()?)))
        .collect();
    let mut out = Vec::new();
    for (id, _) in orphans {
        let mut current = id.as_str();
        // A cycle cannot outlast one step per orphan.
        for _ in 0..=orphans.len() {
            let Some(parent) = parents.get(current).copied().flatten() else {
                break;
            };
            if let Some(segment) = segments.get(parent) {
                out.push((id.clone(), (*segment).to_owned()));
                break;
            }
            current = parent;
        }
    }
    out
}

/// An envelope of v2 span containers, which the envelope pipeline ingests.
pub fn envelope(spans: &[OtlpSpan]) -> Bytes {
    containers(
        spans.iter().map(OtlpSpan::entry),
        r#"{"version":2,"items":["#,
        json!({ "type": "span", "content_type": SPAN_V2_CONTENT_TYPE }),
    )
}

/// A one-event envelope of `event`, as `OtlpSpan::error_event` builds it.
pub fn error_envelope(event: &Value) -> Bytes {
    let body = event.to_string();
    let mut out = json!({ "event_id": event["event_id"] }).to_string();
    out.push('\n');
    out.push_str(&json!({ "type": "event", "length": body.len() }).to_string());
    out.push('\n');
    out.push_str(&body);
    out.push('\n');
    Bytes::from(out)
}

/// Item containers of `entries`, split by count and by size, each header
/// counting its entries: the parser holds a container to a per-entry average.
/// `open` starts a container's body up to its first entry.
fn containers(entries: impl Iterator<Item = Value>, open: &str, header: Value) -> Bytes {
    let mut out = b"{}\n".to_vec();
    let flush = |chunk: &mut Vec<String>, out: &mut Vec<u8>| {
        if chunk.is_empty() {
            return;
        }
        let body = format!("{open}{}]}}", chunk.join(","));
        let mut header = header.clone();
        header["item_count"] = json!(chunk.len());
        header["length"] = json!(body.len());
        out.extend_from_slice(header.to_string().as_bytes());
        out.push(b'\n');
        out.extend_from_slice(body.as_bytes());
        out.push(b'\n');
        chunk.clear();
    };
    let mut chunk: Vec<String> = Vec::new();
    let mut size = 0;
    for entry in entries {
        let entry = entry.to_string();
        if chunk.len() == CONTAINER_ENTRIES
            || (!chunk.is_empty() && size + entry.len() > CONTAINER_BYTES)
        {
            flush(&mut chunk, &mut out);
            size = 0;
        }
        size += entry.len() + 1;
        chunk.push(entry);
    }
    flush(&mut chunk, &mut out);
    Bytes::from(out)
}

fn is_hex_id(id: &str, len: usize) -> bool {
    id.len() == len && id.bytes().all(|b| b.is_ascii_hexdigit()) && id.bytes().any(|b| b != b'0')
}

fn convert_span(
    span: Span,
    resource: &Map<String, Value>,
    derived: &Map<String, Value>,
    scope: &Scope,
) -> Result<OtlpSpan, String> {
    let trace_id = span.trace_id.to_ascii_lowercase();
    let span_id = span.span_id.to_ascii_lowercase();
    if !is_hex_id(&trace_id, 32) || !is_hex_id(&span_id, 16) {
        return Err(format!(
            "span {:?}: traceId or spanId is not hex",
            span.span_id
        ));
    }
    let parent_span_id = span
        .parent_span_id
        .map(|p| p.to_ascii_lowercase())
        .filter(|p| !p.is_empty());
    let (Some(start), Some(end)) = (
        span.start_time_unix_nano.as_ref().and_then(nanos),
        span.end_time_unix_nano.as_ref().and_then(nanos),
    ) else {
        return Err(format!("span {span_id}: missing start or end time"));
    };
    if start > end {
        return Err(format!("span {span_id}: ends before it starts"));
    }
    let is_segment = parent_span_id.is_none()
        || span
            .flags
            .is_some_and(|f| f & REMOTE_PARENT == REMOTE_PARENT);

    // Resource first, then what it implies, then the span's own: the most
    // specific wins.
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
    if let Some(kind) = span.kind.as_ref().and_then(kind_name) {
        attrs.insert("sentry.kind".into(), typed_str(kind));
    }
    attrs.extend(attributes(&span.attributes));
    let exception = span
        .events
        .iter()
        .find(|e| e.name == "exception")
        .map(|e| attributes(&e.attributes));
    for event in &span.events {
        if event.name == "exception" {
            for (key, value) in attributes(&event.attributes) {
                attrs.entry(key).or_insert(value);
            }
        }
    }
    let linked = !span.links.is_empty();
    let error = span
        .status
        .as_ref()
        .and_then(|s| s.code.as_ref())
        .is_some_and(|code| code == 2 || code == "STATUS_CODE_ERROR");
    let status_message = span
        .status
        .and_then(|s| s.message)
        .filter(|m| !m.is_empty());
    if let Some(message) = &status_message {
        attrs.insert("sentry.status.message".into(), typed_str(message));
    }

    // Servers that name a span before routing (Effect: the bare method) set
    // `http.route` later; "POST /api/x/:id" is the name people search for.
    let route = attrs.get("http.route").and_then(|v| v["value"].as_str());
    let name = match (span.name.as_deref(), route) {
        (Some(method), Some(route)) if !method.contains(' ') && !route.is_empty() => {
            Some(format!("{method} {route}"))
        }
        (name, _) => name.map(str::to_owned),
    };

    let at = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Nanos, true);
    let entry = json!({
        "trace_id": trace_id,
        "span_id": span_id,
        "parent_span_id": parent_span_id,
        "name": name,
        "status": if error { "error" } else { "ok" },
        "is_segment": is_segment,
        "start_timestamp": at(start),
        "end_timestamp": at(end),
        "attributes": attrs,
    });
    let error_event = (error || exception.is_some()).then(|| {
        error_event(
            &entry,
            exception.as_ref(),
            status_message.as_deref(),
            span.name.as_deref(),
        )
    });
    Ok(OtlpSpan {
        segment_id: is_segment.then(|| span_id.clone()),
        trace_id,
        span_id,
        parent_span_id,
        is_segment,
        missing_parent: None,
        linked,
        entry,
        error_event,
    })
}

/// A Sentry error event for a failed span `entry`: the type from its first
/// `exception` event, else `error.type`, else the span's name.
fn error_event(
    entry: &Value,
    exception: Option<&Map<String, Value>>,
    status_message: Option<&str>,
    span_name: Option<&str>,
) -> Value {
    let attrs = &entry["attributes"];
    let attr = |key: &str| attrs[key]["value"].as_str().filter(|v| !v.is_empty());
    let raised =
        |key: &str| exception.and_then(|e| e.get(key)?["value"].as_str().filter(|v| !v.is_empty()));
    let kind = raised("exception.type")
        .or_else(|| attr("error.type"))
        .or(span_name.filter(|n| !n.is_empty()))
        .unwrap_or("Error");
    let mut value = json!({ "type": clip(kind, ERROR_VALUE_BYTES) });
    if let Some(message) = raised("exception.message").or(status_message) {
        value["value"] = json!(clip(message, ERROR_VALUE_BYTES));
    }
    let trace_id = entry["trace_id"].as_str().unwrap_or_default();
    let span_id = entry["span_id"].as_str().unwrap_or_default();
    let digest = Sha256::digest(format!("otlp-error:{trace_id}:{span_id}"));
    let event_id: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    let tags: Map<String, Value> = ERROR_TAGS
        .iter()
        .filter_map(|key| Some(((*key).to_string(), json!(attr(key)?))))
        .collect();
    let mut event = json!({
        "event_id": event_id,
        "timestamp": entry["end_timestamp"],
        "level": "error",
        "platform": attr("sentry.platform").unwrap_or("other"),
        "transaction": entry["name"],
        "exception": { "values": [value] },
        "contexts": { "trace": {
            "trace_id": trace_id,
            "span_id": span_id,
            "parent_span_id": entry["parent_span_id"],
            "status": "internal_error",
        } },
        "tags": tags,
    });
    for (field, key) in [
        ("release", "sentry.release"),
        ("environment", "sentry.environment"),
    ] {
        if let Some(text) = attr(key) {
            event[field] = json!(text);
        }
    }
    if let Some(name) = attr("sentry.sdk.name") {
        event["sdk"] = json!({ "name": name, "version": attr("sentry.sdk.version").unwrap_or("") });
    }
    if let Some(stack) = raised("exception.stacktrace") {
        event["extra"] = json!({ "exception.stacktrace": clip(stack, ERROR_STACKTRACE_BYTES) });
    }
    event
}

/// `text` cut to at most `max` bytes on a character boundary.
fn clip(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

/// Walks each span up its parents in the batch to its root.
fn resolve_segments(spans: &mut [OtlpSpan]) {
    let index: HashMap<(String, String), usize> = spans
        .iter()
        .enumerate()
        .map(|(i, s)| ((s.trace_id.clone(), s.span_id.clone()), i))
        .collect();
    for i in 0..spans.len() {
        if spans[i].is_segment {
            continue;
        }
        spans[i].segment_id = None;
        spans[i].missing_parent = None;
        let mut current = i;
        // A cycle cannot outlast one step per span.
        for _ in 0..=spans.len() {
            let span = &spans[current];
            if span.is_segment {
                spans[i].segment_id = Some(span.span_id.clone());
                break;
            }
            let Some(parent) = span.parent_span_id.clone() else {
                break;
            };
            match index.get(&(span.trace_id.clone(), parent.clone())) {
                Some(&next) => current = next,
                None => {
                    spans[i].missing_parent = Some(parent);
                    break;
                }
            }
        }
    }
}

/// `service.*` and `deployment.environment*` as what Sentry calls them.
fn resource_derived(resource: &Map<String, Value>) -> Map<String, Value> {
    let text = |key: &str| resource.get(key).and_then(|v| v["value"].as_str());
    let mut derived = Map::new();
    let release = match (text("service.name"), text("service.version")) {
        (Some(name), Some(version)) => Some(format!("{name}@{version}")),
        (name, version) => name.or(version).map(str::to_string),
    };
    if let Some(release) = release {
        derived.insert("sentry.release".into(), typed_str(&release));
    }
    if let Some(env) = text("deployment.environment.name").or(text("deployment.environment")) {
        derived.insert("sentry.environment".into(), typed_str(env));
    }
    if let Some(sdk) = text("telemetry.sdk.name") {
        derived.insert("sentry.sdk.name".into(), typed_str(sdk));
    }
    if let Some(version) = text("telemetry.sdk.version") {
        derived.insert("sentry.sdk.version".into(), typed_str(version));
    }
    let platform = match text("process.runtime.name").or(text("telemetry.sdk.language")) {
        Some("nodejs" | "node") => "node",
        Some("webjs" | "js") => "javascript",
        Some(other) => other,
        None => "other",
    };
    derived.insert("sentry.platform".into(), typed_str(platform));
    derived
}

fn kind_name(kind: &Value) -> Option<&'static str> {
    let number = kind.as_u64().or_else(|| {
        let name = kind.as_str()?;
        [
            "SPAN_KIND_UNSPECIFIED",
            "SPAN_KIND_INTERNAL",
            "SPAN_KIND_SERVER",
            "SPAN_KIND_CLIENT",
            "SPAN_KIND_PRODUCER",
            "SPAN_KIND_CONSUMER",
        ]
        .iter()
        .position(|k| *k == name)
        .map(|n| n as u64)
    })?;
    match number {
        1 => Some("internal"),
        2 => Some("server"),
        3 => Some("client"),
        4 => Some("producer"),
        5 => Some("consumer"),
        _ => None,
    }
}

/// Unix nanoseconds, sent as a string (int64 in proto3 JSON) or a number.
fn nanos(raw: &Value) -> Option<DateTime<Utc>> {
    let nanos: u64 = match raw {
        Value::String(s) => s.parse().ok()?,
        other => other.as_u64()?,
    };
    let at = DateTime::from_timestamp(
        (nanos / 1_000_000_000) as i64,
        (nanos % 1_000_000_000) as u32,
    )?;
    (at > DateTime::UNIX_EPOCH).then_some(at)
}

fn typed_str(value: &str) -> Value {
    json!({ "type": "string", "value": value })
}

/// OTLP `KeyValue`s as v2's typed attributes. Nested values become JSON text,
/// since a v2 attribute holds no object.
fn attributes(pairs: &[KeyValue]) -> Map<String, Value> {
    pairs
        .iter()
        .filter(|kv| !kv.key.is_empty())
        .filter_map(|kv| Some((kv.key.clone(), typed(kv.value.as_ref()?)?)))
        .collect()
}

fn typed(any: &Value) -> Option<Value> {
    let (ty, value) = if let Some(s) = any.get("stringValue") {
        ("string", s.clone())
    } else if let Some(b) = any.get("boolValue") {
        ("boolean", Value::Bool(b.as_bool()?))
    } else if let Some(i) = any.get("intValue") {
        let n: i64 = match i {
            Value::String(s) => s.parse().ok()?,
            other => other.as_i64()?,
        };
        ("integer", json!(n))
    } else if let Some(d) = any.get("doubleValue") {
        let n = match d {
            Value::String(s) => s.parse().ok()?,
            other => other.as_f64()?,
        };
        if !n.is_finite() {
            return None;
        }
        ("double", json!(n))
    } else if let Some(array) = any.get("arrayValue") {
        let values = array["values"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        (
            "array",
            Value::Array(values.iter().filter_map(plain).collect()),
        )
    } else if any.get("kvlistValue").is_some() {
        ("string", Value::String(plain(any)?.to_string()))
    } else {
        ("string", any.get("bytesValue")?.clone())
    };
    if !value.is_string() && ty == "string" {
        return None;
    }
    Some(json!({ "type": ty, "value": value }))
}

/// An `AnyValue` as plain JSON.
fn plain(any: &Value) -> Option<Value> {
    if let Some(list) = any.get("kvlistValue") {
        let values = list["values"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let object: Map<String, Value> = values
            .iter()
            .filter_map(|kv| Some((kv["key"].as_str()?.to_string(), plain(&kv["value"])?)))
            .collect();
        return Some(Value::Object(object));
    }
    if let Some(bytes) = any.get("bytesValue") {
        return Some(bytes.clone());
    }
    if let Some(array) = any.get("arrayValue") {
        let values = array["values"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        return Some(Value::Array(values.iter().filter_map(plain).collect()));
    }
    typed(any).map(|t| t["value"].clone())
}

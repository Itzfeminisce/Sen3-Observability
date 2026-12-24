//! OTLP/HTTP JSON export: `POST /api/{project_id}/otlp/v1/traces` and
//! `/otlp/v1/logs`. Authenticated with the DSN's key like the envelope
//! endpoint; spans go through the same pipeline as Spans Protocol v2 and logs
//! as Sentry log items (`ingest::otlp`).

use actix_web::{HttpRequest, HttpResponse, http::header, web};
use chrono::Utc;
use std::collections::HashMap;

use crate::auth::SentryAuth;
use crate::config::Config;
use crate::db::DbPool;
use crate::digest::processors::Processors;
use crate::error::{AppResult, ErrorDetail, ErrorResponse};
use crate::ingest::decompression::LargeBodySlot;
use crate::ingest::otlp::{self, OtlpSpan};
use crate::ingest::{decompression, pipeline, read_body};
use crate::services::span_description::hex_id;
use crate::services::{CleanupJob, RateLimitService};
use bytes::Bytes;

/// `ExportTraceServiceResponse`: `{}`, or the spans that were not kept.
#[derive(serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct ExportResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    partial_success: Option<PartialSuccess>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PartialSuccess {
    /// int64, which proto3 JSON writes as a string.
    rejected_spans: String,
    error_message: String,
}

/// `ExportLogsServiceResponse`: `{}`, or the records that were not kept.
#[derive(serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct ExportLogsResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    partial_success: Option<LogsPartialSuccess>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LogsPartialSuccess {
    /// int64, which proto3 JSON writes as a string.
    rejected_log_records: String,
    error_message: String,
}

fn unsupported(message: &str) -> HttpResponse {
    HttpResponse::UnsupportedMediaType().json(ErrorResponse {
        error: ErrorDetail {
            error_type: "UnsupportedMediaType".into(),
            message: message.into(),
            fields: Vec::new(),
            incident_id: None,
        },
    })
}

/// The body of an export the project may send now, or the response that
/// turns it away: a media type other than JSON, an encoding, a quota.
async fn receive(
    config: &Config,
    req: &HttpRequest,
    auth: &SentryAuth,
    payload: web::Payload,
    processors: &Processors,
) -> AppResult<Result<(Bytes, LargeBodySlot), HttpResponse>> {
    let content_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !content_type.starts_with("application/json") {
        return Ok(Err(unsupported(
            "Only OTLP/HTTP JSON is accepted: send Content-Type application/json \
             (for Effect, OtlpSerialization.layerJson), not application/x-protobuf",
        )));
    }
    if !decompression::is_supported(decompression::content_encoding(req)?.as_deref()) {
        return Ok(Err(HttpResponse::UnsupportedMediaType()
            .insert_header((header::ACCEPT_ENCODING, decompression::ACCEPT_ENCODING))
            .finish()));
    }
    processors.admit(
        processors
            .errors
            .pending()
            .counts(auth.project.id)
            .installation,
    )?;
    let body = read_body(
        auth.project.id,
        req,
        payload,
        decompression::MAX_DECOMPRESSED_SIZE,
    )
    .await?;
    let pending = processors.errors.pending().counts(auth.project.id);
    if let Some(exceeded) = RateLimitService::check_quota(
        &auth.installation_quota,
        &crate::services::rate_limit::quota_project(&auth.project, || {
            processors.errors.own_quotas()
        }),
        &config.rate_limit,
        pending,
    ) {
        return Ok(Err(HttpResponse::TooManyRequests()
            .insert_header(("Retry-After", exceeded.retry_after.to_string()))
            .finish()));
    }
    Ok(Ok(body))
}

/// Runs `envelope` through the ingest pipeline; true when it was turned away.
async fn ingest(
    req: &HttpRequest,
    pool: &DbPool,
    config: &Config,
    auth: &SentryAuth,
    processors: &std::sync::Arc<Processors>,
    envelope: Bytes,
    large_body: LargeBodySlot,
) -> AppResult<bool> {
    let remote_addr = req
        .connection_info()
        .realip_remote_addr()
        .map(str::to_string);
    let shed = req
        .app_data::<web::Data<CleanupJob>>()
        .and_then(|job| job.rewriting())
        .map_or(&[][..], |table| pipeline::shed_by(&table));
    let (_, turned_away) = pipeline::process_envelope(
        processors,
        pool,
        &auth.project,
        envelope,
        remote_addr,
        &auth.project.data_scrubbing(&config.data_scrubbing()),
        Utc::now(),
        large_body,
        shed,
    )
    .await?;
    Ok(turned_away)
}

fn turned_away() -> HttpResponse {
    HttpResponse::TooManyRequests()
        .insert_header(("Retry-After", crate::error::RETRY_AFTER_SECS.to_string()))
        .finish()
}

pub async fn export_traces(
    pool: web::Data<DbPool>,
    config: web::Data<Config>,
    req: HttpRequest,
    auth: SentryAuth,
    payload: web::Payload,
    processors: web::Data<Processors>,
) -> AppResult<HttpResponse> {
    let (body, large_body) = match receive(&config, &req, &auth, payload, &processors).await? {
        Ok(body) => body,
        Err(response) => return Ok(response),
    };

    let mut batch = otlp::convert(&body)?;
    let pool = pool.get_ref();
    let stored = stored_segments(pool, auth.project.id, &batch.spans).await?;
    otlp::settle(&mut batch.spans, &stored);

    if !batch.spans.is_empty() {
        let envelope = otlp::envelope(&batch.spans);
        if ingest(
            &req,
            pool,
            &config,
            &auth,
            &processors,
            envelope,
            large_body,
        )
        .await?
        {
            return Ok(turned_away());
        }
        let mut traces: Vec<&str> = otlp::roots(&batch.spans)
            .into_iter()
            .map(|(trace, _)| trace)
            .collect();
        traces.dedup();
        for trace_id in traces {
            claim_orphans(pool, auth.project.id, trace_id, &batch.spans).await?;
        }
        // A failed span is also an error event, so it groups into an issue.
        for event in batch.spans.iter().filter_map(OtlpSpan::error_event) {
            let envelope = otlp::error_envelope(event);
            if ingest(&req, pool, &config, &auth, &processors, envelope, None).await? {
                return Ok(turned_away());
            }
        }
    }

    let partial_success = (batch.rejected > 0).then(|| PartialSuccess {
        rejected_spans: batch.rejected.to_string(),
        error_message: batch.error_message.unwrap_or_default(),
    });
    Ok(HttpResponse::Ok().json(ExportResponse { partial_success }))
}

/// OTLP logs, stored as Sentry log items.
pub async fn export_logs(
    pool: web::Data<DbPool>,
    config: web::Data<Config>,
    req: HttpRequest,
    auth: SentryAuth,
    payload: web::Payload,
    processors: web::Data<Processors>,
) -> AppResult<HttpResponse> {
    let (body, large_body) = match receive(&config, &req, &auth, payload, &processors).await? {
        Ok(body) => body,
        Err(response) => return Ok(response),
    };
    let batch = otlp::logs::convert(&body)?;
    if !batch.logs.is_empty() {
        let envelope = otlp::logs::envelope(&batch.logs);
        if ingest(
            &req,
            &pool,
            &config,
            &auth,
            &processors,
            envelope,
            large_body,
        )
        .await?
        {
            return Ok(turned_away());
        }
    }
    let partial_success = (batch.rejected > 0).then(|| LogsPartialSuccess {
        rejected_log_records: batch.rejected.to_string(),
        error_message: batch.error_message.unwrap_or_default(),
    });
    Ok(HttpResponse::Ok().json(ExportLogsResponse { partial_success }))
}

/// For each parent the batch is missing that an earlier request stored, the
/// segment it was stored with.
async fn stored_segments(
    pool: &DbPool,
    project_id: i32,
    spans: &[OtlpSpan],
) -> AppResult<HashMap<(String, String), Option<String>>> {
    let mut found = HashMap::new();
    for span in spans {
        let Some(parent) = span.missing_parent.clone() else {
            continue;
        };
        let key = (span.trace_id.clone(), parent);
        if found.contains_key(&key) {
            continue;
        }
        let row: Option<(Option<String>, Option<i64>)> = sqlx::query_as(
            "SELECT segment_id, segment_id_int FROM spans \
             WHERE project_id = $1 AND trace_id = $2 AND span_id = $3 LIMIT 1",
        )
        .bind(project_id)
        .bind(&key.0)
        .bind(&key.1)
        .fetch_optional(pool)
        .await?;
        if let Some((text, int)) = row {
            let segment = text.or_else(|| int.map(|id| format!("{:016x}", id as u64)));
            found.insert(key, segment);
        }
    }
    Ok(found)
}

/// Spans of the trace stored before their root arrived, with no segment, are
/// the root's when their parents lead to it: Effect exports a span when it
/// ends, children first, and one trace can hold many roots.
async fn claim_orphans(
    pool: &DbPool,
    project_id: i32,
    trace_id: &str,
    spans: &[OtlpSpan],
) -> AppResult<()> {
    let rows: Vec<(String, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT span_id, parent_span_id, parent_span_id_int FROM spans \
         WHERE project_id = $1 AND trace_id = $2 AND span_id IS NOT NULL \
         AND transaction_id IS NULL AND segment_id IS NULL AND segment_id_int IS NULL",
    )
    .bind(project_id)
    .bind(trace_id)
    .fetch_all(pool)
    .await?;
    let orphans: Vec<(String, Option<String>)> = rows
        .into_iter()
        .map(|(id, text, int)| {
            let parent = text.or_else(|| int.map(|p| format!("{:016x}", p as u64)));
            (id, parent)
        })
        .collect();
    for (span_id, segment) in otlp::claims(trace_id, &orphans, spans) {
        let int = hex_id(&segment);
        sqlx::query(
            "UPDATE spans SET segment_id = $4, segment_id_int = $5 \
             WHERE project_id = $1 AND trace_id = $2 AND span_id = $3 \
             AND transaction_id IS NULL AND segment_id IS NULL AND segment_id_int IS NULL",
        )
        .bind(project_id)
        .bind(trace_id)
        .bind(&span_id)
        .bind(int.is_none().then_some(segment.as_str()))
        .bind(int)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// OPTIONS for CORS preflight.
pub async fn options() -> HttpResponse {
    HttpResponse::Ok().finish()
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::resource("/api/{project_id}/otlp/v1/traces")
            .route(web::post().to(export_traces))
            .route(web::method(actix_web::http::Method::OPTIONS).to(options)),
    )
    .service(
        web::resource("/api/{project_id}/otlp/v1/logs")
            .route(web::post().to(export_logs))
            .route(web::method(actix_web::http::Method::OPTIONS).to(options)),
    );
}

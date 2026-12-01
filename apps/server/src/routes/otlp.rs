//! OTLP/HTTP JSON trace export: `POST /api/{project_id}/otlp/v1/traces`.
//! Authenticated with the DSN's key like the envelope endpoint; the spans go
//! through the same pipeline as Spans Protocol v2 (`ingest::otlp`).

use actix_web::{http::header, web, HttpRequest, HttpResponse};
use chrono::Utc;
use std::collections::HashMap;

use crate::auth::SentryAuth;
use crate::config::Config;
use crate::db::DbPool;
use crate::digest::processors::Processors;
use crate::error::{AppResult, ErrorDetail, ErrorResponse};
use crate::ingest::otlp::{self, OtlpSpan};
use crate::ingest::{decompression, pipeline, read_body};
use crate::services::span_description::hex_id;
use crate::services::{CleanupJob, RateLimitService};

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

pub async fn export_traces(
    pool: web::Data<DbPool>,
    config: web::Data<Config>,
    req: HttpRequest,
    auth: SentryAuth,
    payload: web::Payload,
    processors: web::Data<Processors>,
) -> AppResult<HttpResponse> {
    let content_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !content_type.starts_with("application/json") {
        return Ok(unsupported(
            "Only OTLP/HTTP JSON is accepted: send Content-Type application/json \
             (for Effect, OtlpSerialization.layerJson), not application/x-protobuf",
        ));
    }
    if !decompression::is_supported(decompression::content_encoding(&req)?.as_deref()) {
        return Ok(HttpResponse::UnsupportedMediaType()
            .insert_header((header::ACCEPT_ENCODING, decompression::ACCEPT_ENCODING))
            .finish());
    }
    processors.admit(
        processors
            .errors
            .pending()
            .counts(auth.project.id)
            .installation,
    )?;
    let (body, large_body) = read_body(auth.project.id, &req, payload).await?;
    let pending = processors.errors.pending().counts(auth.project.id);
    if let Some(exceeded) = RateLimitService::check_quota(
        &auth.installation_quota,
        &auth.project,
        &config.rate_limit,
        pending,
    ) {
        return Ok(HttpResponse::TooManyRequests()
            .insert_header(("Retry-After", exceeded.retry_after.to_string()))
            .finish());
    }

    let mut batch = otlp::convert(&body)?;
    let pool = pool.get_ref();
    adopt_stored_segments(pool, auth.project.id, &mut batch.spans).await?;

    if !batch.spans.is_empty() {
        let remote_addr = req
            .connection_info()
            .realip_remote_addr()
            .map(str::to_string);
        let shed = req
            .app_data::<web::Data<CleanupJob>>()
            .and_then(|job| job.rewriting())
            .map_or(&[][..], |table| pipeline::shed_by(&table));
        let (_, turned_away) = pipeline::process_envelope(
            &processors,
            pool,
            &auth.project,
            otlp::envelope(&batch.spans),
            remote_addr,
            Utc::now(),
            large_body,
            shed,
        )
        .await?;
        if turned_away {
            return Ok(HttpResponse::TooManyRequests()
                .insert_header(("Retry-After", crate::error::RETRY_AFTER_SECS.to_string()))
                .finish());
        }
        for (trace_id, root) in otlp::roots(&batch.spans) {
            claim_orphans(pool, auth.project.id, trace_id, root).await?;
        }
    }

    let partial_success = (batch.rejected > 0).then(|| PartialSuccess {
        rejected_spans: batch.rejected.to_string(),
        error_message: batch.error_message.unwrap_or_default(),
    });
    Ok(HttpResponse::Ok().json(ExportResponse { partial_success }))
}

/// A span whose parent was exported in an earlier request takes the
/// segment that parent was stored with.
async fn adopt_stored_segments(
    pool: &DbPool,
    project_id: i32,
    spans: &mut [OtlpSpan],
) -> AppResult<()> {
    let mut found: HashMap<(String, String), Option<String>> = HashMap::new();
    for span in spans.iter_mut().filter(|s| s.segment_id.is_none()) {
        let Some(parent) = span.missing_parent.clone() else {
            continue;
        };
        let key = (span.trace_id.clone(), parent);
        if !found.contains_key(&key) {
            let row: Option<(Option<String>, Option<i64>)> = sqlx::query_as(
                "SELECT segment_id, segment_id_int FROM spans \
                 WHERE project_id = $1 AND trace_id = $2 AND span_id = $3 LIMIT 1",
            )
            .bind(project_id)
            .bind(&key.0)
            .bind(&key.1)
            .fetch_optional(pool)
            .await?;
            let segment = row.and_then(|(text, int)| {
                text.or_else(|| int.map(|id| format!("{:016x}", id as u64)))
            });
            found.insert(key.clone(), segment);
        }
        span.segment_id = found.get(&key).cloned().flatten();
    }
    Ok(())
}

/// Spans of the trace stored before their root arrived, with no segment, are
/// the root's: Effect exports a span when it ends, children first.
async fn claim_orphans(
    pool: &DbPool,
    project_id: i32,
    trace_id: &str,
    root: &str,
) -> AppResult<()> {
    let int = hex_id(root);
    sqlx::query(
        "UPDATE spans SET segment_id = $4, segment_id_int = $5 \
         WHERE project_id = $1 AND trace_id = $2 AND span_id <> $3 \
         AND transaction_id IS NULL AND segment_id IS NULL AND segment_id_int IS NULL",
    )
    .bind(project_id)
    .bind(trace_id)
    .bind(root)
    .bind(int.is_none().then_some(root))
    .bind(int)
    .execute(pool)
    .await?;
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
    );
}

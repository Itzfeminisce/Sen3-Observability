//! Health counters over real requests: the request middleware, the digest
//! path and failed alert deliveries.

use std::sync::{Arc, Mutex};

use actix_web::{App, HttpResponse, HttpServer, web};
use serde_json::Value;

/// A local collector: records every JSON body it receives and answers with
/// one fixed status.
struct Collector {
    url: String,
    received: Arc<Mutex<Vec<Value>>>,
}

impl Collector {
    async fn start(status: u16) -> Self {
        Self::start_with(status, false).await
    }

    async fn start_with(status: u16, redirect_to_self: bool) -> Self {
        let received: Arc<Mutex<Vec<Value>>> = Arc::default();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind collector");
        let addr = listener.local_addr().expect("collector addr");
        let sink = received.clone();
        let server = HttpServer::new(move || {
            let sink = sink.clone();
            App::new().default_service(web::to(move |body: web::Json<Value>| {
                let sink = sink.clone();
                async move {
                    sink.lock().unwrap().push(body.into_inner());
                    let mut response = HttpResponse::build(
                        actix_web::http::StatusCode::from_u16(status).expect("valid status"),
                    );
                    if redirect_to_self {
                        response.insert_header(("Location", format!("http://{addr}/i/v0/e/")));
                    }
                    response.finish()
                }
            }))
        })
        .workers(1)
        .listen(listener)
        .expect("listen")
        .run();
        tokio::spawn(server);
        Self {
            url: format!("http://{addr}/i/v0/e/"),
            received,
        }
    }

    fn received(&self) -> Vec<Value> {
        self.received.lock().unwrap().clone()
    }
}

mod middleware {
    use actix_web::{App, HttpResponse, http::StatusCode, test, web};
    use rustrak::middleware::telemetry::TelemetryMiddleware;
    use rustrak::telemetry::Counters;

    fn leaked_counters() -> &'static Counters {
        Box::leak(Box::new(Counters::new()))
    }

    async fn answer(req: actix_web::HttpRequest) -> HttpResponse {
        let status: u16 = req.match_info().query("status").parse().unwrap();
        HttpResponse::build(StatusCode::from_u16(status).unwrap()).finish()
    }

    async fn drive(counters: &'static Counters, requests: &[&str]) {
        let app = test::init_service(
            App::new()
                .wrap(TelemetryMiddleware::new(counters))
                .route(
                    "/api/{project_id}/envelope/{status}",
                    web::post().to(answer),
                )
                .route("/api/{project_id}/store/{status}", web::post().to(answer))
                .route("/api/issues/{id}/{status}", web::get().to(answer))
                .route("/api/projects/{status}", web::get().to(answer)),
        )
        .await;
        for uri in requests {
            let req = if uri.contains("/envelope/") || uri.contains("/store/") {
                test::TestRequest::post().uri(uri).to_request()
            } else {
                test::TestRequest::get().uri(uri).to_request()
            };
            let _ = test::call_service(&app, req).await;
        }
    }

    #[actix_web::test]
    async fn ingest_outcomes_are_bucketed_by_status() {
        let counters = leaked_counters();
        drive(
            counters,
            &[
                "/api/1/envelope/200",
                "/api/1/store/200",
                "/api/1/envelope/429",
                "/api/1/envelope/401",
                "/api/1/envelope/403",
                "/api/1/envelope/413",
                "/api/1/envelope/400",
                "/api/1/envelope/418",
            ],
        )
        .await;
        let ingest = counters.snapshot_and_reset().ingest;
        assert_eq!(ingest.accepted, 2);
        assert!(ingest.latency_ms.p50.is_some());
        let r = ingest.rejected;
        assert_eq!(
            (r.rate_limit, r.auth, r.too_large, r.malformed, r.other),
            (1, 2, 1, 1, 1)
        );
    }

    /// Reads the whole body, then marks the server's own work as started, the
    /// way the ingest handler does.
    async fn answer_after_body(req: actix_web::HttpRequest, _body: web::Bytes) -> HttpResponse {
        rustrak::middleware::telemetry::mark_body_received(&req);
        HttpResponse::Ok().finish()
    }

    /// A client on a slow link takes its time uploading the envelope. That is
    /// the network, not the server, and must not show up as ingest latency:
    /// the heartbeat's p50/p99 exist to spot a slow server.
    #[actix_web::test]
    async fn a_slow_upload_is_not_reported_as_server_latency() {
        let counters = leaked_counters();
        let app = test::init_service(App::new().wrap(TelemetryMiddleware::new(counters)).route(
            "/api/{project_id}/envelope/",
            web::post().to(answer_after_body),
        ))
        .await;
        let slow_body = futures_util::stream::once(async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            Ok::<_, actix_web::error::PayloadError>(web::Bytes::from_static(b"{}"))
        });
        let (req, _) = test::TestRequest::post()
            .uri("/api/1/envelope/")
            .to_request()
            .replace_payload(actix_web::dev::Payload::Stream {
                payload: Box::pin(slow_body)
                    as std::pin::Pin<Box<dyn futures_util::Stream<Item = _>>>,
            });

        let res = test::call_service(&app, req).await;

        assert!(res.status().is_success());
        let latency = counters.snapshot_and_reset().ingest.latency_ms;
        assert!(
            latency.p50.is_some_and(|ms| ms < 100),
            "the upload's 300ms was counted as server time: {latency:?}"
        );
    }

    /// A 5xx caused by the database also counts the error's code, the one
    /// signal that tells a failing constraint from a failing connection.
    #[actix_web::test]
    async fn a_database_error_behind_a_5xx_is_counted_by_its_code() {
        let db = crate::common::TestDb::new().await;
        let error = sqlx::query("SELECT * FROM no_such_table")
            .execute(&db.pool)
            .await
            .unwrap_err();
        let code = error
            .as_database_error()
            .and_then(|e| e.code())
            .expect("a database error carries a code")
            .into_owned();
        let count = || {
            Counters::global()
                .snapshot()
                .db_errors_by_code
                .get(&code)
                .copied()
                .unwrap_or(0)
        };
        let before = count();

        let response =
            actix_web::ResponseError::error_response(&rustrak::error::AppError::from(error));

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(count() > before, "code {code} was not counted");
    }

    #[actix_web::test]
    async fn server_errors_are_counted_by_route_pattern_not_path() {
        let counters = leaked_counters();
        drive(
            counters,
            &[
                "/api/issues/17/500",
                "/api/issues/99/503",
                "/api/projects/500",
                "/api/1/envelope/500",
            ],
        )
        .await;
        let health = counters.snapshot_and_reset();
        assert_eq!(health.http_5xx_by_route["/api/issues/{id}/{status}"], 2);
        assert_eq!(health.http_5xx_by_route["/api/projects/{status}"], 1);
        assert_eq!(
            health.http_5xx_by_route["/api/{project_id}/envelope/{status}"],
            1
        );
        assert!(health.http_5xx_by_route.keys().all(|k| !k.contains("17")));
        assert_eq!(
            health.ingest.accepted, 0,
            "a 500 on ingest is not an accept"
        );
        assert_eq!(health.ingest.rejected.other, 0, "nor a rejection");
    }

    #[actix_web::test]
    async fn ordinary_api_traffic_is_not_counted_at_all() {
        let counters = leaked_counters();
        drive(counters, &["/api/projects/200", "/api/issues/1/404"]).await;
        let health = counters.snapshot_and_reset();
        assert_eq!(health.ingest.accepted, 0);
        assert_eq!(health.ingest.rejected.other, 0);
        assert!(health.http_5xx_by_route.is_empty());
    }
}

mod digest {
    use chrono::Utc;
    use serde_json::json;
    use tempfile::TempDir;
    use uuid::Uuid;

    use crate::common::TestDb;

    use rustrak::digest::processors::Processors;
    use rustrak::ingest::EventMetadata;
    use rustrak::ingest::pipeline::digest_stored_event;
    use rustrak::models::CreateProject;
    use rustrak::services::ProjectService;
    use rustrak::telemetry::Counters;

    fn leaked_counters() -> &'static Counters {
        Box::leak(Box::new(Counters::new()))
    }

    async fn setup(
        pool: &rustrak::db::DbPool,
        ingest_dir: &std::path::Path,
    ) -> (Processors, EventMetadata) {
        let project = ProjectService::create(
            pool,
            CreateProject {
                name: "Telemetry".to_string(),
                slug: None,
                platform: None,
            },
        )
        .await
        .expect("project");
        let processors = crate::common::processors_with_config(
            pool,
            &rustrak::config::Config {
                ingest_dir: ingest_dir.to_path_buf(),
                rate_limit: crate::common::rate_limit(),
                ..crate::common::config()
            },
        )
        .with_counters(leaked_counters());
        let event_id = Uuid::new_v4().to_string().replace('-', "");
        let metadata = EventMetadata {
            event_id,
            project_id: project.id,
            ingested_at: Utc::now(),
            remote_addr: None,
            sent_at: None,
        };
        (processors, metadata)
    }

    #[actix_web::test]
    async fn a_digested_event_counts_as_ok() {
        let db = TestDb::new().await;
        let dir = TempDir::new().expect("temp dir");
        let (processors, metadata) = setup(&db.pool, dir.path()).await;
        let event = json!({
            "event_id": metadata.event_id,
            "timestamp": Utc::now().timestamp() as f64,
            "platform": "rust",
            "exception": { "values": [{ "type": "TypeError", "value": "boom" }] }
        });
        crate::common::store_event(
            dir.path(),
            metadata.project_id,
            &metadata.event_id,
            &serde_json::to_vec(&event).unwrap(),
        )
        .await
        .expect("store");

        digest_stored_event(&processors, &db.pool, &metadata).await;

        let digest = processors.counters().snapshot_and_reset().digest;
        assert_eq!((digest.ok, digest.failed), (1, 0));
    }

    #[actix_web::test]
    async fn an_event_that_cannot_be_digested_counts_as_failed() {
        let db = TestDb::new().await;
        let dir = TempDir::new().expect("temp dir");
        let (processors, metadata) = setup(&db.pool, dir.path()).await;
        // Nothing was stored under this id: the digest has nothing to read.

        digest_stored_event(&processors, &db.pool, &metadata).await;

        let digest = processors.counters().snapshot_and_reset().digest;
        assert_eq!((digest.ok, digest.failed), (0, 1));
    }
}

mod alerts {

    use chrono::Utc;
    use serde_json::json;

    use super::Collector;
    use crate::common::TestDb;
    use rustrak::models::{
        AlertRuleChannelInput, AlertType, CreateAlertIntegration, CreateAlertRule, CreateProject,
        ProviderType,
    };
    use rustrak::services::grouping::DenormalizedFields;
    use rustrak::services::{AlertService, IssueService, ProjectService};
    use rustrak::telemetry::Counters;

    /// Every dispatcher is a static method with no instance to hand a
    /// counter set to, so this is the one path that counts on the global set.
    #[actix_web::test]
    async fn a_failed_delivery_is_counted_under_its_provider_kind() {
        let db = TestDb::new().await;
        // The collector is on loopback, which alerts refuse by default (#504).
        rustrak::services::notification::allow_private_destinations(true);
        let collector = Collector::start(500).await;
        let project = ProjectService::create(
            &db.pool,
            CreateProject {
                name: "Alerts".to_string(),
                slug: None,
                platform: None,
            },
        )
        .await
        .expect("project");
        let channel = AlertService::create_channel(
            &db.pool,
            &Default::default(),
            CreateAlertIntegration {
                name: "Broken webhook".to_string(),
                provider_type: ProviderType::Webhook,
                credentials: json!({ "url": collector.url }),
                is_enabled: true,
            },
        )
        .await
        .expect("channel");
        AlertService::create_rule(
            &db.pool,
            project.id,
            CreateAlertRule {
                name: "Any new issue".to_string(),
                alert_types: vec![AlertType::NewIssue],
                channels: vec![AlertRuleChannelInput {
                    integration_id: channel.id,
                    routing_override: json!({}),
                }],
                conditions: json!({}),
                cooldown_minutes: 0,
            },
        )
        .await
        .expect("rule");
        let issue = IssueService::create(
            &db.pool,
            project.id,
            Utc::now(),
            &DenormalizedFields {
                calculated_type: "Error".to_string(),
                calculated_value: "broken webhook".to_string(),
                transaction: "/test".to_string(),
                last_frame_filename: "test.rs".to_string(),
                last_frame_module: "test".to_string(),
                last_frame_function: "test".to_string(),
                culprit: "test".to_string(),
                logger: String::new(),
                release: String::new(),
            },
            Some("error"),
            Some("rust"),
        )
        .await
        .expect("issue");

        // The counters are process-wide and other tests read them, so they
        // are compared with a baseline and never reset here.
        let failed = || {
            Counters::global()
                .snapshot()
                .alerts_failed_by_provider
                .get("webhook")
                .copied()
                .unwrap_or(0)
        };
        let before = failed();

        AlertService::trigger_event_alert(
            &db.pool,
            &project,
            &issue,
            AlertType::NewIssue,
            uuid::Uuid::new_v4(),
            Default::default(),
            "http://localhost:3000",
            &Default::default(),
        )
        .await
        .expect("trigger");

        crate::common::eventually(|| async {
            (failed() > before && !collector.received().is_empty()).then_some(())
        })
        .await;
        assert_eq!(
            collector.received().len(),
            1,
            "the delivery was attempted once"
        );
    }
}

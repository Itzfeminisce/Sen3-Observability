//! The Sen3 Plus license API against a fake license proxy.

use crate::common::{TestDb, create_test_token};
use actix_web::{App, HttpRequest, HttpResponse, HttpServer, test, web};
use rustrak::config::{Config, Secret};
use rustrak::services::license::{Feature, gate};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const GOOD: &str = "S3P-TEST-0000";
const USED: &str = "S3P-TEST-1111";
const BUSY: &str = "S3P-TEST-2222";
/// Its renewal payment fails until the billing portal has been opened.
const UNPAID: &str = "S3P-TEST-3333";

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

/// Answers like the license proxy; records each call's path and body.
async fn fake_proxy() -> (String, Calls) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/api/license",
        listener.local_addr().unwrap().port()
    );
    let calls: Calls = Arc::default();
    let data = web::Data::from(calls.clone());
    let server = HttpServer::new(move || {
        App::new()
            .app_data(data.clone())
            .default_service(web::to(answer))
    })
    .workers(1)
    .listen(listener)
    .unwrap()
    .run();
    actix_web::rt::spawn(server);
    (url, calls)
}

async fn answer(
    req: HttpRequest,
    body: web::Bytes,
    calls: web::Data<Mutex<Vec<(String, Value)>>>,
) -> HttpResponse {
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let action = req.path().trim_start_matches("/api/license/").to_string();
    calls.lock().unwrap().push((action.clone(), body.clone()));
    let fixed = calls.lock().unwrap().iter().any(|(a, _)| a == "portal");
    match (action.as_str(), body["key"].as_str()) {
        (_, Some(UNPAID)) if !fixed => HttpResponse::Ok().json(json!({
            "status": "active", "instance_id": "inst-2",
            "expires_at": "2099-01-01T00:00:00Z", "plan": "monthly", "past_due": true,
        })),
        (_, Some(GOOD | UNPAID)) if action == "portal" => HttpResponse::Ok()
            .json(json!({ "status": "active", "url": "https://billing.example.com/p" })),
        (_, Some(GOOD | UNPAID)) => HttpResponse::Ok().json(json!({
            "status": "active", "instance_id": "inst-1",
            "expires_at": "2099-01-01T00:00:00Z", "plan": "yearly",
        })),
        (_, Some(USED)) => HttpResponse::BadRequest().json(json!({ "error": "limit" })),
        (_, Some(BUSY)) => HttpResponse::TooManyRequests().finish(),
        _ => HttpResponse::NotFound().json(json!({ "error": "invalid_key" })),
    }
}

fn config(url: &str) -> Config {
    Config {
        license_url: url.to_string(),
        ..crate::common::config()
    }
}

async fn send(
    app: &impl actix_web::dev::Service<
        actix_http::Request,
        Response = actix_web::dev::ServiceResponse,
        Error = actix_web::Error,
    >,
    req: test::TestRequest,
    token: &str,
) -> (u16, Value) {
    let req = req
        .insert_header(("Authorization", format!("Bearer {token}")))
        .to_request();
    let res = test::call_service(app, req).await;
    let status = res.status().as_u16();
    let body: Value = test::read_body_json(res).await;
    (status, body)
}

#[actix_web::test]
async fn a_new_install_is_free_and_starts_its_trial_once() {
    let db = TestDb::new().await;
    let (url, calls) = fake_proxy().await;
    let token = create_test_token(&db.pool).await;
    let app = crate::common::free_app_with_config(&db.pool, config(&url)).await;

    let (status, body) = send(&app, test::TestRequest::get().uri("/api/license"), &token).await;
    assert_eq!(status, 200);
    assert_eq!(body["state"], "free");
    assert_eq!(body["source"], "none");
    assert_eq!(body["key_hint"], Value::Null);
    assert_eq!(body["features"]["team"], false);

    let (status, body) = send(
        &app,
        test::TestRequest::post().uri("/api/license/trial"),
        &token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["state"], "trial");
    assert_eq!(body["features"]["monitors"], true);
    assert!(body["trial_ends_at"].is_string());

    let (status, _) = send(
        &app,
        test::TestRequest::post().uri("/api/license/trial"),
        &token,
    )
    .await;
    assert_eq!(status, 409);
    assert!(calls.lock().unwrap().is_empty());
}

#[actix_web::test]
async fn a_key_is_activated_shown_as_a_hint_and_released() {
    let db = TestDb::new().await;
    let (url, calls) = fake_proxy().await;
    let token = create_test_token(&db.pool).await;
    let app = crate::common::free_app_with_config(&db.pool, config(&url)).await;
    let post_key = |key: &str| {
        test::TestRequest::post()
            .uri("/api/license/key")
            .set_json(json!({ "key": key }))
    };

    let (status, body) = send(&app, post_key("S3P-TEST-9999"), &token).await;
    assert_eq!((status, body), (422, json!({ "error": "invalid_key" })));
    let (status, body) = send(&app, post_key(USED), &token).await;
    assert_eq!((status, body), (422, json!({ "error": "key_in_use" })));
    let (status, _) = send(&app, post_key(BUSY), &token).await;
    assert_eq!(status, 503);

    let (status, body) = send(&app, post_key(GOOD), &token).await;
    assert_eq!(status, 200);
    assert_eq!(body["state"], "active");
    assert_eq!(body["source"], "app");
    assert_eq!(body["plan"], "yearly");
    assert_eq!(body["key_hint"], "S3P-••••-0000");
    assert_eq!(body["renews_at"], "2099-01-01T00:00:00Z");
    // The service said nothing about payment.
    assert_eq!(body["past_due"], false);
    assert!(!body.to_string().contains(GOOD));

    // The key this install holds keeps its seat.
    let (status, body) = send(&app, post_key(GOOD), &token).await;
    assert_eq!(status, 200);
    assert_eq!(body["state"], "active");
    assert_eq!(
        calls.lock().unwrap().last().unwrap(),
        &(
            "validate".to_string(),
            json!({ "key": GOOD, "instance_id": "inst-1" })
        )
    );

    let (status, body) = send(
        &app,
        test::TestRequest::post().uri("/api/license/portal"),
        &token,
    )
    .await;
    assert_eq!(
        (status, body),
        (200, json!({ "url": "https://billing.example.com/p" }))
    );

    let (status, body) = send(
        &app,
        test::TestRequest::delete().uri("/api/license/key"),
        &token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["state"], "free");
    assert_eq!(body["key_hint"], Value::Null);

    let calls = calls.lock().unwrap();
    let activate = calls
        .iter()
        .find(|(a, b)| a == "activate" && b["key"] == GOOD)
        .unwrap();
    assert!(activate.1["instance_name"].is_string());
    let deactivate = calls.iter().find(|(a, _)| a == "deactivate").unwrap();
    assert_eq!(
        deactivate.1,
        json!({ "key": GOOD, "instance_id": "inst-1" })
    );
}

#[actix_web::test]
async fn a_failed_payment_is_shown_with_plus_on_until_it_goes_through() {
    let db = TestDb::new().await;
    let (url, calls) = fake_proxy().await;
    let token = create_test_token(&db.pool).await;
    let app = crate::common::free_app_with_config(&db.pool, config(&url)).await;
    let get = || test::TestRequest::get().uri("/api/license");
    let set_key = test::TestRequest::post()
        .uri("/api/license/key")
        .set_json(json!({ "key": UNPAID }));

    let (status, body) = send(&app, set_key, &token).await;
    assert_eq!(status, 200);
    assert_eq!(body["past_due"], true);
    assert_eq!(body["state"], "active");
    assert!(
        body["features"]
            .as_object()
            .unwrap()
            .values()
            .all(|on| on == true)
    );

    // Checked a moment ago: reading it asks nobody.
    let (_, body) = send(&app, get(), &token).await;
    assert_eq!(body["past_due"], true);
    assert_eq!(calls.lock().unwrap().len(), 1);

    // It survives a restart. The owner then pays through the portal.
    let state = crate::common::free_state(&db.pool, config(&url)).await;
    assert!(state.license.view().past_due);
    state.license.portal_url().await.unwrap();
    assert!(state.license.current().await.past_due);

    // The next reader past the minute sees it paid, a day before the job would.
    sqlx::query("UPDATE license SET last_checked_at = $1")
        .bind(chrono::Utc::now() - chrono::Duration::minutes(2))
        .execute(&db.pool)
        .await
        .unwrap();
    let app = crate::common::free_app_with_config(&db.pool, config(&url)).await;
    let (_, body) = send(&app, get(), &token).await;
    assert_eq!(body["past_due"], false);
    assert_eq!(body["state"], "active");
    let asked = calls.lock().unwrap().len();
    send(&app, get(), &token).await;
    assert_eq!(calls.lock().unwrap().len(), asked);
}

#[actix_web::test]
async fn a_failed_payment_goes_with_its_key() {
    let db = TestDb::new().await;
    let (url, _) = fake_proxy().await;
    let state = crate::common::free_state(&db.pool, config(&url)).await;
    let license = &state.license;

    assert!(license.set_key(UNPAID).await.unwrap().unwrap().past_due);
    assert!(!license.set_key(GOOD).await.unwrap().unwrap().past_due);
    assert!(license.set_key(UNPAID).await.unwrap().unwrap().past_due);
    assert!(!license.remove_key().await.unwrap().past_due);

    let reloaded = crate::common::free_state(&db.pool, config(&url)).await;
    assert!(!reloaded.license.view().past_due);
}

#[actix_web::test]
async fn a_server_key_wins_and_cannot_be_changed_in_the_app() {
    let db = TestDb::new().await;
    let (url, calls) = fake_proxy().await;
    let token = create_test_token(&db.pool).await;
    let state = crate::common::free_state(
        &db.pool,
        Config {
            license_key: Some(Secret(GOOD.to_string())),
            ..config(&url)
        },
    )
    .await;
    let view = state.license.check().await.unwrap();
    assert_eq!(view.state, rustrak::services::license::LicenseState::Active);
    let app = crate::common::app_with(&state).await;

    let (status, body) = send(&app, test::TestRequest::get().uri("/api/license"), &token).await;
    assert_eq!(status, 200);
    assert_eq!(body["source"], "server");
    assert_eq!(body["state"], "active");

    let (status, _) = send(
        &app,
        test::TestRequest::post()
            .uri("/api/license/key")
            .set_json(json!({ "key": USED })),
        &token,
    )
    .await;
    assert_eq!(status, 409);
    let (status, _) = send(
        &app,
        test::TestRequest::delete().uri("/api/license/key"),
        &token,
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(calls.lock().unwrap().len(), 1);

    // Without the variable the server key goes with the next start, and
    // releases its seat.
    let state = crate::common::free_state(&db.pool, config(&url)).await;
    assert_eq!(
        state.license.view().source,
        rustrak::services::license::Source::None
    );
    assert_eq!(
        calls.lock().unwrap().last().unwrap(),
        &(
            "deactivate".to_string(),
            json!({ "key": GOOD, "instance_id": "inst-1" })
        )
    );
}

#[actix_web::test]
async fn the_gate_answers_402_until_plus_is_on() {
    let db = TestDb::new().await;
    let (url, _) = fake_proxy().await;
    let state = crate::common::free_state(&db.pool, config(&url)).await;
    let app = test::init_service(
        App::new().app_data(state.license.clone()).service(
            web::resource("/gated")
                .wrap(gate(Feature::MetricMonitors))
                .to(|| async { HttpResponse::Ok().finish() }),
        ),
    )
    .await;

    let res = test::call_service(&app, test::TestRequest::get().uri("/gated").to_request()).await;
    assert_eq!(res.status().as_u16(), 402);
    let body: Value = test::read_body_json(res).await;
    assert_eq!(
        body,
        json!({ "error": "plus_required", "feature": "metric_monitors" })
    );

    state.license.start_trial().await.unwrap();
    let res = test::call_service(&app, test::TestRequest::get().uri("/gated").to_request()).await;
    assert_eq!(res.status().as_u16(), 200);
}

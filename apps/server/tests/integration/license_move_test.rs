//! Moving a Sen3 Plus key off an install that is gone, against a fake license
//! proxy that binds a key to one install as the real one does.

use crate::common::{TestDb, create_test_token, seed_user, token_for};
use actix_web::{App, HttpRequest, HttpResponse, HttpServer, test, web};
use rustrak::config::{Config, Secret};
use rustrak::models::UserRole;
use rustrak::services::license::{LicenseState, Source};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const KEY: &str = "S3P-TEST-0000";
const FOREIGN: &str = "OTHER-TEST-1111";
const BUSY: &str = "S3P-TEST-2222";
const DOWN: &str = "S3P-TEST-3333";

#[derive(Default)]
struct Held {
    /// The instance the key is bound to.
    by: Option<String>,
    issued: u32,
    calls: Vec<(String, Value)>,
}

struct FakeProxy {
    url: String,
    held: Arc<Mutex<Held>>,
}

impl FakeProxy {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/api/license",
            listener.local_addr().unwrap().port()
        );
        let held: Arc<Mutex<Held>> = Arc::default();
        let data = web::Data::from(held.clone());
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
        Self { url, held }
    }

    /// The key bound to an install that is gone.
    async fn lost() -> Self {
        let proxy = Self::new().await;
        proxy.held.lock().unwrap().by = Some("inst-lost".to_string());
        proxy
    }

    /// The buyer confirmed the emailed link.
    fn confirm(&self) {
        self.held.lock().unwrap().by = None;
    }

    fn holder(&self) -> Option<String> {
        self.held.lock().unwrap().by.clone()
    }

    fn calls(&self, action: &str) -> Vec<Value> {
        let held = self.held.lock().unwrap();
        held.calls
            .iter()
            .filter(|(a, _)| a == action)
            .map(|(_, body)| body.clone())
            .collect()
    }

    fn config(&self) -> Config {
        Config {
            license_url: self.url.clone(),
            ..crate::common::config()
        }
    }

    fn config_with_key(&self) -> Config {
        Config {
            license_key: Some(Secret(KEY.to_string())),
            ..self.config()
        }
    }
}

async fn answer(req: HttpRequest, body: web::Bytes, held: web::Data<Mutex<Held>>) -> HttpResponse {
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let action = req.path().trim_start_matches("/api/license/").to_string();
    let mut held = held.lock().unwrap();
    held.calls.push((action.clone(), body.clone()));
    let refuse = |status: u16, body: Value| {
        HttpResponse::build(actix_web::http::StatusCode::from_u16(status).unwrap()).json(body)
    };
    let key = body["key"].as_str().unwrap_or_default();
    if action == "move" {
        return match key {
            KEY if held.by.is_none() => HttpResponse::Ok().json(json!({ "status": "free" })),
            KEY => HttpResponse::Ok().json(json!({ "status": "sent" })),
            FOREIGN => refuse(422, json!({ "error": "not_movable" })),
            BUSY => refuse(429, json!({ "error": "wait", "retry_after": 540 })),
            DOWN => refuse(503, json!({ "error": "unavailable" })),
            _ => refuse(404, json!({ "error": "invalid_key" })),
        };
    }
    if key != KEY {
        return refuse(404, json!({ "error": "invalid_key" }));
    }
    let instance = body["instance_id"].as_str().map(str::to_string);
    match action.as_str() {
        "activate" if held.by.is_none() => {
            held.issued += 1;
            held.by = Some(format!("inst-{}", held.issued));
        }
        "validate" if held.by.is_none() || held.by == instance => {}
        "deactivate" if held.by.is_none() || held.by == instance => held.by = None,
        "deactivate" => return refuse(400, json!({ "error": "invalid_key" })),
        _ => return refuse(409, json!({ "error": "key_in_use" })),
    }
    HttpResponse::Ok().json(json!({
        "status": if held.by.is_some() { "active" } else { "inactive" },
        "instance_id": if action == "activate" { held.by.clone() } else { instance },
        "expires_at": "2099-01-01T00:00:00Z",
        "plan": "yearly",
    }))
}

struct Response {
    status: u16,
    retry_after: Option<String>,
    body: Value,
}

async fn post(
    app: &impl actix_web::dev::Service<
        actix_http::Request,
        Response = actix_web::dev::ServiceResponse,
        Error = actix_web::Error,
    >,
    path: &str,
    body: Value,
    token: &str,
) -> Response {
    let req = test::TestRequest::post()
        .uri(&format!("/api/license/{path}"))
        .insert_header(("Authorization", format!("Bearer {token}")))
        .set_json(body)
        .to_request();
    let res = test::call_service(app, req).await;
    Response {
        status: res.status().as_u16(),
        retry_after: res
            .headers()
            .get("Retry-After")
            .map(|v| v.to_str().unwrap().to_string()),
        body: test::read_body_json(res).await,
    }
}

#[actix_web::test]
async fn a_key_moves_and_the_old_server_loses_plus_at_its_next_check() {
    let proxy = FakeProxy::new().await;
    let (old_db, new_db) = (TestDb::new().await, TestDb::new().await);
    let old = crate::common::free_state(&old_db.pool, proxy.config()).await;
    old.license.set_key(KEY).await.unwrap().unwrap();
    let token = create_test_token(&new_db.pool).await;
    let app = crate::common::free_app_with_config(&new_db.pool, proxy.config()).await;

    let res = post(&app, "key", json!({ "key": KEY }), &token).await;
    assert_eq!(
        (res.status, res.body),
        (422, json!({ "error": "key_in_use" }))
    );
    let res = post(&app, "key/move", json!({ "key": KEY }), &token).await;
    assert_eq!((res.status, res.body), (200, json!({ "status": "sent" })));
    assert_eq!(proxy.calls("move"), [json!({ "key": KEY })]);

    // Asking moves nothing: the old server keeps Plus, the new one has none.
    let view = old.license.check().await.unwrap();
    assert_eq!(view.state, LicenseState::Active);
    let res = post(&app, "key", json!({ "key": KEY }), &token).await;
    assert_eq!(res.status, 422);

    // Confirmed but not used yet: a mistaken confirm costs nobody Plus.
    proxy.confirm();
    let view = old.license.check().await.unwrap();
    assert_eq!(view.state, LicenseState::Grace);
    assert!(view.features["team"]);
    assert_eq!(proxy.holder(), None, "the check takes no seat");

    let res = post(&app, "key", json!({ "key": KEY }), &token).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["state"], "active");

    let view = old.license.check().await.unwrap();
    assert_eq!(view.state, LicenseState::Expired);
    assert!(view.key_in_use);
    assert!(!view.features["team"]);

    // Nor does it take the key back when the new server lets go of it.
    proxy.confirm();
    old.license.check().await.unwrap();
    assert_eq!(proxy.holder(), None);
}

#[actix_web::test]
async fn a_server_key_held_elsewhere_moves_here() {
    let db = TestDb::new().await;
    let proxy = FakeProxy::lost().await;
    let token = create_test_token(&db.pool).await;
    let state = crate::common::free_state(&db.pool, proxy.config_with_key()).await;
    let app = crate::common::app_with(&state).await;

    let view = state.license.check().await.unwrap();
    assert_eq!(
        (view.state, view.source),
        (LicenseState::Expired, Source::Server)
    );
    assert!(view.key_in_use);

    let res = post(&app, "key/move", json!({}), &token).await;
    assert_eq!((res.status, res.body), (200, json!({ "status": "sent" })));
    assert_eq!(proxy.calls("move"), [json!({ "key": KEY })]);

    let res = post(&app, "check", json!({}), &token).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["key_in_use"], true);

    proxy.confirm();
    let res = post(&app, "key/move", json!({}), &token).await;
    assert_eq!((res.status, res.body), (200, json!({ "status": "free" })));
    let res = post(&app, "check", json!({}), &token).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["state"], "active");
    assert_eq!(res.body["source"], "server");
    assert_eq!(res.body["key_in_use"], false);
    assert!(!res.body.to_string().contains(KEY));

    // Its own key is nothing to move, and no other can be typed here.
    for body in [json!({}), json!({ "key": KEY }), json!({ "key": FOREIGN })] {
        assert_eq!(post(&app, "key/move", body, &token).await.status, 409);
    }
    assert_eq!(proxy.calls("move").len(), 2);
}

#[actix_web::test]
async fn an_owner_can_move_a_key_back_to_the_server_it_left() {
    let db = TestDb::new().await;
    let proxy = FakeProxy::new().await;
    let state = crate::common::free_state(&db.pool, proxy.config()).await;
    state.license.set_key(KEY).await.unwrap().unwrap();
    proxy.held.lock().unwrap().by = Some("inst-new".to_string());
    assert!(state.license.check().await.unwrap().key_in_use);

    // Refused, and still no seat for a check nobody asked for.
    assert!(state.license.recheck().await.unwrap().key_in_use);
    proxy.confirm();
    state.license.check().await.unwrap();
    assert_eq!(proxy.holder(), None);

    let view = state.license.recheck().await.unwrap();
    assert_eq!(view.state, LicenseState::Active);
    assert_eq!(proxy.holder().as_deref(), Some("inst-2"));

    // The same through the key typed again, after a check that saw it free.
    proxy.confirm();
    let view = state.license.check().await.unwrap();
    assert_eq!(view.state, LicenseState::Grace);
    let view = state.license.set_key(KEY).await.unwrap().unwrap();
    assert_eq!(view.state, LicenseState::Active);
    assert_eq!(proxy.holder().as_deref(), Some("inst-3"));
}

#[actix_web::test]
async fn a_move_that_cannot_happen_says_why() {
    let db = TestDb::new().await;
    let proxy = FakeProxy::lost().await;
    let token = create_test_token(&db.pool).await;
    let app = crate::common::free_app_with_config(&db.pool, proxy.config()).await;

    for (key, status, error) in [
        (FOREIGN, 422, "not_movable"),
        ("S3P-TEST-9999", 422, "invalid_key"),
        ("  ", 422, "invalid_key"),
    ] {
        let res = post(&app, "key/move", json!({ "key": key }), &token).await;
        assert_eq!((res.status, res.body), (status, json!({ "error": error })));
    }
    let res = post(&app, "key/move", json!({ "key": BUSY }), &token).await;
    assert_eq!(res.status, 429);
    assert_eq!(res.retry_after.as_deref(), Some("540"));

    let res = post(&app, "key/move", json!({ "key": DOWN }), &token).await;
    assert_eq!(res.status, 503);
    assert_eq!(
        res.body["error"]["message"],
        "Service unavailable: The confirmation email could not be sent. Try again later."
    );
    let res = post(&app, "key/move", json!({}), &token).await;
    assert_eq!(res.status, 409, "no key to move");
}

#[actix_web::test]
async fn only_an_owner_moves_or_checks_a_key() {
    let db = TestDb::new().await;
    let proxy = FakeProxy::lost().await;
    let app = crate::common::free_app_with_config(&db.pool, proxy.config()).await;
    create_test_token(&db.pool).await;
    let member = seed_user(&db.pool, "member@example.com", UserRole::Member).await;
    let token = token_for(&db.pool, member.id).await;
    for path in ["key/move", "check"] {
        let res = post(&app, path, json!({ "key": KEY }), &token).await;
        assert_eq!(res.status, 403, "{path}");
    }
    assert!(proxy.held.lock().unwrap().calls.is_empty());
}

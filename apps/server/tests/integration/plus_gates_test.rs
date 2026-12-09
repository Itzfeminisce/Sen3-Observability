//! Each Plus gate: the free tier gets 402 `plus_required`, a trial gets through.

use crate::common::{TestDb, create_test_project, create_test_token, free_state};
use actix_web::test;
use serde_json::{Value, json};

struct Gates {
    state: rustrak::app::AppState,
    token: String,
    project_id: i32,
    _db: TestDb,
}

async fn gates() -> Gates {
    let db = TestDb::new().await;
    let token = create_test_token(&db.pool).await;
    let project_id = create_test_project(&db.pool, "gated").await.id;
    let state = free_state(&db.pool, crate::common::config()).await;
    Gates {
        state,
        token,
        project_id,
        _db: db,
    }
}

impl Gates {
    async fn call(&self, method: &str, uri: &str, body: Value) -> (u16, Value) {
        let app = crate::common::app_with(&self.state).await;
        let req = match method {
            "POST" => test::TestRequest::post(),
            "PUT" => test::TestRequest::put(),
            "PATCH" => test::TestRequest::patch(),
            _ => test::TestRequest::get(),
        }
        .uri(uri)
        .insert_header(("Authorization", format!("Bearer {}", self.token)))
        .set_json(body);
        let res = test::call_service(&app, req.to_request()).await;
        let status = res.status().as_u16();
        let bytes = test::read_body(res).await;
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// The request is refused on the free tier and, once a trial starts, is not.
    async fn gated(&self, method: &str, uri: &str, body: Value, feature: &str) {
        let (status, refused) = self.call(method, uri, body.clone()).await;
        assert_eq!(status, 402, "{uri}: {refused}");
        assert_eq!(
            refused,
            json!({ "error": "plus_required", "feature": feature })
        );
        if self.state.license.view().state == rustrak::services::license::LicenseState::Free {
            self.state.license.start_trial().await.unwrap();
        }
        let (status, body) = self.call(method, uri, body).await;
        assert_ne!(status, 402, "{uri}: {body}");
    }
}

#[actix_web::test]
async fn team_invitations_need_plus() {
    gates()
        .await
        .gated(
            "POST",
            "/api/invitations",
            json!({ "email": "new@example.com", "role": "member" }),
            "team",
        )
        .await;
}

#[actix_web::test]
async fn roles_need_plus() {
    let role = json!({ "name": "Readers", "description": "", "permissions": [] });
    gates()
        .await
        .gated("POST", "/api/roles", role, "roles")
        .await;
}

#[actix_web::test]
async fn sso_needs_plus_and_password_login_stays() {
    // With no account linked yet, SSO has nobody to sign in without Plus.
    let g = gates().await;
    g.gated("POST", "/auth/sso/start", json!({}), "sso").await;

    let g = gates().await;
    g.gated(
        "POST",
        "/api/team",
        json!({ "email": "ahead@example.com", "role": "member" }),
        "sso",
    )
    .await;

    let g = gates().await;
    g.gated("GET", "/auth/sso/link", json!({}), "sso").await;

    let g = gates().await;
    let (status, config) = g.call("GET", "/auth/sso/config", json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(config["enabled"], false);
    assert_eq!(config["password_login_enabled"], true);
}

#[actix_web::test]
async fn slack_and_webhook_channels_need_plus_but_email_is_free() {
    let g = gates().await;
    let slack = json!({
        "name": "Slack", "provider_type": "slack",
        "credentials": { "method": "webhook", "webhook_url": "https://hooks.slack.com/services/T0/B0/XXXX" },
    });
    let (status, body) = g.call("POST", "/api/integrations", slack.clone()).await;
    assert_eq!((status, body["feature"].as_str()), (402, Some("alerts")));
    let hook = json!({
        "name": "Hook", "provider_type": "webhook",
        "credentials": { "url": "https://example.com/hook" },
    });
    let (status, _) = g.call("POST", "/api/integrations", hook).await;
    assert_eq!(status, 402);
    let email = json!({
        "name": "Mail", "provider_type": "email",
        "credentials": { "to": "ops@example.com" },
    });
    let (status, body) = g.call("POST", "/api/integrations", email).await;
    assert_ne!(status, 402, "{body}");
    g.gated("POST", "/api/integrations", slack, "alerts").await;
}

#[actix_web::test]
async fn metric_monitors_need_plus() {
    let g = gates().await;
    let body = json!({
        "name": "Jobs", "metric_name": "jobs", "metric_type": "counter",
        "aggregate": "sum", "window_minutes": 5, "comparison": "above", "threshold": 10.0,
    });
    let uri = format!("/api/projects/{}/metric-monitors", g.project_id);
    g.gated("POST", &uri, body, "metric_monitors").await;
}

#[actix_web::test]
async fn github_needs_plus() {
    let g = gates().await;
    g.gated("POST", "/api/github/manifest", json!({}), "github")
        .await;
}

#[actix_web::test]
async fn retention_beyond_thirty_days_needs_plus() {
    let g = gates().await;
    let month = json!({
        "defaults": {
            "events_days": 30, "transactions_days": 30, "logs_days": 30,
            "metrics_days": 30, "uptime_days": 30, "crons_days": 30,
        },
        "overrides": [], "frequency": "daily", "hour": 3, "weekday": 0, "plugins": {},
    });
    let (status, body) = g.call("PUT", "/api/storage/retention", month).await;
    assert_eq!(status, 200, "{body}");
    let mut longer = json!({
        "defaults": {
            "events_days": 31, "transactions_days": 30, "logs_days": 30,
            "metrics_days": 30, "uptime_days": 30, "crons_days": 30,
        },
        "overrides": [], "frequency": "daily", "hour": 3, "weekday": 0, "plugins": {},
    });
    g.gated("PUT", "/api/storage/retention", longer.clone(), "retention")
        .await;
    longer["defaults"]["events_days"] = Value::Null;
    let (status, _) = g.call("PUT", "/api/storage/retention", longer).await;
    assert_eq!(status, 200, "forever is allowed once Plus is on");
}

#[actix_web::test]
async fn project_rate_limits_need_plus() {
    let g = gates().await;
    let uri = format!("/api/projects/{}", g.project_id);
    let (status, _) = g
        .call("PATCH", &uri, json!({ "rate_limit_per_minute": null }))
        .await;
    assert_eq!(status, 200, "clearing a limit is free");
    g.gated(
        "PATCH",
        &uri,
        json!({ "rate_limit_per_minute": 5 }),
        "quotas",
    )
    .await;
}

#[actix_web::test]
async fn a_second_monitor_needs_plus() {
    let g = gates().await;
    let cron = format!("/api/projects/{}/monitors", g.project_id);
    let uptime = format!("/api/projects/{}/uptime", g.project_id);
    let hourly = json!({ "schedule": { "type": "crontab", "value": "0 * * * *" } });
    let (status, body) = g
        .call("POST", &cron, json!({ "name": "First", "config": hourly }))
        .await;
    assert_eq!(status, 201, "{body}");

    let check = json!({
        "name": "Site",
        "config": { "url": "https://example.com", "interval_seconds": 60, "timeout_ms": 5000 },
    });
    let (status, body) = g.call("POST", &uptime, check.clone()).await;
    assert_eq!((status, body["feature"].as_str()), (402, Some("monitors")));
    g.gated(
        "POST",
        &cron,
        json!({ "name": "Second", "config": hourly }),
        "monitors",
    )
    .await;
    let (status, body) = g.call("POST", &uptime, check).await;
    assert_eq!(status, 201, "{body}");
}

#[actix_web::test]
async fn a_free_install_keeps_what_it_has_and_manages_its_channels() {
    let g = gates().await;
    // Stored beyond free while Plus was on; written straight to the database.
    let long = json!({
        "defaults": {
            "events_days": 90, "transactions_days": null, "logs_days": 30,
            "metrics_days": 30, "uptime_days": 30, "crons_days": 30,
        },
        "overrides": [], "frequency": "daily", "hour": 3, "weekday": 0, "plugins": {},
    });
    rustrak::scheduler::engine::Scheduler::save_settings(
        &g._db.pool,
        rustrak::scheduler::jobs::StorageCleanupJob::KEY,
        long.clone(),
        None,
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let (status, body) = g.call("PUT", "/api/storage/retention", long.clone()).await;
    assert_eq!(status, 200, "unchanged values save: {body}");
    let mut raised = long;
    raised["defaults"]["events_days"] = json!(120);
    let (status, _) = g.call("PUT", "/api/storage/retention", raised).await;
    assert_eq!(status, 402);

    let (id,): (i32,) = sqlx::query_as(
        "INSERT INTO alert_integrations (name, provider_type, credentials, is_enabled)
         VALUES ('Hook', 'webhook', '{\"url\":\"https://example.com/hook\"}', true) RETURNING id",
    )
    .fetch_one(&g._db.pool)
    .await
    .unwrap();
    let uri = format!("/api/integrations/{id}");
    let (status, body) = g
        .call(
            "PATCH",
            &uri,
            json!({ "name": "Renamed", "is_enabled": false }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = g.call("PATCH", &uri, json!({ "is_enabled": true })).await;
    assert_eq!(status, 402);
    let (status, _) = g
        .call(
            "PATCH",
            &uri,
            json!({ "credentials": { "url": "https://example.com/new" } }),
        )
        .await;
    assert_eq!(status, 402);
}

#[actix_web::test]
async fn the_free_runner_is_the_oldest_active_monitor() {
    let g = gates().await;
    let pool = &g._db.pool;
    let input = |name: &str| {
        serde_json::from_value(json!({
            "name": name,
            "config": { "url": "https://example.com", "interval_seconds": 60, "timeout_ms": 5000 },
        }))
        .unwrap()
    };
    let service = rustrak::services::uptime::UptimeService::create;
    let first = service(pool, g.project_id, input("first")).await.unwrap();
    let second = service(pool, g.project_id, input("second")).await.unwrap();
    let runner = || rustrak::services::monitor_quota::only_runner(&g.state.license, pool);
    assert_eq!(runner().await.unwrap(), Some(first.id));
    sqlx::query("UPDATE uptime_monitors SET status = 'disabled' WHERE id = $1")
        .bind(first.id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(runner().await.unwrap(), Some(second.id));
}

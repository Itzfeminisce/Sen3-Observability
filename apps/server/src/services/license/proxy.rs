//! The license proxy (`SEN3_LICENSE_URL`): activate, validate, deactivate
//! and portal. The key goes in a request body only, never in a log line.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;

use super::state::{KeyRejection, Plan, ProxyOutcome, ProxyStatus};
use super::transfer::{MoveOutcome, MoveRefusal, MoveStatus};

pub struct Proxy {
    base: String,
    http: reqwest::Client,
}

#[derive(Deserialize)]
struct Answer {
    status: ProxyStatus,
    instance_id: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    plan: Option<String>,
    /// Absent from a service that does not track it.
    past_due: Option<bool>,
    url: Option<String>,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
}

#[derive(Deserialize)]
struct MoveAnswer {
    status: MoveStatus,
}

#[derive(Deserialize)]
struct MoveRefused {
    error: String,
    retry_after: Option<u64>,
}

impl Proxy {
    pub fn new(base: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .user_agent(concat!("sen3/", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("the license HTTP client could not be built"),
        }
    }

    pub async fn activate(&self, key: &str, instance_name: &str) -> ProxyOutcome {
        self.call(
            "activate",
            json!({ "key": key, "instance_name": instance_name }),
        )
        .await
        .0
    }

    pub async fn validate(&self, key: &str, instance_id: &str) -> ProxyOutcome {
        self.call(
            "validate",
            json!({ "key": key, "instance_id": instance_id }),
        )
        .await
        .0
    }

    pub async fn deactivate(&self, key: &str, instance_id: &str) -> ProxyOutcome {
        self.call(
            "deactivate",
            json!({ "key": key, "instance_id": instance_id }),
        )
        .await
        .0
    }

    /// The customer portal's address, when the proxy gives one.
    pub async fn portal(&self, key: &str, instance_id: &str) -> Option<String> {
        self.call("portal", json!({ "key": key, "instance_id": instance_id }))
            .await
            .1
    }

    /// Asks for the email that frees a key another install holds.
    pub async fn request_move(&self, key: &str) -> MoveOutcome {
        let url = format!("{}/move", self.base);
        let response = match self
            .http
            .post(&url)
            .json(&json!({ "key": key }))
            .send()
            .await
        {
            Ok(response) => response,
            Err(e) => {
                log::warn!("license service unreachable (move): {}", e.without_url());
                return MoveOutcome::Unreachable;
            }
        };
        let status = response.status();
        if status.is_success() {
            if let Ok(answer) = response.json::<MoveAnswer>().await {
                return MoveOutcome::Done(answer.status);
            }
        } else if let Ok(refused) = response.json::<MoveRefused>().await {
            match refused.error.as_str() {
                "invalid_key" => return MoveOutcome::Refused(MoveRefusal::InvalidKey),
                "not_movable" => return MoveOutcome::Refused(MoveRefusal::NotMovable),
                "wait" => return MoveOutcome::Wait(refused.retry_after.unwrap_or(60)),
                _ => {}
            }
        }
        log::warn!("license service answered {status} (move)");
        MoveOutcome::Unreachable
    }

    async fn call(&self, action: &str, body: serde_json::Value) -> (ProxyOutcome, Option<String>) {
        let url = format!("{}/{action}", self.base);
        let response = match self.http.post(&url).json(&body).send().await {
            Ok(response) => response,
            Err(e) => {
                log::warn!(
                    "license service unreachable ({action}): {}",
                    e.without_url()
                );
                return (ProxyOutcome::Unreachable, None);
            }
        };
        let status = response.status();
        if status.is_client_error() {
            // Only a refusal naming the key is one; a 429, a wrong URL or an
            // unreadable body says nothing about the key.
            let rejection = match response.json::<Refusal>().await {
                Ok(r) if r.error == "invalid_key" => Some(KeyRejection::InvalidKey),
                Ok(r) if r.error == "key_in_use" || r.error == "limit" => {
                    Some(KeyRejection::KeyInUse)
                }
                _ => None,
            };
            return match rejection {
                Some(rejection) => (ProxyOutcome::Rejected(rejection), None),
                None => {
                    log::warn!("license service answered {status} ({action})");
                    (ProxyOutcome::Unreachable, None)
                }
            };
        }
        if !status.is_success() {
            log::warn!("license service answered {status} ({action})");
            return (ProxyOutcome::Unreachable, None);
        }
        match response.json::<Answer>().await {
            Ok(answer) => (
                ProxyOutcome::Answered {
                    status: answer.status,
                    instance_id: answer.instance_id,
                    expires_at: answer.expires_at,
                    plan: answer.plan.as_deref().and_then(Plan::parse),
                    past_due: answer.past_due.unwrap_or(false),
                },
                answer.url,
            ),
            Err(e) => {
                log::warn!("license service sent an unreadable answer ({action}): {e}");
                (ProxyOutcome::Unreachable, None)
            }
        }
    }
}

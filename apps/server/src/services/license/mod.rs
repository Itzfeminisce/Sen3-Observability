//! Sen3 Plus: the install's license, kept in the one-row `license` table and
//! in memory so a gate decision reads no database.
//!
//! `state` holds the pure rules; this module is the I/O around them.

pub mod proxy;
pub mod state;
pub mod transfer;

use std::future::{Ready, ready};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use actix_web::body::{EitherBody, MessageBody};
use actix_web::dev::{Service, ServiceRequest, ServiceResponse, Transform, forward_ready};
use actix_web::http::StatusCode;
use actix_web::{HttpResponse, ResponseError, web};
use chrono::{DateTime, Utc};
use futures_util::future::LocalBoxFuture;
use serde::Serialize;

use crate::config::Config;
use crate::db::DbPool;
use crate::error::{AppError, AppResult};
use proxy::Proxy;
pub use state::{
    Feature, KeyRejection, LicenseRow, LicenseState, LicenseView, Plan, ProxyOutcome, ProxyStatus,
    Renewal, Source, evaluate, plus_enabled,
};

/// `402 { error: "plus_required", feature }`: the feature needs Sen3 Plus.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PlusRequired {
    /// Always `plus_required`.
    pub error: String,
    pub feature: String,
}

impl PlusRequired {
    pub fn new(feature: Feature) -> Self {
        Self {
            error: "plus_required".to_string(),
            feature: feature.code().to_string(),
        }
    }
}

impl std::fmt::Display for PlusRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} needs Sen3 Plus", self.feature)
    }
}

impl ResponseError for PlusRequired {
    fn status_code(&self) -> StatusCode {
        StatusCode::PAYMENT_REQUIRED
    }

    fn error_response(&self) -> HttpResponse {
        HttpResponse::PaymentRequired().json(self)
    }
}

/// Whether `feature` is on under `view`.
pub fn require_plus(view: &LicenseView, feature: Feature) -> Result<(), PlusRequired> {
    if plus_enabled(view.state) {
        Ok(())
    } else {
        Err(PlusRequired::new(feature))
    }
}

#[derive(sqlx::FromRow)]
struct DbRow {
    key: Option<String>,
    source: String,
    instance_id: Option<String>,
    status: Option<String>,
    plan: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    trial_started_at: Option<DateTime<Utc>>,
    last_checked_at: Option<DateTime<Utc>>,
    last_ok_at: Option<DateTime<Utc>>,
    grace_started_at: Option<DateTime<Utc>>,
    past_due: bool,
    cancels: bool,
    card_expiring: bool,
}

impl From<DbRow> for LicenseRow {
    fn from(row: DbRow) -> Self {
        LicenseRow {
            key: row.key,
            source: Some(Source::parse(&row.source)),
            instance_id: row.instance_id,
            status: row.status.as_deref().and_then(ProxyStatus::parse),
            plan: row.plan.as_deref().and_then(Plan::parse),
            expires_at: row.expires_at,
            trial_started_at: row.trial_started_at,
            last_checked_at: row.last_checked_at,
            last_ok_at: row.last_ok_at,
            grace_started_at: row.grace_started_at,
            renewal: Renewal {
                past_due: row.past_due,
                cancels: row.cancels,
                card_expiring: row.card_expiring,
            },
            in_use: false,
        }
    }
}

/// The license handle in the app state (`web::Data<License>`).
pub struct License {
    pool: DbPool,
    proxy: Proxy,
    instance_name: String,
    row: RwLock<LicenseRow>,
    /// Serializes the read-modify-write of every change.
    writes: tokio::sync::Mutex<()>,
    /// `plus_enabled` as of `plus_at` (unix seconds), for the per-event paths.
    plus: AtomicBool,
    plus_at: AtomicI64,
}

/// How long the per-event Plus flag is trusted before the row is evaluated again.
const PLUS_TICK_SECS: i64 = 60;

impl License {
    /// Loads the row and applies `SEN3_LICENSE_KEY`, which wins over a key
    /// entered in Settings. The only network call releases the seat of a key
    /// the variable replaced or removed; [`Self::check`] validates.
    pub async fn load(pool: DbPool, config: &Config) -> AppResult<Self> {
        let license = Self {
            row: RwLock::new(read(&pool).await?),
            pool,
            proxy: Proxy::new(&config.license_url),
            instance_name: config.base_url(),
            writes: tokio::sync::Mutex::new(()),
            plus: AtomicBool::new(false),
            plus_at: AtomicI64::new(i64::MIN),
        };
        let _guard = license.writes.lock().await;
        let row = license.row();
        let env_key = config.license_key.as_ref().map(|k| k.expose().to_string());
        let next = match env_key {
            Some(key) if row.key.as_deref() != Some(key.as_str()) => {
                Some(state::with_key(&row, key, Source::Server))
            }
            Some(_) if row.source != Some(Source::Server) => Some(LicenseRow {
                source: Some(Source::Server),
                ..row.clone()
            }),
            None if row.source == Some(Source::Server) => Some(state::without_key(&row)),
            _ => None,
        };
        if let Some(next) = next {
            if let (Some(old), Some(instance)) = (&row.key, &row.instance_id)
                && next.key.as_ref() != Some(old)
            {
                license.proxy.deactivate(old, instance).await;
            }
            license.save(next).await?;
        }
        drop(_guard);
        Ok(license)
    }

    fn row(&self) -> LicenseRow {
        self.row.read().expect("license lock poisoned").clone()
    }

    pub fn view(&self) -> LicenseView {
        evaluate(&self.row(), Utc::now())
    }

    /// The view for a reader, who may have just paid: an unsettled key is
    /// checked first when its last check is over a minute old.
    pub async fn current(&self) -> LicenseView {
        self.check_if(state::reader_recheck_due).await;
        self.view()
    }

    /// Runs once a minute between the daily checks, and asks only when a
    /// renewal is due or unsettled, or the last check got no answer.
    pub async fn check_if_due(&self) {
        self.check_if(state::recheck_due).await;
    }

    async fn check_if(&self, due: fn(&LicenseRow, DateTime<Utc>) -> bool) {
        if due(&self.row(), Utc::now())
            // Whoever holds the lock is changing or checking the key already.
            && let Ok(guard) = self.writes.try_lock()
            && let Err(e) = self.check_locked(&guard).await
        {
            log::warn!("License check failed: {e}");
        }
    }

    /// `license.require(Feature::Team)?` in a handler returning
    /// `Result<_, actix_web::Error>`, or [`gate`] on a scope.
    pub fn require(&self, feature: Feature) -> Result<(), PlusRequired> {
        require_plus(&self.view(), feature)
    }

    /// Whether Plus is on, without evaluating the row on every call: set by
    /// every save and re-evaluated once a tick, so a trial still ends on time.
    pub fn plus(&self) -> bool {
        let now = Utc::now();
        if now
            .timestamp()
            .saturating_sub(self.plus_at.load(Ordering::Acquire))
            < PLUS_TICK_SECS
        {
            return self.plus.load(Ordering::Acquire);
        }
        self.refresh_plus(&self.row(), now)
    }

    fn refresh_plus(&self, row: &LicenseRow, now: DateTime<Utc>) -> bool {
        let plus = plus_enabled(evaluate(row, now).state);
        self.plus.store(plus, Ordering::Release);
        self.plus_at.store(now.timestamp(), Ordering::Release);
        plus
    }

    pub fn has_key(&self) -> bool {
        self.row().key.is_some()
    }

    /// Validates the key with the proxy (activating it first if this install
    /// holds no instance yet). Nothing to do without a key.
    pub async fn check(&self) -> AppResult<LicenseView> {
        let guard = self.writes.lock().await;
        self.check_locked(&guard).await
    }

    /// [`Self::check`] for whoever already holds `writes`.
    async fn check_locked(&self, _: &tokio::sync::MutexGuard<'_, ()>) -> AppResult<LicenseView> {
        let row = self.row();
        let Some(key) = row.key.clone() else {
            return Ok(self.view());
        };
        let outcome = match &row.instance_id {
            Some(instance) => self.proxy.validate(&key, instance).await,
            None => self.proxy.activate(&key, &self.instance_name).await,
        };
        self.save(state::apply(&row, &outcome, Utc::now())).await?;
        Ok(self.view())
    }

    /// Starts the 30-day trial, once per install.
    pub async fn start_trial(&self) -> AppResult<LicenseView> {
        let _guard = self.writes.lock().await;
        let row = self.row();
        if row.trial_started_at.is_some() {
            return Err(AppError::Conflict(
                "This install has already used its trial".to_string(),
            ));
        }
        self.save(LicenseRow {
            trial_started_at: Some(Utc::now()),
            ..row
        })
        .await?;
        Ok(self.view())
    }

    /// Activates `key` on this install and keeps it. A refused key changes
    /// nothing.
    pub async fn set_key(&self, key: &str) -> AppResult<Result<LicenseView, KeyRejection>> {
        let _guard = self.writes.lock().await;
        let row = self.row();
        refuse_server_key(&row)?;
        let key = key.trim();
        if key.is_empty() {
            return Ok(Err(KeyRejection::InvalidKey));
        }
        // The key this install already holds keeps its seat: validate it.
        let held = match (&row.key, &row.instance_id) {
            (Some(old), Some(instance)) if old == key && !row.seat_lost() => Some(instance.clone()),
            _ => None,
        };
        let outcome = match &held {
            Some(instance) => self.proxy.validate(key, instance).await,
            None => self.proxy.activate(key, &self.instance_name).await,
        };
        match outcome {
            ProxyOutcome::Rejected(rejection) => return Ok(Err(rejection)),
            ProxyOutcome::Unreachable => {
                return Err(AppError::Unavailable(
                    "The license service could not be reached. Try again later.".to_string(),
                ));
            }
            ProxyOutcome::Answered { .. } => {}
        }
        if let (Some(old), Some(instance)) = (&row.key, &row.instance_id)
            && old != key
        {
            self.proxy.deactivate(old, instance).await;
        }
        let next = match held {
            Some(_) => row.clone(),
            None => state::with_key(&row, key.to_string(), Source::App),
        };
        self.save(state::apply(&next, &outcome, Utc::now())).await?;
        Ok(Ok(self.view()))
    }

    /// Forgets the key, releasing this install's seat (best effort).
    pub async fn remove_key(&self) -> AppResult<LicenseView> {
        let _guard = self.writes.lock().await;
        let row = self.row();
        refuse_server_key(&row)?;
        if let (Some(key), Some(instance)) = (&row.key, &row.instance_id) {
            self.proxy.deactivate(key, instance).await;
        }
        self.save(state::without_key(&row)).await?;
        Ok(self.view())
    }

    /// The customer portal's address for the key.
    pub async fn portal_url(&self) -> AppResult<String> {
        let row = self.row();
        let (Some(key), Some(instance)) = (&row.key, &row.instance_id) else {
            return Err(AppError::Conflict(
                "This install has no active license key".to_string(),
            ));
        };
        self.proxy.portal(key, instance).await.ok_or_else(|| {
            AppError::Unavailable(
                "The license service could not be reached. Try again later.".to_string(),
            )
        })
    }

    async fn save(&self, row: LicenseRow) -> AppResult<()> {
        sqlx::query(
            r#"
            UPDATE license SET key = $1, source = $2, instance_id = $3, status = $4,
                plan = $5, expires_at = $6, trial_started_at = $7, last_checked_at = $8,
                last_ok_at = $9, grace_started_at = $10, past_due = $11, cancels = $12,
                card_expiring = $13
            WHERE id = 1
            "#,
        )
        .bind(&row.key)
        .bind(row.source.unwrap_or(Source::None).key())
        .bind(&row.instance_id)
        .bind(row.status.map(ProxyStatus::key))
        .bind(row.plan.map(Plan::key))
        .bind(row.expires_at)
        .bind(row.trial_started_at)
        .bind(row.last_checked_at)
        .bind(row.last_ok_at)
        .bind(row.grace_started_at)
        .bind(row.renewal.past_due)
        .bind(row.renewal.cancels)
        .bind(row.renewal.card_expiring)
        .execute(&self.pool)
        .await?;
        self.refresh_plus(&row, Utc::now());
        *self.row.write().expect("license lock poisoned") = row;
        Ok(())
    }
}

fn refuse_server_key(row: &LicenseRow) -> AppResult<()> {
    if row.source == Some(Source::Server) {
        return Err(AppError::Conflict(
            "The license key is set on the server and can only be changed there".to_string(),
        ));
    }
    Ok(())
}

async fn read(pool: &DbPool) -> AppResult<LicenseRow> {
    let row: DbRow = sqlx::query_as(
        r#"
        SELECT key, source, instance_id, status, plan, expires_at, trial_started_at,
            last_checked_at, last_ok_at, grace_started_at, past_due, cancels, card_expiring
        FROM license WHERE id = 1
        "#,
    )
    .fetch_one(pool)
    .await?;
    Ok(row.into())
}

/// Answers 402 for every request under it unless Plus is on:
/// `.wrap(license::gate(Feature::Team))`.
pub fn gate(feature: Feature) -> Gate {
    Gate(feature)
}

#[derive(Clone, Copy)]
pub struct Gate(Feature);

impl<S, B> Transform<S, ServiceRequest> for Gate
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = actix_web::Error> + 'static,
    S::Future: 'static,
    B: MessageBody + 'static,
{
    type Response = ServiceResponse<EitherBody<B>>;
    type Error = actix_web::Error;
    type InitError = ();
    type Transform = GateService<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ready(Ok(GateService {
            service,
            feature: self.0,
        }))
    }
}

pub struct GateService<S> {
    service: S,
    feature: Feature,
}

impl<S, B> Service<ServiceRequest> for GateService<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = actix_web::Error> + 'static,
    S::Future: 'static,
    B: MessageBody + 'static,
{
    type Response = ServiceResponse<EitherBody<B>>;
    type Error = actix_web::Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let allowed = req
            .app_data::<web::Data<License>>()
            .is_some_and(|license| license.require(self.feature).is_ok());
        if allowed {
            let fut = self.service.call(req);
            Box::pin(async move { Ok(fut.await?.map_into_left_body()) })
        } else {
            let response = PlusRequired::new(self.feature).error_response();
            Box::pin(async move { Ok(req.into_response(response).map_into_right_body()) })
        }
    }
}

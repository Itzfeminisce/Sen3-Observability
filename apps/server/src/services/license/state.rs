//! What the stored license means at a moment: pure functions over values.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

pub const TRIAL_DAYS: i64 = 30;
pub const GRACE_DAYS: i64 = 7;
pub const OFFLINE_DAYS: i64 = 7;
/// How old a past due key's last check may be before a reader renews it.
pub const PAST_DUE_RECHECK_SECS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum LicenseState {
    Free,
    Trial,
    TrialEnded,
    Active,
    Grace,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = LicenseSource))]
#[serde(rename_all = "snake_case")]
pub enum Source {
    None,
    /// `SEN3_LICENSE_KEY`.
    Server,
    /// Entered in Settings.
    App,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::None => "none",
            Source::Server => "server",
            Source::App => "app",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "server" => Source::Server,
            "app" => Source::App,
            _ => Source::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = LicensePlan))]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    Monthly,
    SixMonthly,
    Yearly,
}

impl Plan {
    pub fn key(self) -> &'static str {
        match self {
            Plan::Monthly => "monthly",
            Plan::SixMonthly => "six_monthly",
            Plan::Yearly => "yearly",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "monthly" => Some(Plan::Monthly),
            "six_monthly" => Some(Plan::SixMonthly),
            "yearly" => Some(Plan::Yearly),
            _ => None,
        }
    }
}

/// The proxy's word on a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyStatus {
    Active,
    Inactive,
    Expired,
    Disabled,
}

impl ProxyStatus {
    pub fn key(self) -> &'static str {
        match self {
            ProxyStatus::Active => "active",
            ProxyStatus::Inactive => "inactive",
            ProxyStatus::Expired => "expired",
            ProxyStatus::Disabled => "disabled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(ProxyStatus::Active),
            "inactive" => Some(ProxyStatus::Inactive),
            "expired" => Some(ProxyStatus::Expired),
            "disabled" => Some(ProxyStatus::Disabled),
            _ => None,
        }
    }
}

/// The features Sen3 Plus unlocks, by their wire code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    Team,
    Roles,
    Sso,
    Alerts,
    MetricMonitors,
    Github,
    Retention,
    Quotas,
    Monitors,
}

impl Feature {
    pub const ALL: [Feature; 9] = [
        Feature::Team,
        Feature::Roles,
        Feature::Sso,
        Feature::Alerts,
        Feature::MetricMonitors,
        Feature::Github,
        Feature::Retention,
        Feature::Quotas,
        Feature::Monitors,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Feature::Team => "team",
            Feature::Roles => "roles",
            Feature::Sso => "sso",
            Feature::Alerts => "alerts",
            Feature::MetricMonitors => "metric_monitors",
            Feature::Github => "github",
            Feature::Retention => "retention",
            Feature::Quotas => "quotas",
            Feature::Monitors => "monitors",
        }
    }
}

/// The `license` row, as values.
#[derive(Clone, Default, PartialEq)]
pub struct LicenseRow {
    pub key: Option<String>,
    pub source: Option<Source>,
    pub instance_id: Option<String>,
    pub status: Option<ProxyStatus>,
    pub plan: Option<Plan>,
    pub expires_at: Option<DateTime<Utc>>,
    pub trial_started_at: Option<DateTime<Utc>>,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub grace_started_at: Option<DateTime<Utc>>,
    pub past_due: bool,
    /// The last answer said another install holds the key. Not stored: every
    /// start checks the key again.
    pub in_use: bool,
}

impl LicenseRow {
    /// This install's seat went to another install, or to nobody.
    pub fn seat_lost(&self) -> bool {
        self.in_use || self.status == Some(ProxyStatus::Inactive)
    }
}

// The key never reaches a log line: Debug shows its hint only.
impl std::fmt::Debug for LicenseRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LicenseRow")
            .field("key_hint", &self.key.as_deref().map(key_hint))
            .field("source", &self.source)
            .field("instance_id", &self.instance_id)
            .field("status", &self.status)
            .field("plan", &self.plan)
            .field("expires_at", &self.expires_at)
            .field("trial_started_at", &self.trial_started_at)
            .field("last_checked_at", &self.last_checked_at)
            .field("last_ok_at", &self.last_ok_at)
            .field("grace_started_at", &self.grace_started_at)
            .field("past_due", &self.past_due)
            .field("in_use", &self.in_use)
            .finish()
    }
}

/// `GET /api/license`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LicenseView {
    pub state: LicenseState,
    pub source: Source,
    #[cfg_attr(feature = "openapi", schema(required))]
    pub plan: Option<Plan>,
    /// The key's first 3 and last 4 characters, never the key.
    #[cfg_attr(feature = "openapi", schema(required))]
    pub key_hint: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required))]
    pub trial_ends_at: Option<DateTime<Utc>>,
    #[cfg_attr(feature = "openapi", schema(required))]
    pub renews_at: Option<DateTime<Utc>>,
    #[cfg_attr(feature = "openapi", schema(required))]
    pub grace_ends_at: Option<DateTime<Utc>>,
    #[cfg_attr(feature = "openapi", schema(required))]
    pub last_checked_at: Option<DateTime<Utc>>,
    /// The last check could not reach the license service.
    pub offline: bool,
    /// The last renewal payment failed and is being retried. Plus stays on
    /// meanwhile, and `renews_at` is the end of the period not yet paid for.
    pub past_due: bool,
    /// Another install holds the key.
    pub key_in_use: bool,
    pub features: BTreeMap<String, bool>,
}

/// How a call to the proxy ended.
#[derive(Debug, Clone, PartialEq)]
pub enum ProxyOutcome {
    Answered {
        status: ProxyStatus,
        instance_id: Option<String>,
        expires_at: Option<DateTime<Utc>>,
        plan: Option<Plan>,
        past_due: bool,
    },
    /// A 4xx: the key is unknown, used up or at its instance limit.
    Rejected(KeyRejection),
    /// No answer: the network, a timeout or a 5xx.
    Unreachable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRejection {
    InvalidKey,
    KeyInUse,
}

impl KeyRejection {
    pub fn code(self) -> &'static str {
        match self {
            KeyRejection::InvalidKey => "invalid_key",
            KeyRejection::KeyInUse => "key_in_use",
        }
    }
}

pub fn key_hint(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() < 8 {
        return "••••".to_string();
    }
    let head: String = chars[..3].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}-••••-{tail}")
}

/// The license as it stands at `now`.
pub fn evaluate(row: &LicenseRow, now: DateTime<Utc>) -> LicenseView {
    let offline = row.key.is_some()
        && match (row.last_checked_at, row.last_ok_at) {
            (Some(checked), Some(ok)) => checked > ok,
            (Some(_), None) => true,
            (None, _) => false,
        };
    let mut trial_ends_at = row.trial_started_at.map(|t| t + Duration::days(TRIAL_DAYS));
    let mut renews_at = None;
    let mut grace_ends_at = None;

    let paid = match (&row.key, row.status) {
        (Some(_), Some(status)) => Some(match status {
            ProxyStatus::Active => match row.expires_at {
                Some(end) if now >= end => grace(end, now, &mut grace_ends_at),
                end => {
                    renews_at = end;
                    LicenseState::Active
                }
            },
            ProxyStatus::Inactive | ProxyStatus::Expired => match row.grace_started_at {
                Some(start) => grace(start, now, &mut grace_ends_at),
                None => LicenseState::Expired,
            },
            ProxyStatus::Disabled => LicenseState::Expired,
        }),
        _ => None,
    };

    let state = match paid {
        Some(state) => {
            trial_ends_at = None;
            let stale = row
                .last_ok_at
                .is_none_or(|ok| now >= ok + Duration::days(OFFLINE_DAYS));
            if offline && stale && state != LicenseState::Expired {
                renews_at = None;
                grace_ends_at = None;
                LicenseState::Expired
            } else {
                state
            }
        }
        None => match trial_ends_at {
            Some(end) if now < end => LicenseState::Trial,
            Some(_) => LicenseState::TrialEnded,
            None => LicenseState::Free,
        },
    };

    let enabled = plus_enabled(state);
    LicenseView {
        state,
        source: row.source.unwrap_or(Source::None),
        plan: row.plan.filter(|_| paid.is_some()),
        key_hint: row.key.as_deref().map(key_hint),
        trial_ends_at,
        renews_at,
        grace_ends_at,
        last_checked_at: row.last_checked_at,
        offline,
        past_due: enabled && row.past_due,
        key_in_use: row.in_use,
        features: Feature::ALL
            .iter()
            .map(|f| (f.code().to_string(), enabled))
            .collect(),
    }
}

fn grace(
    start: DateTime<Utc>,
    now: DateTime<Utc>,
    ends: &mut Option<DateTime<Utc>>,
) -> LicenseState {
    let end = start + Duration::days(GRACE_DAYS);
    if now < end {
        *ends = Some(end);
        LicenseState::Grace
    } else {
        LicenseState::Expired
    }
}

/// Whether the Plus features are on in `state`.
pub fn plus_enabled(state: LicenseState) -> bool {
    matches!(
        state,
        LicenseState::Trial | LicenseState::Active | LicenseState::Grace
    )
}

/// The row after a validate (or activate) call that ended in `outcome`.
pub fn apply(row: &LicenseRow, outcome: &ProxyOutcome, now: DateTime<Utc>) -> LicenseRow {
    let mut next = row.clone();
    next.last_checked_at = Some(now);
    match outcome {
        ProxyOutcome::Answered {
            status,
            instance_id,
            expires_at,
            plan,
            past_due,
        } => {
            next.last_ok_at = Some(now);
            next.in_use = false;
            next.status = Some(*status);
            next.expires_at = *expires_at;
            next.plan = plan.or(row.plan);
            next.past_due = *past_due;
            if instance_id.is_some() {
                next.instance_id = instance_id.clone();
            }
            next.grace_started_at = match status {
                ProxyStatus::Active | ProxyStatus::Disabled => None,
                // Grace runs from the lapse after an active answer: the expiry
                // when it passed before this check, else now.
                ProxyStatus::Inactive | ProxyStatus::Expired => match row.status {
                    Some(ProxyStatus::Active) => row
                        .grace_started_at
                        .or(Some(row.expires_at.map_or(now, |e| e.min(now)))),
                    _ => row.grace_started_at,
                },
            };
        }
        ProxyOutcome::Rejected(rejection) => {
            next.last_ok_at = Some(now);
            next.in_use = *rejection == KeyRejection::KeyInUse;
            next.status = Some(ProxyStatus::Disabled);
            next.grace_started_at = None;
            next.past_due = false;
        }
        ProxyOutcome::Unreachable => {}
    }
    next
}

/// Whether a past due key is worth asking about again: the card may have been
/// fixed since, and the daily check is up to a day away.
pub fn recheck_due(row: &LicenseRow, now: DateTime<Utc>) -> bool {
    row.past_due
        && row
            .last_checked_at
            .is_none_or(|at| now >= at + Duration::seconds(PAST_DUE_RECHECK_SECS))
}

/// The row once `key` replaces whatever key it held, before any check.
pub fn with_key(row: &LicenseRow, key: String, source: Source) -> LicenseRow {
    LicenseRow {
        key: Some(key),
        source: Some(source),
        trial_started_at: row.trial_started_at,
        ..LicenseRow::default()
    }
}

/// The row with no key, keeping only whether the trial was used.
pub fn without_key(row: &LicenseRow) -> LicenseRow {
    LicenseRow {
        trial_started_at: row.trial_started_at,
        ..LicenseRow::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const KEY: &str = "S3P-TEST-0000";

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap()
    }

    fn days(n: i64) -> DateTime<Utc> {
        t0() + Duration::days(n)
    }

    fn paid(status: ProxyStatus) -> LicenseRow {
        LicenseRow {
            key: Some(KEY.to_string()),
            source: Some(Source::App),
            instance_id: Some("inst-1".to_string()),
            status: Some(status),
            plan: Some(Plan::Monthly),
            expires_at: Some(days(30)),
            last_checked_at: Some(t0()),
            last_ok_at: Some(t0()),
            ..LicenseRow::default()
        }
    }

    #[test]
    fn a_fresh_install_is_free_with_every_feature_off() {
        let view = evaluate(&LicenseRow::default(), t0());
        assert_eq!(view.state, LicenseState::Free);
        assert_eq!(view.source, Source::None);
        assert_eq!(view.key_hint, None);
        assert!(!view.offline);
        assert_eq!(view.features.len(), 9);
        assert!(view.features.values().all(|on| !on));
    }

    #[test]
    fn the_trial_lasts_thirty_days_to_the_second() {
        let row = LicenseRow {
            trial_started_at: Some(t0()),
            ..LicenseRow::default()
        };
        let during = evaluate(&row, days(30) - Duration::seconds(1));
        assert_eq!(during.state, LicenseState::Trial);
        assert_eq!(during.trial_ends_at, Some(days(30)));
        assert!(during.features["team"]);
        let after = evaluate(&row, days(30));
        assert_eq!(after.state, LicenseState::TrialEnded);
        assert!(!after.features["sso"]);
    }

    #[test]
    fn an_active_key_renews_at_its_expiry() {
        let view = evaluate(&paid(ProxyStatus::Active), days(29));
        assert_eq!(view.state, LicenseState::Active);
        assert_eq!(view.renews_at, Some(days(30)));
        assert_eq!(view.plan, Some(Plan::Monthly));
        assert_eq!(view.key_hint.as_deref(), Some("S3P-••••-0000"));
        assert!(view.features["metric_monitors"]);
    }

    #[test]
    fn an_active_key_with_no_expiry_stays_active() {
        let row = LicenseRow {
            expires_at: None,
            ..paid(ProxyStatus::Active)
        };
        assert_eq!(evaluate(&row, days(400)).state, LicenseState::Active);
    }

    #[test]
    fn an_active_key_past_its_expiry_gets_seven_days_of_grace() {
        let row = paid(ProxyStatus::Active);
        let at = evaluate(&row, days(30));
        assert_eq!(at.state, LicenseState::Grace);
        assert_eq!(at.grace_ends_at, Some(days(37)));
        assert_eq!(at.renews_at, None);
        assert!(at.features["github"]);
        assert_eq!(
            evaluate(&row, days(37) - Duration::seconds(1)).state,
            LicenseState::Grace
        );
        assert_eq!(evaluate(&row, days(37)).state, LicenseState::Expired);
    }

    #[test]
    fn a_lapsed_key_is_in_grace_for_seven_days_from_the_lapse() {
        let row = LicenseRow {
            grace_started_at: Some(days(10)),
            ..paid(ProxyStatus::Inactive)
        };
        let view = evaluate(&row, days(16));
        assert_eq!(view.state, LicenseState::Grace);
        assert_eq!(view.grace_ends_at, Some(days(17)));
        let ended = evaluate(&row, days(17));
        assert_eq!(ended.state, LicenseState::Expired);
        assert!(ended.features.values().all(|on| !on));
    }

    #[test]
    fn a_lapsed_key_with_no_grace_is_expired() {
        assert_eq!(
            evaluate(&paid(ProxyStatus::Expired), t0()).state,
            LicenseState::Expired
        );
    }

    #[test]
    fn a_disabled_key_is_expired_at_once() {
        assert_eq!(
            evaluate(&paid(ProxyStatus::Disabled), t0()).state,
            LicenseState::Expired
        );
    }

    #[test]
    fn offline_keeps_the_last_state_for_seven_days_from_the_last_answer() {
        let row = LicenseRow {
            expires_at: Some(days(60)),
            last_checked_at: Some(days(3)),
            ..paid(ProxyStatus::Active)
        };
        let view = evaluate(&row, days(7) - Duration::seconds(1));
        assert_eq!(view.state, LicenseState::Active);
        assert!(view.offline);
        let stale = evaluate(&row, days(7));
        assert_eq!(stale.state, LicenseState::Expired);
        assert!(stale.offline);
        assert_eq!(stale.renews_at, None);
    }

    #[test]
    fn an_answer_after_an_outage_is_online_again() {
        let row = LicenseRow {
            last_checked_at: Some(days(1)),
            last_ok_at: Some(days(1)),
            ..paid(ProxyStatus::Active)
        };
        assert!(!evaluate(&row, days(2)).offline);
    }

    #[test]
    fn a_key_never_validated_leaves_the_trial_in_charge() {
        let row = LicenseRow {
            key: Some(KEY.to_string()),
            source: Some(Source::Server),
            trial_started_at: Some(t0()),
            last_checked_at: Some(t0()),
            ..LicenseRow::default()
        };
        let view = evaluate(&row, days(1));
        assert_eq!(view.state, LicenseState::Trial);
        assert_eq!(view.source, Source::Server);
        assert!(view.offline);
        assert_eq!(evaluate(&row, days(31)).state, LicenseState::TrialEnded);
    }

    #[test]
    fn a_paid_key_hides_the_trial_end() {
        let row = LicenseRow {
            trial_started_at: Some(t0()),
            ..paid(ProxyStatus::Active)
        };
        assert_eq!(evaluate(&row, days(1)).trial_ends_at, None);
    }

    #[test]
    fn plus_is_on_in_trial_active_and_grace_only() {
        use LicenseState::*;
        for (state, on) in [
            (Free, false),
            (Trial, true),
            (TrialEnded, false),
            (Active, true),
            (Grace, true),
            (Expired, false),
        ] {
            assert_eq!(plus_enabled(state), on, "{state:?}");
        }
    }

    #[test]
    fn a_short_key_shows_no_characters() {
        assert_eq!(key_hint("S3P-0"), "••••");
    }

    #[test]
    fn an_answer_records_the_check_and_clears_grace_when_active() {
        let row = LicenseRow {
            grace_started_at: Some(t0()),
            ..paid(ProxyStatus::Inactive)
        };
        let next = apply(
            &row,
            &ProxyOutcome::Answered {
                status: ProxyStatus::Active,
                instance_id: None,
                expires_at: Some(days(60)),
                plan: Some(Plan::Yearly),
                past_due: false,
            },
            days(1),
        );
        assert_eq!(next.status, Some(ProxyStatus::Active));
        assert_eq!(next.grace_started_at, None);
        assert_eq!(next.last_ok_at, Some(days(1)));
        assert_eq!(next.last_checked_at, Some(days(1)));
        assert_eq!(next.instance_id.as_deref(), Some("inst-1"));
        assert_eq!(next.plan, Some(Plan::Yearly));
    }

    #[test]
    fn the_first_lapse_after_active_starts_grace_once() {
        let lapsed = ProxyOutcome::Answered {
            status: ProxyStatus::Inactive,
            instance_id: None,
            expires_at: None,
            plan: None,
            past_due: false,
        };
        let first = apply(&paid(ProxyStatus::Active), &lapsed, days(2));
        assert_eq!(first.grace_started_at, Some(days(2)));
        let second = apply(&first, &lapsed, days(3));
        assert_eq!(second.grace_started_at, Some(days(2)));
        assert_eq!(evaluate(&second, days(3)).state, LicenseState::Grace);
    }

    #[test]
    fn a_lapse_seen_after_the_expiry_starts_grace_at_the_expiry() {
        let lapsed = ProxyOutcome::Answered {
            status: ProxyStatus::Expired,
            instance_id: None,
            expires_at: Some(days(30)),
            plan: None,
            past_due: false,
        };
        let next = apply(&paid(ProxyStatus::Active), &lapsed, days(35));
        assert_eq!(next.grace_started_at, Some(days(30)));
        assert_eq!(evaluate(&next, days(36)).state, LicenseState::Grace);
        assert_eq!(evaluate(&next, days(37)).state, LicenseState::Expired);
    }

    #[test]
    fn debug_shows_the_key_hint_only() {
        let printed = format!("{:?}", paid(ProxyStatus::Active));
        assert!(!printed.contains(KEY));
        assert!(printed.contains(&key_hint(KEY)));
    }

    #[test]
    fn a_key_that_was_never_active_gets_no_grace() {
        let lapsed = ProxyOutcome::Answered {
            status: ProxyStatus::Expired,
            instance_id: None,
            expires_at: None,
            plan: None,
            past_due: false,
        };
        let next = apply(&LicenseRow::default(), &lapsed, t0());
        assert_eq!(next.grace_started_at, None);
    }

    #[test]
    fn an_unreachable_proxy_only_records_the_attempt() {
        let row = paid(ProxyStatus::Active);
        let next = apply(&row, &ProxyOutcome::Unreachable, days(1));
        assert_eq!(next.last_checked_at, Some(days(1)));
        assert_eq!(next.last_ok_at, row.last_ok_at);
        assert_eq!(next.status, row.status);
    }

    #[test]
    fn a_rejected_key_is_disabled() {
        let next = apply(
            &paid(ProxyStatus::Active),
            &ProxyOutcome::Rejected(KeyRejection::InvalidKey),
            days(1),
        );
        assert_eq!(evaluate(&next, days(1)).state, LicenseState::Expired);
    }

    /// What the service answers while a renewal payment fails, or not.
    fn answered(past_due: bool) -> ProxyOutcome {
        ProxyOutcome::Answered {
            status: ProxyStatus::Active,
            instance_id: None,
            expires_at: Some(days(60)),
            plan: None,
            past_due,
        }
    }

    #[test]
    fn a_failed_payment_changes_the_notice_and_nothing_else() {
        let row = paid(ProxyStatus::Active);
        let ok = evaluate(&apply(&row, &answered(false), days(31)), days(31));
        let failed = evaluate(&apply(&row, &answered(true), days(31)), days(31));
        assert!(!ok.past_due);
        assert_eq!(failed.state, LicenseState::Active);
        assert_eq!(
            failed,
            LicenseView {
                past_due: true,
                ..ok
            }
        );
    }

    #[test]
    fn a_past_due_key_is_so_until_the_service_says_otherwise() {
        let row = apply(&paid(ProxyStatus::Active), &answered(true), days(31));
        assert!(apply(&row, &ProxyOutcome::Unreachable, days(32)).past_due);
        assert!(!apply(&row, &answered(false), days(32)).past_due);
        let rejected = ProxyOutcome::Rejected(KeyRejection::InvalidKey);
        assert!(!apply(&row, &rejected, days(32)).past_due);
    }

    #[test]
    fn a_key_that_turned_plus_off_is_not_past_due() {
        let row = LicenseRow {
            past_due: true,
            ..paid(ProxyStatus::Active)
        };
        let grace = evaluate(&row, days(31));
        assert_eq!(grace.state, LicenseState::Grace);
        assert!(grace.past_due);
        let expired = evaluate(&row, days(37));
        assert_eq!(expired.state, LicenseState::Expired);
        assert!(!expired.past_due);
    }

    #[test]
    fn only_a_past_due_key_is_asked_about_again_and_once_a_minute() {
        let row = paid(ProxyStatus::Active);
        assert!(!recheck_due(&row, days(1)));
        let row = LicenseRow {
            past_due: true,
            ..row
        };
        assert!(!recheck_due(&row, t0() + Duration::seconds(59)));
        assert!(recheck_due(&row, t0() + Duration::seconds(60)));
    }

    #[test]
    fn a_key_held_elsewhere_is_said_until_an_answer_says_otherwise() {
        let row = paid(ProxyStatus::Active);
        let elsewhere = ProxyOutcome::Rejected(KeyRejection::KeyInUse);
        let next = apply(&row, &elsewhere, days(1));
        let view = evaluate(&next, days(1));
        assert!(view.key_in_use);
        assert_eq!(view.state, LicenseState::Expired);
        assert!(next.seat_lost());

        assert!(apply(&next, &ProxyOutcome::Unreachable, days(2)).in_use);
        let invalid = ProxyOutcome::Rejected(KeyRejection::InvalidKey);
        assert!(!apply(&next, &invalid, days(2)).seat_lost());
        assert!(!without_key(&next).in_use);
    }

    #[test]
    fn a_new_key_or_none_keeps_only_the_trial() {
        let row = LicenseRow {
            trial_started_at: Some(t0()),
            grace_started_at: Some(t0()),
            past_due: true,
            ..paid(ProxyStatus::Active)
        };
        let next = with_key(&row, "S3P-TEST-1111".to_string(), Source::Server);
        assert_eq!(next.source, Some(Source::Server));
        assert_eq!(next.status, None);
        assert!(!next.past_due);
        assert_eq!(next.trial_started_at, Some(t0()));
        let cleared = without_key(&row);
        assert_eq!(cleared.key, None);
        assert!(!cleared.past_due);
        assert_eq!(cleared.trial_started_at, Some(t0()));
    }
}

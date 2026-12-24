//! What the stored license means at a moment: pure functions over values.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

pub const TRIAL_DAYS: i64 = 30;
/// How long an outage of the license service is waited out, from its last
/// answer. A renewal date that passes meanwhile changes nothing.
pub const OFFLINE_DAYS: i64 = 7;
/// How long past its date a renewal may go unconfirmed by a service that does
/// answer: the news of a payment can be late.
pub const RENEWAL_SLACK_DAYS: i64 = 3;
/// How long Plus stays on once nobody holds the key: the owner may have
/// confirmed moving it by mistake, and can take it back.
pub const RELEASED_DAYS: i64 = 3;
/// How long before a renewal the service looks at the card.
pub const RENEWS_SOON_DAYS: i64 = 3;
/// How long before a canceled subscription ends it is asked about once more,
/// so a cancellation taken back that day costs no Plus.
const LAST_LOOK_MINUTES: i64 = 10;
/// How old the last check of an unsettled key may be: for a reader, who may
/// have just paid, and for the server on its own.
const READER_RECHECK_SECS: i64 = 60;
const RECHECK_SECS: i64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum LicenseState {
    Free,
    Trial,
    TrialEnded,
    Active,
    /// No install holds the key any more. Plus stays on here until
    /// `grace_ends_at`, for a move confirmed by mistake.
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

/// What the service adds about the next payment of an active key. What it
/// leaves out is not so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Renewal {
    /// The last one failed and is not paid yet.
    pub past_due: bool,
    /// There is none: the subscription ends with the period already paid.
    pub cancels: bool,
    /// The card will have expired by then.
    pub card_expiring: bool,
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
    Replay,
}

impl Feature {
    pub const ALL: [Feature; 10] = [
        Feature::Team,
        Feature::Roles,
        Feature::Sso,
        Feature::Alerts,
        Feature::MetricMonitors,
        Feature::Github,
        Feature::Retention,
        Feature::Quotas,
        Feature::Monitors,
        Feature::Replay,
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
            Feature::Replay => "replay",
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
    pub renewal: Renewal,
    /// The last answer said another install holds the key. Not stored: every
    /// start checks the key again.
    pub in_use: bool,
}

impl LicenseRow {
    /// This install's seat went to another install, or to nobody.
    pub fn seat_lost(&self) -> bool {
        self.in_use || self.status == Some(ProxyStatus::Inactive)
    }

    /// The last check got no answer.
    fn offline(&self) -> bool {
        self.key.is_some()
            && match (self.last_checked_at, self.last_ok_at) {
                (Some(checked), Some(ok)) => checked > ok,
                (Some(_), None) => true,
                (None, _) => false,
            }
    }

    /// The date the paid period ends, unless the subscription is over.
    fn period_end(&self) -> Option<DateTime<Utc>> {
        match self.status {
            Some(ProxyStatus::Active | ProxyStatus::Inactive) => self.expires_at,
            _ => None,
        }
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
            .field("renewal", &self.renewal)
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
    /// When the paid period ends: the key renews then, or ends if `cancels`.
    /// In the past while the renewal is not confirmed yet.
    #[cfg_attr(feature = "openapi", schema(required))]
    pub renews_at: Option<DateTime<Utc>>,
    #[cfg_attr(feature = "openapi", schema(required))]
    pub grace_ends_at: Option<DateTime<Utc>>,
    #[cfg_attr(feature = "openapi", schema(required))]
    pub last_checked_at: Option<DateTime<Utc>>,
    /// The last check could not reach the license service. `expired` with this
    /// means it has been out of reach for too long. Not said of a key that is
    /// known to be over.
    pub offline: bool,
    /// The last renewal payment failed. Plus stays on for three days for it to
    /// be paid, and `renews_at` is the end of the period not yet paid for.
    pub past_due: bool,
    /// The subscription was canceled: Plus ends at `renews_at`.
    pub cancels: bool,
    /// The card will have expired by `renews_at`. Known three days before it.
    pub card_expiring: bool,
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
        renewal: Renewal,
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
    let mut trial_ends_at = row.trial_started_at.map(|t| t + Duration::days(TRIAL_DAYS));
    let mut renews_at = None;
    let mut grace_ends_at = None;
    let mut offline = row.offline();

    let state = match row.status.filter(|_| row.key.is_some()) {
        Some(status) => {
            trial_ends_at = None;
            let state = match status {
                ProxyStatus::Active if renewal_holds(row, now) => {
                    renews_at = row.expires_at;
                    LicenseState::Active
                }
                ProxyStatus::Inactive => {
                    grace_ends_at = row
                        .grace_started_at
                        .map(|start| start + Duration::days(RELEASED_DAYS))
                        .filter(|end| now < *end);
                    match grace_ends_at {
                        Some(_) => LicenseState::Grace,
                        None => LicenseState::Expired,
                    }
                }
                _ => LicenseState::Expired,
            };
            if state == LicenseState::Expired {
                offline &= status == ProxyStatus::Active || row.in_use;
                state
            } else if offline && stale(row, now) {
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
        plan: row
            .plan
            .filter(|_| row.key.is_some() && row.status.is_some()),
        key_hint: row.key.as_deref().map(key_hint),
        trial_ends_at,
        renews_at,
        grace_ends_at,
        last_checked_at: row.last_checked_at,
        offline,
        past_due: enabled && row.renewal.past_due,
        cancels: enabled && row.renewal.cancels,
        card_expiring: enabled && row.renewal.card_expiring,
        key_in_use: row.in_use,
        features: Feature::ALL
            .iter()
            .map(|f| (f.code().to_string(), enabled))
            .collect(),
    }
}

/// Whether a key last answered `active` is still on. Past the end of its
/// period, a canceled one is over; any other has either renewed or not been
/// paid, and the service has yet to say which.
fn renewal_holds(row: &LicenseRow, now: DateTime<Utc>) -> bool {
    match row.expires_at {
        Some(end) if now >= end => {
            // An outage has its own limit.
            !row.renewal.cancels
                && (row.offline() || now < end + Duration::days(RENEWAL_SLACK_DAYS))
        }
        _ => true,
    }
}

/// The service has been out of reach for longer than Plus waits for it.
fn stale(row: &LicenseRow, now: DateTime<Utc>) -> bool {
    row.last_ok_at
        .is_none_or(|ok| now >= ok + Duration::days(OFFLINE_DAYS))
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
            renewal,
        } => {
            next.last_ok_at = Some(now);
            next.in_use = false;
            next.status = Some(*status);
            next.expires_at = *expires_at;
            next.plan = plan.or(row.plan);
            next.renewal = *renewal;
            if instance_id.is_some() {
                next.instance_id = instance_id.clone();
            }
            next.grace_started_at = match (status, row.status) {
                (ProxyStatus::Inactive, Some(ProxyStatus::Active)) => Some(now),
                (ProxyStatus::Inactive, Some(ProxyStatus::Inactive)) => row.grace_started_at,
                _ => None,
            };
        }
        ProxyOutcome::Rejected(rejection) => {
            next.last_ok_at = Some(now);
            next.in_use = *rejection == KeyRejection::KeyInUse;
            next.status = Some(ProxyStatus::Disabled);
            next.grace_started_at = None;
            next.renewal = Renewal::default();
        }
        ProxyOutcome::Unreachable => {}
    }
    next
}

/// Whether the server should ask about the key before the daily check does.
pub fn recheck_due(row: &LicenseRow, now: DateTime<Utc>) -> bool {
    outdated(row, now)
        || ((row.offline() || unsettled(row, now)) && checked_before(row, now, RECHECK_SECS))
}

/// Whether to ask before answering a reader. An ended key counts too: it may
/// have been paid since. A service out of reach is not worth their wait.
pub fn reader_recheck_due(row: &LicenseRow, now: DateTime<Utc>) -> bool {
    let ended = row.key.is_some() && row.status == Some(ProxyStatus::Expired);
    outdated(row, now)
        || (!row.offline()
            && (ended || unsettled(row, now))
            && checked_before(row, now, READER_RECHECK_SECS))
}

/// The last answer is from before a date that may have changed it.
fn outdated(row: &LicenseRow, now: DateTime<Utc>) -> bool {
    let (Some(end), Some(checked)) = (row.period_end(), row.last_checked_at) else {
        return false;
    };
    let over = if row.renewal.cancels {
        end - Duration::minutes(LAST_LOOK_MINUTES)
    } else {
        end
    };
    [end - Duration::days(RENEWS_SOON_DAYS), over]
        .iter()
        .any(|at| checked < *at && *at <= now)
}

/// The next answer is likely to differ from the last, and soon.
fn unsettled(row: &LicenseRow, now: DateTime<Utc>) -> bool {
    row.renewal.past_due
        || row.renewal.card_expiring
        || row.period_end().is_some_and(|end| now >= end)
}

fn checked_before(row: &LicenseRow, now: DateTime<Utc>, secs: i64) -> bool {
    row.last_checked_at
        .is_some_and(|at| now >= at + Duration::seconds(secs))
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
        assert_eq!(view.features.len(), 10);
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
    fn a_renewal_may_go_unconfirmed_for_three_days() {
        let row = LicenseRow {
            last_checked_at: Some(days(29)),
            last_ok_at: Some(days(29)),
            ..paid(ProxyStatus::Active)
        };
        for at in [days(30), days(33) - Duration::seconds(1)] {
            let view = evaluate(&row, at);
            assert_eq!(view.state, LicenseState::Active);
            assert_eq!(view.renews_at, Some(days(30)));
            assert_eq!(view.grace_ends_at, None);
            assert!(!view.past_due && !view.offline);
            assert!(view.features["github"]);
        }
        let ended = evaluate(&row, days(33));
        assert_eq!(ended.state, LicenseState::Expired);
        assert_eq!(ended.renews_at, None);
        assert!(ended.features.values().all(|on| !on));
    }

    #[test]
    fn a_late_confirmation_keeps_plus_on_throughout() {
        let old_period = answered(ProxyStatus::Active, Some(days(30)), Renewal::default());
        let new_period = answered(ProxyStatus::Active, Some(days(60)), Renewal::default());
        let mut row = paid(ProxyStatus::Active);
        for (at, outcome) in [
            (days(29), &old_period),
            (days(30), &old_period),
            (days(32), &old_period),
            (days(33) - Duration::seconds(1), &new_period),
        ] {
            assert_eq!(evaluate(&row, at).state, LicenseState::Active, "{at}");
            row = apply(&row, outcome, at);
        }
        assert_eq!(evaluate(&row, days(34)).renews_at, Some(days(60)));
    }

    #[test]
    fn an_ended_subscription_turns_plus_off_at_the_answer() {
        let before = apply(&paid(ProxyStatus::Active), &active_until(60), days(33));
        assert_eq!(evaluate(&before, days(33)).state, LicenseState::Active);
        let ended = answered(ProxyStatus::Expired, Some(days(60)), Renewal::default());
        let row = apply(&before, &ended, days(33));
        assert_eq!(row.grace_started_at, None);
        assert_eq!(evaluate(&row, days(33)).state, LicenseState::Expired);
        // A subscription paid for again is on at the answer too.
        let again = apply(&row, &active_until(90), days(40));
        assert_eq!(evaluate(&again, days(40)).state, LicenseState::Active);
    }

    #[test]
    fn a_canceled_subscription_ends_with_its_period() {
        let canceled = Renewal {
            cancels: true,
            ..Renewal::default()
        };
        let row = apply(
            &paid(ProxyStatus::Active),
            &answered(ProxyStatus::Active, Some(days(30)), canceled),
            days(29),
        );
        let last = evaluate(&row, days(30) - Duration::seconds(1));
        assert_eq!(last.state, LicenseState::Active);
        assert_eq!(last.renews_at, Some(days(30)));
        assert!(last.cancels);
        // Nor does an outage at that moment add anything.
        for row in [
            row.clone(),
            apply(&row, &ProxyOutcome::Unreachable, days(30)),
        ] {
            let ended = evaluate(&row, days(30));
            assert_eq!(ended.state, LicenseState::Expired);
            assert!(!ended.cancels);
        }
    }

    #[test]
    fn a_key_nobody_holds_keeps_plus_for_three_days() {
        let released = answered(ProxyStatus::Inactive, Some(days(30)), Renewal::default());
        let row = apply(&paid(ProxyStatus::Active), &released, days(10));
        let row = apply(&row, &released, days(11));
        let view = evaluate(&row, days(13) - Duration::seconds(1));
        assert_eq!(view.state, LicenseState::Grace);
        assert_eq!(view.grace_ends_at, Some(days(13)));
        let ended = evaluate(&row, days(13));
        assert_eq!(ended.state, LicenseState::Expired);
        assert_eq!(ended.grace_ends_at, None);
        assert!(ended.features.values().all(|on| !on));
    }

    #[test]
    fn an_upgrade_in_the_middle_of_the_old_grace_follows_the_new_rules() {
        let row = |status, started| LicenseRow {
            grace_started_at: Some(started),
            last_checked_at: Some(days(31)),
            last_ok_at: Some(days(31)),
            ..paid(status)
        };
        let state = |row: &LicenseRow| evaluate(row, days(31)).state;
        assert_eq!(
            state(&row(ProxyStatus::Expired, days(30))),
            LicenseState::Expired
        );
        assert_eq!(
            state(&row(ProxyStatus::Inactive, days(30))),
            LicenseState::Grace
        );
        assert_eq!(
            state(&row(ProxyStatus::Inactive, days(27))),
            LicenseState::Expired
        );
        // Paid late: the next answer clears what was counted.
        let back = apply(
            &row(ProxyStatus::Expired, days(30)),
            &active_until(60),
            days(31),
        );
        assert_eq!(back.grace_started_at, None);
        assert_eq!(state(&back), LicenseState::Active);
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
    fn an_outage_across_the_renewal_is_waited_out_the_same() {
        let row = LicenseRow {
            last_checked_at: Some(days(28)),
            last_ok_at: Some(days(28)),
            ..paid(ProxyStatus::Active)
        };
        let row = apply(&row, &ProxyOutcome::Unreachable, days(29));
        for at in [days(30), days(33), days(35) - Duration::seconds(1)] {
            let view = evaluate(&row, at);
            assert_eq!(view.state, LicenseState::Active, "{at}");
            assert!(view.offline && !view.past_due);
        }
        let stale = evaluate(&row, days(35));
        assert_eq!(stale.state, LicenseState::Expired);
        assert!(stale.offline);
        // It renewed meanwhile, and the service is back.
        let back = apply(&row, &active_until(60), days(36));
        assert_eq!(evaluate(&back, days(36)).state, LicenseState::Active);
    }

    #[test]
    fn a_key_known_to_be_over_is_not_offline() {
        for status in [ProxyStatus::Expired, ProxyStatus::Disabled] {
            let row = apply(&paid(status), &ProxyOutcome::Unreachable, days(1));
            assert!(!evaluate(&row, days(1)).offline);
        }
        let elsewhere = LicenseRow {
            in_use: true,
            ..paid(ProxyStatus::Disabled)
        };
        let row = apply(&elsewhere, &ProxyOutcome::Unreachable, days(1));
        assert!(evaluate(&row, days(1)).offline);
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
                renewal: Renewal::default(),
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
    fn debug_shows_the_key_hint_only() {
        let printed = format!("{:?}", paid(ProxyStatus::Active));
        assert!(!printed.contains(KEY));
        assert!(printed.contains(&key_hint(KEY)));
    }

    #[test]
    fn a_key_that_was_never_active_gets_no_grace() {
        let released = answered(ProxyStatus::Inactive, None, Renewal::default());
        let next = apply(&LicenseRow::default(), &released, t0());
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

    fn answered(
        status: ProxyStatus,
        expires_at: Option<DateTime<Utc>>,
        renewal: Renewal,
    ) -> ProxyOutcome {
        ProxyOutcome::Answered {
            status,
            instance_id: None,
            expires_at,
            plan: None,
            renewal,
        }
    }

    fn active_until(day: i64) -> ProxyOutcome {
        answered(ProxyStatus::Active, Some(days(day)), Renewal::default())
    }

    const PAST_DUE: Renewal = Renewal {
        past_due: true,
        cancels: false,
        card_expiring: false,
    };

    #[test]
    fn a_failed_payment_changes_the_notice_and_nothing_else() {
        let row = paid(ProxyStatus::Active);
        let failed = answered(ProxyStatus::Active, Some(days(60)), PAST_DUE);
        let ok = evaluate(&apply(&row, &active_until(60), days(31)), days(31));
        let failed = evaluate(&apply(&row, &failed, days(31)), days(31));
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
        let failed = answered(ProxyStatus::Active, Some(days(60)), PAST_DUE);
        let row = apply(&paid(ProxyStatus::Active), &failed, days(31));
        let past_due = |outcome| apply(&row, &outcome, days(32)).renewal.past_due;
        assert!(past_due(ProxyOutcome::Unreachable));
        assert!(!past_due(active_until(60)));
        assert!(!past_due(ProxyOutcome::Rejected(KeyRejection::InvalidKey)));
    }

    #[test]
    fn a_key_that_turned_plus_off_has_no_notice() {
        let row = LicenseRow {
            renewal: Renewal {
                past_due: true,
                cancels: true,
                card_expiring: true,
            },
            ..paid(ProxyStatus::Expired)
        };
        let view = evaluate(&row, days(1));
        assert_eq!(view.state, LicenseState::Expired);
        assert!(!view.past_due && !view.cancels && !view.card_expiring);
    }

    /// `row` as last checked at `at`, with an answer.
    fn checked(row: &LicenseRow, at: DateTime<Utc>) -> LicenseRow {
        LicenseRow {
            last_checked_at: Some(at),
            last_ok_at: Some(at),
            ..row.clone()
        }
    }

    const SECOND: Duration = Duration::seconds(1);
    const MINUTE: Duration = Duration::minutes(1);
    const HOUR: Duration = Duration::hours(1);

    #[test]
    fn a_settled_key_waits_for_the_daily_check() {
        let row = checked(&paid(ProxyStatus::Active), days(1));
        for due in [recheck_due, reader_recheck_due] {
            assert!(!due(&row, days(2)));
            assert!(!due(&LicenseRow::default(), days(2)));
        }
    }

    #[test]
    fn a_renewal_is_asked_about_three_days_before_and_when_it_comes() {
        let row = paid(ProxyStatus::Active);
        for due in [recheck_due, reader_recheck_due] {
            for at in [days(27), days(30)] {
                let row = checked(&row, at - HOUR);
                assert!(!due(&row, at - SECOND));
                assert!(due(&row, at));
                assert!(!due(&checked(&row, at), at + SECOND), "once");
            }
        }
    }

    #[test]
    fn a_canceled_key_is_asked_about_just_before_it_ends() {
        let canceled = LicenseRow {
            renewal: Renewal {
                cancels: true,
                ..Renewal::default()
            },
            ..paid(ProxyStatus::Active)
        };
        let row = checked(&canceled, days(29));
        let look = days(30) - Duration::minutes(LAST_LOOK_MINUTES);
        assert!(!recheck_due(&row, look - SECOND));
        assert!(recheck_due(&row, look));
        // Taken back: it renews like any other.
        let row = apply(&row, &active_until(30), look);
        assert_eq!(evaluate(&row, days(30)).state, LicenseState::Active);
    }

    #[test]
    fn an_unsettled_key_is_asked_about_hourly_and_for_readers_each_minute() {
        let notice = |renewal| LicenseRow {
            renewal,
            ..paid(ProxyStatus::Active)
        };
        for (row, at) in [
            (notice(PAST_DUE), days(1)),
            (
                notice(Renewal {
                    card_expiring: true,
                    ..Renewal::default()
                }),
                days(28),
            ),
            // The renewal date has passed and the service has no news.
            (paid(ProxyStatus::Active), days(31)),
        ] {
            let row = checked(&row, at);
            assert!(!reader_recheck_due(&row, at + MINUTE - SECOND));
            assert!(reader_recheck_due(&row, at + MINUTE));
            assert!(!recheck_due(&row, at + HOUR - SECOND));
            assert!(recheck_due(&row, at + HOUR));
        }
    }

    #[test]
    fn a_service_out_of_reach_is_tried_hourly_and_never_for_a_reader() {
        let row = LicenseRow {
            last_checked_at: Some(days(1)),
            ..paid(ProxyStatus::Active)
        };
        assert!(!recheck_due(&row, days(1) + HOUR - SECOND));
        assert!(recheck_due(&row, days(1) + HOUR));
        assert!(!reader_recheck_due(&row, days(2)));
    }

    #[test]
    fn an_ended_key_is_asked_about_only_while_somebody_looks() {
        let row = checked(&paid(ProxyStatus::Expired), days(40));
        assert!(reader_recheck_due(&row, days(40) + MINUTE));
        assert!(!recheck_due(&row, days(41)));
        let refunded = checked(&paid(ProxyStatus::Disabled), days(40));
        assert!(!reader_recheck_due(&refunded, days(41)));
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
            renewal: PAST_DUE,
            ..paid(ProxyStatus::Active)
        };
        let next = with_key(&row, "S3P-TEST-1111".to_string(), Source::Server);
        assert_eq!(next.source, Some(Source::Server));
        assert_eq!(next.status, None);
        assert_eq!(next.renewal, Renewal::default());
        assert_eq!(next.trial_started_at, Some(t0()));
        let cleared = without_key(&row);
        assert_eq!(cleared.key, None);
        assert_eq!(cleared.renewal, Renewal::default());
        assert_eq!(cleared.trial_started_at, Some(t0()));
    }
}

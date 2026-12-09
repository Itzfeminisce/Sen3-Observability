//! The free tier runs one monitor, cron and uptime together; the oldest.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::db::DbPool;
use crate::error::AppResult;
use crate::services::license::{License, plus_enabled};

/// Monitors a free install may have.
pub const FREE_MONITORS: i64 = 1;

type Oldest = Option<(Uuid, DateTime<Utc>)>;

/// The older of two candidates (the first on a tie).
pub fn older(a: Oldest, b: Oldest) -> Oldest {
    match (a, b) {
        (Some(x), Some(y)) => Some(if y.1 < x.1 { y } else { x }),
        (x, None) => x,
        (None, y) => y,
    }
}

/// Cron plus uptime monitors in the install.
pub async fn total(pool: &DbPool) -> AppResult<i64> {
    let (cron,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM monitors")
        .fetch_one(pool)
        .await?;
    let (uptime,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM uptime_monitors")
        .fetch_one(pool)
        .await?;
    Ok(cron + uptime)
}

/// The id of the one monitor (the oldest, uptime ones only while active) that runs while
/// unlicensed; `None` when Plus is
/// on (all run) or no monitor exists.
pub async fn only_runner(license: &License, pool: &DbPool) -> AppResult<Option<Uuid>> {
    if plus_enabled(license.view().state) {
        return Ok(None);
    }
    let cron: Oldest =
        sqlx::query_as("SELECT id, created_at FROM monitors ORDER BY created_at, id LIMIT 1")
            .fetch_optional(pool)
            .await?;
    let uptime: Oldest = sqlx::query_as(
        "SELECT id, created_at FROM uptime_monitors WHERE status = 'active' ORDER BY created_at, id LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok(older(cron, uptime).map(|(id, _)| id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).unwrap()
    }

    #[test]
    fn the_oldest_wins() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert_eq!(older(Some((a, at(5))), Some((b, at(3)))).unwrap().0, b);
        assert_eq!(older(Some((a, at(3))), Some((b, at(3)))).unwrap().0, a);
        assert_eq!(older(None, Some((b, at(3)))).unwrap().0, b);
        assert_eq!(older(None, None), None);
    }
}

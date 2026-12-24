//! Taking over a key that another install holds, for when that install is
//! gone and cannot release it: the license service emails the buyer a link,
//! and the key is free once they confirm.

use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::{License, LicenseRow, LicenseView, refuse_server_key, state};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = LicenseMoveStatus))]
#[serde(rename_all = "snake_case")]
pub enum MoveStatus {
    /// A link to confirm was emailed to the address used at checkout.
    Sent,
    /// No other install holds the key: it can be activated.
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = LicenseMoveError))]
#[serde(rename_all = "snake_case")]
pub enum MoveRefusal {
    InvalidKey,
    /// Only support can move this key.
    NotMovable,
}

/// How asking the license service ended.
#[derive(Debug, Clone, PartialEq)]
pub enum MoveOutcome {
    Done(MoveStatus),
    Refused(MoveRefusal),
    /// An email went out not long ago: seconds until the next may.
    Wait(u64),
    Unreachable,
}

impl License {
    /// Asks for `key`, or the key this install has, to be moved here. Nothing
    /// changes until the buyer confirms and the key is activated.
    pub async fn request_move(
        &self,
        key: Option<&str>,
    ) -> AppResult<Result<MoveStatus, MoveRefusal>> {
        let row = self.row();
        let key = match key.map(str::trim) {
            Some(typed) if row.key.as_deref() != Some(typed) => {
                refuse_server_key(&row)?;
                if typed.is_empty() {
                    return Ok(Err(MoveRefusal::InvalidKey));
                }
                typed.to_string()
            }
            _ => held_elsewhere(&row)?,
        };
        match self.proxy.request_move(&key).await {
            MoveOutcome::Done(status) => Ok(Ok(status)),
            MoveOutcome::Refused(refusal) => Ok(Err(refusal)),
            MoveOutcome::Wait(seconds) => Err(AppError::TooManyRequests(seconds)),
            MoveOutcome::Unreachable => Err(AppError::Unavailable(
                "The confirmation email could not be sent. Try again later.".to_string(),
            )),
        }
    }

    /// Checks the key now, and takes a new seat when this install lost its
    /// own. Only an owner asks for that: the daily [`Self::check`] never does,
    /// or a server the key was moved off would take it back.
    pub async fn recheck(&self) -> AppResult<LicenseView> {
        let guard = self.writes.lock().await;
        let row = self.row();
        let Some(key) = row.key.as_deref().filter(|_| row.seat_lost()) else {
            return self.check_locked(&guard).await;
        };
        // A refusal leaves the old seat in the row, so that no later check
        // activates by itself.
        let outcome = self.proxy.activate(key, &self.instance_name).await;
        self.save(state::apply(&row, &outcome, Utc::now())).await?;
        Ok(self.view())
    }
}

fn held_elsewhere(row: &LicenseRow) -> AppResult<String> {
    match &row.key {
        Some(key) if row.in_use => Ok(key.clone()),
        Some(_) => Err(AppError::Conflict(
            "The license key is not in use on another server".to_string(),
        )),
        None => Err(AppError::Conflict(
            "This install has no license key".to_string(),
        )),
    }
}

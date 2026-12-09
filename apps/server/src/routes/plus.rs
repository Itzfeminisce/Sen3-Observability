//! The 402 a handler answers when its feature needs Sen3 Plus.

use actix_web::{HttpResponse, ResponseError};

use crate::services::license::{Feature, License};

/// `Some(402)` unless Plus is on: `if let Some(r) = plus::refuse(&license, F) { return Ok(r) }`.
pub fn refuse(license: &License, feature: Feature) -> Option<HttpResponse> {
    license.require(feature).err().map(|e| e.error_response())
}

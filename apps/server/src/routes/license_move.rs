//! Moving a Sen3 Plus key here from an install that cannot release it.

use actix_web::{HttpResponse, web};
use serde::{Deserialize, Serialize};

use super::license::require_owner;
use crate::auth::ApiActor;
use crate::error::AppResult;
use crate::services::license::License;
#[cfg(feature = "openapi")]
use crate::services::license::LicenseView;
use crate::services::license::transfer::{MoveRefusal, MoveStatus};

#[derive(Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LicenseMoveRequest {
    /// The key to move. Left out, it is the key this install already has.
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub key: Option<String>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LicenseMove {
    pub status: MoveStatus,
}

/// `422`: why the key cannot be moved.
#[derive(Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LicenseMoveRefused {
    pub error: MoveRefusal,
}

#[cfg_attr(feature = "openapi", utoipa::path(
    post,
    path = "/api/license/key/move",
    operation_id = "license.moveKey",
    tag = "License",
    request_body = LicenseMoveRequest,
    responses(
        (status = 200, description = "Whether a link was emailed or the key is free already", body = LicenseMove),
        (status = 401, description = "Unauthorized", body = crate::error::ErrorResponse),
        (status = 403, description = "Not an owner", body = crate::error::ErrorResponse),
        (status = 409, description = "The install's own key is set on the server, missing or not in use elsewhere", body = crate::error::ErrorResponse),
        (status = 422, description = "The key cannot be moved", body = LicenseMoveRefused),
        (status = 429, description = "An email for this key went out not long ago; `Retry-After` says when to try again", body = crate::error::ErrorResponse),
        (status = 503, description = "The email could not be sent", body = crate::error::ErrorResponse),
    ),
    security(("bearer_auth" = [])),
))]
/// Emails the buyer a link that frees a license key another install holds.
pub async fn move_key(
    license: web::Data<License>,
    actor: ApiActor,
    body: AppResult<web::Json<LicenseMoveRequest>>,
) -> AppResult<HttpResponse> {
    require_owner(&actor)?;
    let body = body?;
    Ok(match license.request_move(body.key.as_deref()).await? {
        Ok(status) => HttpResponse::Ok().json(LicenseMove { status }),
        Err(error) => HttpResponse::UnprocessableEntity().json(LicenseMoveRefused { error }),
    })
}

#[cfg_attr(feature = "openapi", utoipa::path(
    post,
    path = "/api/license/check",
    operation_id = "license.check",
    tag = "License",
    responses(
        (status = 200, description = "The license after the check", body = LicenseView),
        (status = 401, description = "Unauthorized", body = crate::error::ErrorResponse),
        (status = 403, description = "Not an owner", body = crate::error::ErrorResponse),
    ),
    security(("bearer_auth" = [])),
))]
/// Checks the install's license key now, activating it if it is free.
pub async fn check(license: web::Data<License>, actor: ApiActor) -> AppResult<HttpResponse> {
    require_owner(&actor)?;
    Ok(HttpResponse::Ok().json(license.recheck().await?))
}

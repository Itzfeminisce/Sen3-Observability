//! Sen3 Plus license: read by every member, changed by owners only.

use actix_web::{HttpResponse, web};
use serde::{Deserialize, Serialize};

use crate::auth::ApiActor;
use crate::error::{AppError, AppResult};
use crate::routes::license_move;
#[cfg(feature = "openapi")]
use crate::services::license::LicenseView;
use crate::services::license::{KeyRejection, License};

#[derive(Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LicenseKeyRequest {
    pub key: String,
}

/// `422`: why the license service refused the key.
#[derive(Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LicenseKeyRefused {
    pub error: LicenseKeyError,
}

#[derive(Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum LicenseKeyError {
    InvalidKey,
    KeyInUse,
}

#[derive(Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LicensePortal {
    pub url: String,
}

pub(super) fn require_owner(actor: &ApiActor) -> AppResult<()> {
    if actor.is_owner() {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Only an owner can change the license".to_string(),
        ))
    }
}

#[cfg_attr(feature = "openapi", utoipa::path(
    get,
    path = "/api/license",
    operation_id = "license.get",
    tag = "License",
    responses(
        (status = 200, description = "The install's license", body = LicenseView),
        (status = 401, description = "Unauthorized", body = crate::error::ErrorResponse),
    ),
    security(("bearer_auth" = [])),
))]
/// The install's Sen3 Plus license and which features it turns on.
pub async fn get_license(license: web::Data<License>, _actor: ApiActor) -> AppResult<HttpResponse> {
    Ok(HttpResponse::Ok().json(license.current().await))
}

#[cfg_attr(feature = "openapi", utoipa::path(
    post,
    path = "/api/license/trial",
    operation_id = "license.startTrial",
    tag = "License",
    responses(
        (status = 200, description = "The license, in trial", body = LicenseView),
        (status = 401, description = "Unauthorized", body = crate::error::ErrorResponse),
        (status = 403, description = "Not an owner", body = crate::error::ErrorResponse),
        (status = 409, description = "The trial was already used", body = crate::error::ErrorResponse),
    ),
    security(("bearer_auth" = [])),
))]
/// Starts the 30-day trial, once per install.
pub async fn start_trial(license: web::Data<License>, actor: ApiActor) -> AppResult<HttpResponse> {
    require_owner(&actor)?;
    Ok(HttpResponse::Ok().json(license.start_trial().await?))
}

#[cfg_attr(feature = "openapi", utoipa::path(
    post,
    path = "/api/license/key",
    operation_id = "license.setKey",
    tag = "License",
    request_body = LicenseKeyRequest,
    responses(
        (status = 200, description = "The license with the key activated", body = LicenseView),
        (status = 401, description = "Unauthorized", body = crate::error::ErrorResponse),
        (status = 403, description = "Not an owner", body = crate::error::ErrorResponse),
        (status = 409, description = "The key is set on the server", body = crate::error::ErrorResponse),
        (status = 422, description = "The key was refused", body = LicenseKeyRefused),
        (status = 503, description = "The license service could not be reached", body = crate::error::ErrorResponse),
    ),
    security(("bearer_auth" = [])),
))]
/// Activates a license key on this install.
pub async fn set_key(
    license: web::Data<License>,
    actor: ApiActor,
    body: AppResult<web::Json<LicenseKeyRequest>>,
) -> AppResult<HttpResponse> {
    require_owner(&actor)?;
    let body = body?;
    Ok(match license.set_key(&body.key).await? {
        Ok(view) => HttpResponse::Ok().json(view),
        Err(rejection) => HttpResponse::UnprocessableEntity().json(LicenseKeyRefused {
            error: match rejection {
                KeyRejection::InvalidKey => LicenseKeyError::InvalidKey,
                KeyRejection::KeyInUse => LicenseKeyError::KeyInUse,
            },
        }),
    })
}

#[cfg_attr(feature = "openapi", utoipa::path(
    delete,
    path = "/api/license/key",
    operation_id = "license.removeKey",
    tag = "License",
    responses(
        (status = 200, description = "The license without a key", body = LicenseView),
        (status = 401, description = "Unauthorized", body = crate::error::ErrorResponse),
        (status = 403, description = "Not an owner", body = crate::error::ErrorResponse),
        (status = 409, description = "The key is set on the server", body = crate::error::ErrorResponse),
    ),
    security(("bearer_auth" = [])),
))]
/// Removes the license key and releases this install's seat.
pub async fn remove_key(license: web::Data<License>, actor: ApiActor) -> AppResult<HttpResponse> {
    require_owner(&actor)?;
    Ok(HttpResponse::Ok().json(license.remove_key().await?))
}

#[cfg_attr(feature = "openapi", utoipa::path(
    post,
    path = "/api/license/portal",
    operation_id = "license.portal",
    tag = "License",
    responses(
        (status = 200, description = "Where to manage the subscription", body = LicensePortal),
        (status = 401, description = "Unauthorized", body = crate::error::ErrorResponse),
        (status = 403, description = "Not an owner", body = crate::error::ErrorResponse),
        (status = 409, description = "No license key", body = crate::error::ErrorResponse),
        (status = 503, description = "The license service could not be reached", body = crate::error::ErrorResponse),
    ),
    security(("bearer_auth" = [])),
))]
/// A link to the billing portal for the install's key.
pub async fn portal(license: web::Data<License>, actor: ApiActor) -> AppResult<HttpResponse> {
    require_owner(&actor)?;
    let url = license.portal_url().await?;
    Ok(HttpResponse::Ok().json(LicensePortal { url }))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/api/license")
            .route("", web::get().to(get_license))
            .route("/trial", web::post().to(start_trial))
            .route("/key", web::post().to(set_key))
            .route("/key", web::delete().to(remove_key))
            .route("/key/move", web::post().to(license_move::move_key))
            .route("/check", web::post().to(license_move::check))
            .route("/portal", web::post().to(portal)),
    );
}

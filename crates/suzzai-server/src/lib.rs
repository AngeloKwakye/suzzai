//! The suzzai HTTP server as a library, so other binaries can build on it.

mod auth;
pub mod dashboard;
mod health;
pub mod healthcheck;
pub mod inertia;
mod ingest;
mod investigate;
mod notify;
mod pages;
pub mod worker;

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{MatchedPath, Request},
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use inertia::Shell;
use serde::Serialize;
use suzzai_core::vault::Vault;
use suzzai_db::PgPool;
use tokio::sync::Semaphore;
use tower_http::{set_header::SetResponseHeaderLayer, timeout::TimeoutLayer, trace::TraceLayer};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct AppState {
    db: PgPool,
    shell: Shell,
    settings: Settings,
    /// Limits how many passwords are hashed at once, since each uses 19 MB.
    hashing: Arc<Semaphore>,
}

impl AppState {
    pub fn new(db: PgPool, shell: Shell, settings: Settings) -> Self {
        Self {
            db,
            shell,
            settings,
            hashing: Arc::new(Semaphore::new(4)),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Settings {
    /// Let anyone create an account. Otherwise only the first person can, and
    /// everyone after that needs an invitation.
    pub open_registration: bool,
    /// Send cookies over HTTPS only.
    pub secure_cookies: bool,
    /// How many events each environment may send per minute.
    pub events_per_minute: i32,
    /// Encrypts the credentials that people save.
    pub vault: Option<Vault>,
    /// Whether the workers have a mail server.
    pub sends_email: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            open_registration: false,
            secure_cookies: false,
            events_per_minute: 1000,
            vault: None,
            sends_email: false,
        }
    }
}

pub fn router(state: AppState) -> Router {
    let uses_dev_server = state.shell.uses_dev_server;
    let api = Router::new()
        .route("/health/live", get(health::live))
        .route("/health/ready", get(health::ready))
        .nest("/ingest", ingest::routes())
        .fallback(async || ApiError::not_found());

    let router = Router::new()
        .nest("/api/v1", api)
        .route(
            "/api/{*path}",
            axum::routing::any(async || ApiError::not_found()),
        )
        .merge(dashboard::assets())
        .merge(pages::routes(&state))
        .with_state(state)
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            REQUEST_TIMEOUT,
        ))
        // Logs the route pattern, because real paths can contain invitation tokens.
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &Request| {
                let route = request.extensions().get::<MatchedPath>();
                let route = route.map_or("unmatched", MatchedPath::as_str);
                tracing::info_span!("request", method = %request.method(), route)
            }),
        );

    security_headers()
        .into_iter()
        // The policy would block scripts from the Vite dev server.
        .filter(|(name, _)| !(uses_dev_server && name == header::CONTENT_SECURITY_POLICY))
        .fold(router, |r, (name, value)| {
            r.layer(SetResponseHeaderLayer::if_not_present(
                name,
                HeaderValue::from_static(value),
            ))
        })
}

fn security_headers() -> [(HeaderName, &'static str); 4] {
    [
        (
            header::CONTENT_SECURITY_POLICY,
            // vael-ui draws some icons from images inside its CSS.
            "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "same-origin"),
    ]
}

/// The error body shared by every API endpoint.
#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    message: &'static str,
}

struct ApiError {
    status: StatusCode,
    body: ErrorBody,
}

impl ApiError {
    fn internal() -> Self {
        let message = "Something went wrong on the server.";
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", message)
    }

    fn new(status: StatusCode, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            body: ErrorBody { code, message },
        }
    }

    fn not_found() -> Self {
        let message = "The requested resource does not exist.";
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    fn unauthorized() -> Self {
        let message = "The SDK key is missing, unknown or revoked.";
        Self::new(StatusCode::UNAUTHORIZED, "invalid_key", message)
    }

    fn bad_request(message: &'static str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }

    fn too_large() -> Self {
        let message = "The request body is larger than 1 MB.";
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", message)
    }

    fn too_many_requests() -> Self {
        let message = "This environment sent too many events. Try again in a minute.";
        Self::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        #[derive(Serialize)]
        struct Envelope {
            error: ErrorBody,
        }
        let mut response = (self.status, Json(Envelope { error: self.body })).into_response();
        if self.status == StatusCode::TOO_MANY_REQUESTS {
            let wait = HeaderValue::from_static("60");
            response.headers_mut().insert(header::RETRY_AFTER, wait);
        }
        response
    }
}

impl From<suzzai_db::Error> for ApiError {
    fn from(error: suzzai_db::Error) -> Self {
        tracing::error!(%error, "a request failed in the database");
        if error.is_unavailable() {
            let message = "The server can't reach its database. Try again soon.";
            Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", message)
        } else {
            Self::internal()
        }
    }
}

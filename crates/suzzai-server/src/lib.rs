//! The suzzai HTTP server as a library, so other binaries can build on it.

mod auth;
pub mod dashboard;
mod health;
pub mod healthcheck;
pub mod inertia;
mod pages;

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

#[derive(Clone, Copy, Default)]
pub struct Settings {
    /// Let anyone create an account. Otherwise only the first person can, and
    /// everyone after that needs an invitation.
    pub open_registration: bool,
    /// Send cookies over HTTPS only.
    pub secure_cookies: bool,
}

pub fn router(state: AppState) -> Router {
    let uses_dev_server = state.shell.uses_dev_server;
    let api = Router::new()
        .route("/health/live", get(health::live))
        .route("/health/ready", get(health::ready))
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
            "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'",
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
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            body: ErrorBody {
                code: "internal_error",
                message: "Something went wrong on the server.",
            },
        }
    }

    fn not_found() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            body: ErrorBody {
                code: "not_found",
                message: "The requested resource does not exist.",
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        #[derive(Serialize)]
        struct Envelope {
            error: ErrorBody,
        }
        (self.status, Json(Envelope { error: self.body })).into_response()
    }
}

//! The dashboard's pages and the actions on them.

mod account;
mod ai;
mod applications;
mod error;
mod events;
mod incidents;
mod issues;
mod members;
mod notifications;
mod organizations;

use axum::{
    Router,
    extract::{DefaultBodyLimit, State},
    middleware,
    response::Response,
    routing::{delete, get, post},
};
use serde::Serialize;
use serde_json::{Value, json};
use suzzai_db::{Membership, organizations as orgs};

pub use error::PageError;
use error::{Errors, Form};

use crate::{AppState, auth::Viewer, health, inertia::Inertia};

type PageResult = Result<Response, PageError>;

const MAX_BODY_BYTES: usize = 64 * 1024;

pub fn routes(state: &AppState) -> Router<AppState> {
    let organization = Router::new()
        .route("/", get(applications::index).post(applications::create))
        .route("/applications/{app}", get(applications::show))
        .route(
            "/applications/{app}/environments",
            post(applications::create_environment),
        )
        .route(
            "/applications/{app}/environments/{environment}/keys",
            post(applications::create_key),
        )
        .route(
            "/applications/{app}/environments/{environment}/ai",
            post(applications::set_ai_enabled),
        )
        .route(
            "/applications/{app}/keys/{key}",
            delete(applications::revoke_key),
        )
        .route("/applications/{app}/events", get(events::index))
        .route("/applications/{app}/events/{event}", get(events::show))
        .route("/applications/{app}/issues", get(issues::index))
        .route("/incidents", get(incidents::index))
        .route("/incidents/{incident}", get(incidents::show))
        .route("/incidents/{incident}/status", post(incidents::set_status))
        .route(
            "/incidents/{incident}/severity",
            post(incidents::set_severity),
        )
        .route("/incidents/{incident}/assignee", post(incidents::assign))
        .route(
            "/incidents/{incident}/investigations",
            post(incidents::investigate),
        )
        .route("/ai", get(ai::show).post(ai::save).delete(ai::remove))
        .route("/notifications", get(notifications::show))
        .route("/notifications/destinations", post(notifications::create))
        .route(
            "/notifications/destinations/{destination}",
            post(notifications::update).delete(notifications::remove),
        )
        .route(
            "/notifications/destinations/{destination}/test",
            post(notifications::test),
        )
        .route("/members", get(members::index))
        .route(
            "/members/{user}",
            post(members::set_role).delete(members::remove),
        )
        .route("/invitations", post(members::invite))
        .route("/invitations/{id}", delete(members::revoke_invitation));

    Router::new()
        .route("/", get(organizations::home))
        .route("/status", get(status))
        .route(
            "/register",
            get(account::register_page).post(account::register),
        )
        .route("/login", get(account::login_page).post(account::login))
        .route("/logout", post(account::logout))
        .route("/account", get(account::show))
        .route("/account/password", post(account::change_password))
        .route(
            "/invitations/{token}",
            get(members::invitation_page).post(members::accept_invitation),
        )
        .route(
            "/organizations/new",
            get(organizations::new_page).post(organizations::create),
        )
        .nest("/orgs/{org}", organization)
        .fallback(async || PageError::NotFound)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn_with_state(state.clone(), error::guard))
}

async fn status(State(state): State<AppState>, inertia: Inertia) -> Response {
    let health = health::check(&state.db).await;
    inertia.render(
        "Status",
        json!({ "health": health, "version": env!("CARGO_PKG_VERSION") }),
    )
}

/// Renders a page for a signed-in user, with the data its navigation needs.
async fn render(
    state: &AppState,
    inertia: Inertia,
    viewer: &Viewer,
    org: Option<&Membership>,
    component: &str,
    props: impl Serialize,
) -> PageResult {
    let Ok(Value::Object(mut props)) = serde_json::to_value(props) else {
        tracing::error!(component, "page props are not an object");
        return Err(PageError::Internal);
    };
    let organizations = orgs::list(&state.db, viewer.user.id).await?;
    props.insert("user".into(), json!(viewer.user));
    props.insert("organizations".into(), json!(organizations));
    props.insert("organization".into(), json!(org));
    Ok(inertia.render(component, props))
}

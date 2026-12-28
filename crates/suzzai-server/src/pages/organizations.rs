use axum::{
    extract::State,
    response::{IntoResponse, Redirect},
};
use serde::Deserialize;
use serde_json::json;
use suzzai_core::input;
use suzzai_db::{organizations, users};

use super::{Form, PageError, PageResult, render};
use crate::{AppState, auth::Viewer, inertia::Inertia};

/// Sends people to the page they most likely want.
pub async fn home(State(state): State<AppState>, viewer: Option<Viewer>) -> PageResult {
    let next = match viewer {
        Some(viewer) => {
            let organizations = organizations::list(&state.db, viewer.user.id).await?;
            organizations.first().map_or_else(
                || "/organizations/new".to_owned(),
                |org| format!("/orgs/{}", org.slug),
            )
        }
        None if users::any_exist(&state.db).await? => "/login".to_owned(),
        None => "/register".to_owned(),
    };
    Ok(Redirect::to(&next).into_response())
}

pub async fn new_page(
    State(state): State<AppState>,
    viewer: Viewer,
    inertia: Inertia,
) -> PageResult {
    render(&state, inertia, &viewer, None, "NewOrganization", json!({})).await
}

#[derive(Deserialize)]
pub struct OrganizationForm {
    name: String,
}

pub async fn create(
    State(state): State<AppState>,
    viewer: Viewer,
    Form(form): Form<OrganizationForm>,
) -> PageResult {
    let name = input::name(&form.name).map_err(|message| PageError::field("name", message))?;
    let slug = organizations::create(&state.db, viewer.user.id, &name).await?;
    Ok(Redirect::to(&format!("/orgs/{slug}")).into_response())
}

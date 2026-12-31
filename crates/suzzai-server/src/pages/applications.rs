use axum::{
    extract::{Path, State},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::json;
use suzzai_core::input;
use suzzai_db::{
    Error,
    applications::{self, Framework},
};
use uuid::Uuid;

use super::{Form, PageError, PageResult, render};
use crate::{
    AppState,
    auth::{InOrg, ManagesOrg},
    inertia::Inertia,
};

pub async fn index(
    State(state): State<AppState>,
    InOrg { viewer, org }: InOrg,
    inertia: Inertia,
) -> PageResult {
    let applications = applications::list(&state.db, &org).await?;
    let props = json!({ "applications": applications });
    render(&state, inertia, &viewer, Some(&org), "Applications", props).await
}

#[derive(Deserialize)]
pub struct ApplicationForm {
    name: String,
    framework: Framework,
}

pub async fn create(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Form(form): Form<ApplicationForm>,
) -> PageResult {
    let name = checked_name(&form.name)?;
    let id = applications::create(&state.db, &org, &name, form.framework)
        .await
        .map_err(|error| name_taken(error, "An application already has this name."))?;
    Ok(to_application(&org.slug, id))
}

pub async fn show(
    State(state): State<AppState>,
    in_org: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
    inertia: Inertia,
) -> PageResult {
    render_application(&state, in_org, id, inertia).await
}

async fn render_application(
    state: &AppState,
    InOrg { viewer, org }: InOrg,
    id: Uuid,
    inertia: Inertia,
) -> PageResult {
    let (application, environments) = applications::find(&state.db, &org, id).await?;
    let props = json!({ "application": application, "environments": environments });
    render(state, inertia, &viewer, Some(&org), "Application", props).await
}

#[derive(Deserialize)]
pub struct NameForm {
    name: String,
}

pub async fn create_environment(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, id)): Path<(String, Uuid)>,
    Form(form): Form<NameForm>,
) -> PageResult {
    let name = checked_name(&form.name)?;
    applications::create_environment(&state.db, &org, id, &name)
        .await
        .map_err(|error| name_taken(error, "An environment already has this name."))?;
    Ok(to_application(&org.slug, id))
}

#[derive(Deserialize)]
pub struct AiForm {
    enabled: bool,
}

pub async fn set_ai_enabled(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, id, environment)): Path<(String, Uuid, Uuid)>,
    Form(form): Form<AiForm>,
) -> PageResult {
    applications::set_ai_enabled(&state.db, &org, id, environment, form.enabled).await?;
    Ok(to_application(&org.slug, id))
}

/// Responds with the page itself instead of redirecting, because this is the
/// only moment the new key exists in plain text.
pub async fn create_key(
    State(state): State<AppState>,
    ManagesOrg(in_org): ManagesOrg,
    Path((_, id, environment)): Path<(String, Uuid, Uuid)>,
    inertia: Inertia,
    Form(form): Form<NameForm>,
) -> PageResult {
    let name = checked_name(&form.name)?;
    let org = &in_org.org;
    let key = applications::create_key(&state.db, org, id, environment, &name).await?;
    let inertia = inertia
        .at(application_path(&org.slug, id))
        .flash("apiKey", key.reveal());
    render_application(&state, in_org, id, inertia).await
}

pub async fn revoke_key(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, id, key)): Path<(String, Uuid, Uuid)>,
) -> PageResult {
    applications::revoke_key(&state.db, &org, key).await?;
    Ok(to_application(&org.slug, id))
}

fn checked_name(name: &str) -> Result<String, PageError> {
    input::name(name).map_err(|message| PageError::field("name", message))
}

fn name_taken(error: Error, message: &'static str) -> PageError {
    match error {
        Error::Duplicate => PageError::field("name", message),
        error => error.into(),
    }
}

fn application_path(slug: &str, id: Uuid) -> String {
    format!("/orgs/{slug}/applications/{id}")
}

fn to_application(slug: &str, id: Uuid) -> Response {
    Redirect::to(&application_path(slug, id)).into_response()
}

//! The settings for notifications.

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::json;
use suzzai_core::{incident::Severity, input};
use suzzai_db::{
    Error, Membership, applications,
    notifications::{self, Change, Channel},
};
use uuid::Uuid;

use super::{Errors, Form, PageError, PageResult, render};
use crate::{
    AppState,
    auth::{InOrg, ManagesOrg},
    inertia::Inertia,
};

pub async fn show(
    State(state): State<AppState>,
    ManagesOrg(InOrg { viewer, org }): ManagesOrg,
    inertia: Inertia,
) -> PageResult {
    let props = json!({
        "destinations": notifications::destinations(&state.db, &org).await?,
        "latest": notifications::latest(&state.db, &org).await?,
        "applications": applications::list(&state.db, &org).await?,
        "environments": notifications::environments(&state.db, &org).await?,
        "canUseSlack": state.settings.vault.is_some(),
        "canUseEmail": state.settings.sends_email,
    });
    render(&state, inertia, &viewer, Some(&org), "Notifications", props).await
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChannelName {
    Slack,
    Email,
}

#[derive(Deserialize)]
pub struct DestinationForm {
    name: String,
    channel: ChannelName,
    email: String,
    /// Empty to keep the saved one.
    webhook: String,
    application_id: Option<Uuid>,
    environment: Option<String>,
    min_severity: Severity,
    on_opened: bool,
    on_investigated: bool,
}

pub async fn create(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Form(form): Form<DestinationForm>,
) -> PageResult {
    save(&state, &org, None, form).await
}

pub async fn update(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, id)): Path<(String, Uuid)>,
    Form(form): Form<DestinationForm>,
) -> PageResult {
    save(&state, &org, Some(id), form).await
}

async fn save(
    state: &AppState,
    org: &Membership,
    id: Option<Uuid>,
    form: DestinationForm,
) -> PageResult {
    let mut errors = Errors::default();
    let name = errors.check("name", input::name(&form.name));
    let environment = form.environment.as_deref();
    let environment = environment.map(|name| errors.check("environment", input::name(name)));
    let mut email = String::new();
    let mut webhook = None;
    match form.channel {
        ChannelName::Email => email = errors.check("email", input::email(&form.email)),
        ChannelName::Slack if id.is_some() && form.webhook.trim().is_empty() => {}
        ChannelName::Slack => {
            webhook = Some(errors.check("webhook", input::slack_webhook(&form.webhook)));
        }
    }
    errors.finish()?;

    let channel = match form.channel {
        ChannelName::Email => Channel::Email(&email),
        ChannelName::Slack => Channel::Slack(match webhook {
            None => None,
            Some(webhook) => {
                let message = "This server can't store webhooks. Set SUZZAI_ENCRYPTION_KEY first.";
                let vault = state.settings.vault;
                let vault = vault.ok_or_else(|| PageError::field("webhook", message))?;
                let sealed = vault.seal(org.organization_id(), &webhook);
                Some(sealed.ok_or(PageError::Internal)?)
            }
        }),
    };
    let change = Change {
        name: &name,
        channel,
        application_id: form.application_id,
        environment: environment.as_deref(),
        min_severity: form.min_severity,
        on_opened: form.on_opened,
        on_investigated: form.on_investigated,
    };
    match notifications::save(&state.db, org, id, change).await {
        Err(Error::Duplicate) => Err(PageError::field("name", "This name is already used.")),
        Err(Error::Conflict) => Err(PageError::field(
            "form",
            "Your organization has reached the limit of 20 destinations.",
        )),
        result => {
            result?;
            Ok(to_settings(&org.slug))
        }
    }
}

pub async fn remove(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, id)): Path<(String, Uuid)>,
) -> PageResult {
    notifications::remove(&state.db, &org, id).await?;
    Ok(to_settings(&org.slug))
}

pub async fn test(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, id)): Path<(String, Uuid)>,
) -> PageResult {
    notifications::test(&state.db, &org, id).await?;
    Ok(to_settings(&org.slug))
}

fn to_settings(slug: &str) -> Response {
    Redirect::to(&format!("/orgs/{slug}/notifications")).into_response()
}

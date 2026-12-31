//! The settings for AI investigation.

use axum::{
    extract::State,
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::json;
use suzzai_core::input;
use suzzai_db::{
    Error,
    ai::{self, Change, NewKey},
};
use suzzai_providers::ai::Provider;

use super::{Errors, Form, PageError, PageResult, render};
use crate::{
    AppState,
    auth::{InOrg, ManagesOrg},
    inertia::Inertia,
};

const KEY_HINT_LEN: usize = 4;
/// Shorter keys would give away too much of themselves.
const KEY_HINT_FROM: usize = 16;

pub async fn show(
    State(state): State<AppState>,
    ManagesOrg(InOrg { viewer, org }): ManagesOrg,
    inertia: Inertia,
) -> PageResult {
    let props = json!({
        "settings": ai::find(&state.db, &org).await?,
        "usage": ai::usage(&state.db, &org).await?,
        "canStoreKeys": state.settings.vault.is_some(),
    });
    render(&state, inertia, &viewer, Some(&org), "Ai", props).await
}

#[derive(Deserialize)]
pub struct SettingsForm {
    provider: Provider,
    model: String,
    base_url: String,
    /// Empty to keep the saved one.
    api_key: String,
    automatic: bool,
    daily_limit: Option<i32>,
}

pub async fn save(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Form(form): Form<SettingsForm>,
) -> PageResult {
    let mut errors = Errors::default();
    let model = errors.check("model", input::word(&form.model));
    let base_url = (form.provider == Provider::OpenAiCompatible)
        .then(|| errors.check("base_url", input::base_url(&form.base_url)));
    let api_key = match form.api_key.trim() {
        "" => None,
        key => Some(errors.check("api_key", input::word(key))),
    };
    let daily_limit = form.daily_limit.filter(|limit| (1..=1000).contains(limit));
    let daily_limit = daily_limit.ok_or("Enter a number from 1 to 1000.");
    let daily_limit = errors.check("daily_limit", daily_limit);
    errors.finish()?;

    let key = match (api_key, state.settings.vault) {
        (None, _) => None,
        (Some(_), None) => {
            let message = "This server can't store keys. Set SUZZAI_ENCRYPTION_KEY first.";
            return Err(PageError::field("api_key", message));
        }
        (Some(key), Some(vault)) => Some(NewKey {
            encrypted: vault
                .seal(org.organization_id(), &key)
                .ok_or(PageError::Internal)?,
            hint: hint(&key),
        }),
    };
    let change = Change {
        provider: form.provider.as_str(),
        model: &model,
        base_url: base_url.as_deref(),
        key,
        automatic: form.automatic,
        daily_limit,
    };
    match ai::save(&state.db, &org, change).await {
        Err(Error::Conflict) => Err(PageError::field("api_key", "Enter an API key.")),
        result => {
            result?;
            Ok(to_settings(&org.slug))
        }
    }
}

pub async fn remove(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
) -> PageResult {
    ai::remove(&state.db, &org).await?;
    Ok(to_settings(&org.slug))
}

fn hint(key: &str) -> String {
    let length = key.chars().count();
    if length < KEY_HINT_FROM {
        return String::new();
    }
    key.chars().skip(length - KEY_HINT_LEN).collect()
}

fn to_settings(slug: &str) -> Response {
    Redirect::to(&format!("/orgs/{slug}/ai")).into_response()
}

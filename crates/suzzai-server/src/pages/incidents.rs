use axum::{
    extract::{Path, Query, State},
    response::{IntoResponse, Redirect, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use suzzai_core::{
    incident::{Severity, Status},
    input,
};
use suzzai_db::{
    Error, ai, events, incidents,
    investigations::{self, Start},
    organizations,
};
use uuid::Uuid;

use super::{Form, PageError, PageResult, render};
use crate::{AppState, auth::InOrg, inertia::Inertia};

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Shown {
    #[default]
    Unresolved,
    Resolved,
    Ignored,
    All,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Search {
    status: Shown,
    severity: Option<Severity>,
    q: String,
    mine: bool,
    #[serde(skip_serializing)]
    before: Option<Uuid>,
}

pub async fn index(
    State(state): State<AppState>,
    InOrg { viewer, org }: InOrg,
    Query(search): Query<Search>,
    inertia: Inertia,
) -> PageResult {
    // PostgreSQL can't search for NUL characters.
    let text = search.q.replace('\0', "");
    let filter = incidents::Filter {
        statuses: match search.status {
            Shown::Unresolved => &[Status::Open, Status::Investigating, Status::Acknowledged],
            Shown::Resolved => &[Status::Resolved],
            Shown::Ignored => &[Status::Ignored],
            Shown::All => &[],
        },
        severity: search.severity,
        search: text.trim(),
        mine: search.mine,
        before: search.before,
    };
    let (incidents, more) = incidents::list(&state.db, &org, &filter).await?;
    let props = json!({
        "incidents": incidents,
        "more": more,
        "isFirstPage": search.before.is_none(),
        "search": search,
    });
    render(&state, inertia, &viewer, Some(&org), "Incidents", props).await
}

pub async fn show(
    State(state): State<AppState>,
    InOrg { viewer, org }: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
    inertia: Inertia,
) -> PageResult {
    let incident = incidents::find(&state.db, &org, id).await?;
    let latest = events::latest(&state.db, &org, incident.issue_id).await?;
    let props = json!({
        "issueId": incident.issue_id,
        "nextStatuses": incident.status.next(),
        "incident": incident,
        // Missing once every event is past its retention period.
        "latestEvent": latest,
        "investigations": investigations::list(&state.db, &org, id).await?,
        "hasAi": ai::find(&state.db, &org).await?.is_some(),
        "activity": incidents::activity(&state.db, &org, id).await?,
        "members": organizations::members(&state.db, &org).await?,
    });
    render(&state, inertia, &viewer, Some(&org), "Incident", props).await
}

#[derive(Deserialize)]
pub struct StatusForm {
    status: Status,
    #[serde(default)]
    note: String,
}

pub async fn set_status(
    State(state): State<AppState>,
    InOrg { org, .. }: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
    Form(form): Form<StatusForm>,
) -> PageResult {
    let note = input::note(&form.note).map_err(|message| PageError::field("note", message))?;
    match incidents::set_status(&state.db, &org, id, form.status, note).await {
        Err(Error::Conflict) => Err(PageError::field(
            "form",
            "This change is no longer possible. The incident was changed, or a newer one is open for the same issue.",
        )),
        result => {
            result?;
            Ok(to_incident(&org.slug, id))
        }
    }
}

#[derive(Deserialize)]
pub struct SeverityForm {
    severity: Severity,
}

pub async fn set_severity(
    State(state): State<AppState>,
    InOrg { org, .. }: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
    Form(form): Form<SeverityForm>,
) -> PageResult {
    incidents::set_severity(&state.db, &org, id, form.severity).await?;
    Ok(to_incident(&org.slug, id))
}

#[derive(Deserialize)]
pub struct AssignForm {
    assignee_id: Option<Uuid>,
}

pub async fn assign(
    State(state): State<AppState>,
    InOrg { org, .. }: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
    Form(form): Form<AssignForm>,
) -> PageResult {
    incidents::assign(&state.db, &org, id, form.assignee_id).await?;
    Ok(to_incident(&org.slug, id))
}

/// Asks AI to investigate the incident. Any member may do so, up to the
/// organization's daily limit.
pub async fn investigate(
    State(state): State<AppState>,
    InOrg { org, .. }: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
) -> PageResult {
    let problem = match investigations::request(&state.db, &org, id).await? {
        Start::Started | Start::AlreadyRunning => return Ok(to_incident(&org.slug, id)),
        Start::NotConfigured => "Your organization has not set up an AI provider yet.",
        Start::TurnedOff => "AI investigation is turned off for this environment.",
        Start::LimitReached => {
            "Your organization reached its limit of investigations for 24 hours."
        }
    };
    Err(PageError::field("investigation", problem))
}

fn to_incident(slug: &str, id: Uuid) -> Response {
    Redirect::to(&format!("/orgs/{slug}/incidents/{id}")).into_response()
}

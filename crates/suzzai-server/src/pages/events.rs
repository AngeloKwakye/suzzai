use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::json;
use suzzai_db::{applications, events};
use uuid::Uuid;

use super::{PageResult, render};
use crate::{AppState, auth::InOrg, inertia::Inertia};

#[derive(Deserialize)]
pub struct Position {
    before: Option<Uuid>,
    issue: Option<Uuid>,
}

pub async fn index(
    State(state): State<AppState>,
    InOrg { viewer, org }: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
    Query(Position { before, issue }): Query<Position>,
    inertia: Inertia,
) -> PageResult {
    let (application, _) = applications::find(&state.db, &org, id).await?;
    let (events, more) = events::list(&state.db, &org, id, issue, before).await?;
    let props = json!({
        "application": application,
        "events": events,
        "issueId": issue,
        "more": more,
        "isFirstPage": before.is_none(),
    });
    render(&state, inertia, &viewer, Some(&org), "Events", props).await
}

pub async fn show(
    State(state): State<AppState>,
    InOrg { viewer, org }: InOrg,
    Path((_, id, event)): Path<(String, Uuid, Uuid)>,
    inertia: Inertia,
) -> PageResult {
    let (application, _) = applications::find(&state.db, &org, id).await?;
    let event = events::find(&state.db, &org, id, event).await?;
    let props = json!({ "application": application, "event": event });
    render(&state, inertia, &viewer, Some(&org), "Event", props).await
}

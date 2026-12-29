use axum::extract::{Path, State};
use serde_json::json;
use suzzai_db::{applications, issues};
use uuid::Uuid;

use super::{PageResult, render};
use crate::{AppState, auth::InOrg, inertia::Inertia};

pub async fn index(
    State(state): State<AppState>,
    InOrg { viewer, org }: InOrg,
    Path((_, id)): Path<(String, Uuid)>,
    inertia: Inertia,
) -> PageResult {
    let (application, _) = applications::find(&state.db, &org, id).await?;
    let issues = issues::list(&state.db, &org, id).await?;
    let props = json!({ "application": application, "issues": issues });
    render(&state, inertia, &viewer, Some(&org), "Issues", props).await
}

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::json;
use suzzai_core::{Role, input, secret};
use suzzai_db::{Error, invitations, organizations};
use uuid::Uuid;

use super::{Form, PageError, PageResult, render};
use crate::{
    AppState,
    auth::{InOrg, ManagesOrg, Viewer},
    inertia::Inertia,
};

pub async fn index(State(state): State<AppState>, in_org: InOrg, inertia: Inertia) -> PageResult {
    render_members(&state, in_org, inertia).await
}

async fn render_members(
    state: &AppState,
    InOrg { viewer, org }: InOrg,
    inertia: Inertia,
) -> PageResult {
    let members = organizations::members(&state.db, &org).await?;
    let invitations = if org.role.can_manage() {
        invitations::list(&state.db, &org).await?
    } else {
        Vec::new()
    };
    let props = json!({ "members": members, "invitations": invitations });
    render(state, inertia, &viewer, Some(&org), "Members", props).await
}

#[derive(Deserialize)]
pub struct InviteForm {
    email: String,
    role: Role,
}

/// Responds with the page itself, because the link can't be shown again.
pub async fn invite(
    State(state): State<AppState>,
    ManagesOrg(in_org): ManagesOrg,
    inertia: Inertia,
    Form(form): Form<InviteForm>,
) -> PageResult {
    let email = input::email(&form.email).map_err(|message| PageError::field("email", message))?;
    let token = match invitations::create(&state.db, &in_org.org, &email, form.role).await {
        Err(Error::Duplicate) => {
            return Err(PageError::field(
                "email",
                "This person is already a member.",
            ));
        }
        result => result?,
    };
    let inertia = inertia
        .at(members_path(&in_org.org.slug))
        .flash("invitationPath", format!("/invitations/{}", token.reveal()));
    render_members(&state, in_org, inertia).await
}

pub async fn revoke_invitation(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, id)): Path<(String, Uuid)>,
) -> PageResult {
    invitations::revoke(&state.db, &org, id).await?;
    Ok(to_members(&org.slug))
}

#[derive(Deserialize)]
pub struct RoleForm {
    role: Role,
}

pub async fn set_role(
    State(state): State<AppState>,
    ManagesOrg(InOrg { org, .. }): ManagesOrg,
    Path((_, user_id)): Path<(String, Uuid)>,
    Form(form): Form<RoleForm>,
) -> PageResult {
    organizations::set_role(&state.db, &org, user_id, form.role)
        .await
        .map_err(last_owner)?;
    Ok(to_members(&org.slug))
}

/// Open to every member, because anyone may leave. The database layer checks
/// who may remove someone else.
pub async fn remove(
    State(state): State<AppState>,
    InOrg { viewer, org }: InOrg,
    Path((_, user_id)): Path<(String, Uuid)>,
) -> PageResult {
    organizations::remove_member(&state.db, &org, user_id)
        .await
        .map_err(last_owner)?;
    if user_id == viewer.user.id {
        return Ok(Redirect::to("/").into_response());
    }
    Ok(to_members(&org.slug))
}

pub async fn invitation_page(
    State(state): State<AppState>,
    viewer: Option<Viewer>,
    Path(token): Path<String>,
    inertia: Inertia,
) -> PageResult {
    let offer = match invitations::find(&state.db, &secret::hash(&token)).await {
        Ok(offer) => Some(offer),
        Err(Error::NotFound) => None,
        Err(error) => return Err(error.into()),
    };
    let props = json!({
        "offer": offer,
        "invite": token,
        "signedInAs": viewer.map(|viewer| viewer.user.email),
    });
    Ok(inertia.render("Invitation", props))
}

pub async fn accept_invitation(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(token): Path<String>,
) -> PageResult {
    let token = secret::hash(&token);
    let offer = invitations::find(&state.db, &token).await?;
    match invitations::accept(&state.db, &token, &viewer.user).await {
        Err(Error::Forbidden) => Err(PageError::field(
            "form",
            "This invitation is for a different email address.",
        )),
        // Already a member, so there is nothing left to accept.
        Err(Error::Duplicate) | Ok(()) => {
            Ok(Redirect::to(&format!("/orgs/{}", offer.slug)).into_response())
        }
        Err(error) => Err(error.into()),
    }
}

fn last_owner(error: Error) -> PageError {
    match error {
        Error::LastOwner => PageError::field(
            "form",
            "An organization needs at least one owner. Make someone else an owner first.",
        ),
        error => error.into(),
    }
}

fn members_path(slug: &str) -> String {
    format!("/orgs/{slug}/members")
}

fn to_members(slug: &str) -> Response {
    Redirect::to(&members_path(slug)).into_response()
}

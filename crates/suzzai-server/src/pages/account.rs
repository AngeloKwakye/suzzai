use axum::{
    extract::{Query, State},
    response::{IntoResponse, Redirect},
};
use serde::Deserialize;
use serde_json::json;
use suzzai_core::{input, secret};
use suzzai_db::{
    Error, invitations,
    invitations::Offer,
    users::{self, Admission, NewUser},
};

use super::{Errors, Form, PageError, PageResult, render};
use crate::{
    AppState,
    auth::{self, Login, Peer, Viewer},
    inertia::Inertia,
};

const TOO_MANY_ATTEMPTS: &str = "Too many attempts. Try again in 15 minutes.";

#[derive(Deserialize)]
pub struct InviteQuery {
    invite: Option<String>,
}

impl InviteQuery {
    async fn offer(&self, state: &AppState) -> Result<Option<Offer>, PageError> {
        let Some(token) = &self.invite else {
            return Ok(None);
        };
        match invitations::find(&state.db, &secret::hash(token)).await {
            Ok(offer) => Ok(Some(offer)),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}

pub async fn register_page(
    State(state): State<AppState>,
    viewer: Option<Viewer>,
    Query(query): Query<InviteQuery>,
    inertia: Inertia,
) -> PageResult {
    if viewer.is_some() {
        return Ok(Redirect::to("/").into_response());
    }
    let offer = query.offer(&state).await?;
    let open =
        offer.is_some() || state.settings.open_registration || !users::any_exist(&state.db).await?;
    let invite = offer.is_some().then_some(query.invite);
    Ok(inertia.render(
        "Register",
        json!({ "open": open, "offer": offer, "invite": invite }),
    ))
}

#[derive(Deserialize)]
pub struct RegisterForm {
    name: String,
    email: String,
    password: String,
    invite: Option<String>,
}

pub async fn register(State(state): State<AppState>, Form(form): Form<RegisterForm>) -> PageResult {
    let query = InviteQuery {
        invite: form.invite,
    };
    let offer = query.offer(&state).await?;
    if query.invite.is_some() && offer.is_none() {
        return Err(PageError::field(
            "form",
            "This invitation has expired or was already used.",
        ));
    }
    let token = query.invite.map(|token| secret::hash(&token));
    let admission = match &token {
        Some(token) => Admission::Invited(token),
        None if state.settings.open_registration => Admission::Open,
        None if users::any_exist(&state.db).await? => return Err(PageError::Forbidden),
        None => Admission::FirstUser,
    };

    let mut errors = Errors::default();
    let name = errors.check("name", input::name(&form.name));
    // The invitation decides the address, whatever the form says.
    let email = offer.as_ref().map_or(&form.email, |offer| &offer.email);
    let email = errors.check("email", input::email(email));
    errors.check("password", input::new_password(&form.password));
    errors.finish()?;

    let new = NewUser {
        name: &name,
        email: &email,
        password_hash: &auth::hash_password(&state, form.password).await?,
    };
    let user = match users::register(&state.db, new, admission).await {
        Err(Error::Duplicate) => {
            let message = "This email already has an account. Log in instead.";
            return Err(PageError::field("email", message));
        }
        result => result?,
    };
    let cookies = auth::sign_in(&state, user.id).await?;
    let next = offer.map_or_else(
        || "/organizations/new".to_owned(),
        |offer| format!("/orgs/{}", offer.slug),
    );
    Ok((cookies, Redirect::to(&next)).into_response())
}

pub async fn login_page(
    State(state): State<AppState>,
    viewer: Option<Viewer>,
    Query(query): Query<InviteQuery>,
    inertia: Inertia,
) -> PageResult {
    if viewer.is_some() {
        return Ok(Redirect::to("/").into_response());
    }
    let offer = query.offer(&state).await?;
    let invite = offer.is_some().then_some(query.invite);
    Ok(inertia.render(
        "Login",
        json!({
            "offer": offer,
            "invite": invite,
            "canRegister": state.settings.open_registration,
        }),
    ))
}

#[derive(Deserialize)]
pub struct LoginForm {
    email: String,
    password: String,
    invite: Option<String>,
}

pub async fn login(
    State(state): State<AppState>,
    peer: Peer,
    Form(form): Form<LoginForm>,
) -> PageResult {
    let email = input::email(&form.email).map_err(|message| PageError::field("email", message))?;
    match auth::check_login(&state, &email, form.password, &peer).await? {
        Login::Accepted(user_id) => {
            let cookies = auth::sign_in(&state, user_id).await?;
            let next = match form.invite {
                Some(token) if token.bytes().all(|b| b.is_ascii_alphanumeric()) => {
                    format!("/invitations/{token}")
                }
                _ => "/".to_owned(),
            };
            Ok((cookies, Redirect::to(&next)).into_response())
        }
        Login::Rejected => Err(PageError::field("form", "Wrong email or password.")),
        Login::TooManyAttempts => Err(PageError::field("form", TOO_MANY_ATTEMPTS)),
    }
}

pub async fn logout(State(state): State<AppState>, viewer: Viewer) -> PageResult {
    let cookies = auth::sign_out(&state, &viewer).await?;
    Ok((cookies, Redirect::to("/login")).into_response())
}

pub async fn show(State(state): State<AppState>, viewer: Viewer, inertia: Inertia) -> PageResult {
    render(&state, inertia, &viewer, None, "Account", json!({})).await
}

#[derive(Deserialize)]
pub struct PasswordForm {
    current: String,
    password: String,
}

pub async fn change_password(
    State(state): State<AppState>,
    viewer: Viewer,
    peer: Peer,
    Form(form): Form<PasswordForm>,
) -> PageResult {
    input::new_password(&form.password).map_err(|message| PageError::field("password", message))?;
    match auth::check_login(&state, &viewer.user.email, form.current, &peer).await? {
        Login::Accepted(_) => {}
        Login::Rejected => return Err(PageError::field("current", "This password is wrong.")),
        Login::TooManyAttempts => return Err(PageError::field("current", TOO_MANY_ATTEMPTS)),
    }
    let hash = auth::hash_password(&state, form.password).await?;
    users::set_password(&state.db, viewer.user.id, &hash, Some(&viewer.session)).await?;
    Ok(Redirect::to("/account").into_response())
}

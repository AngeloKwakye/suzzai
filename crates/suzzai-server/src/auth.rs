//! Sessions, password checks and login limits.

use std::{net::SocketAddr, sync::OnceLock, time::Duration};

use axum::{
    extract::{ConnectInfo, FromRequestParts, OptionalFromRequestParts, RawPathParams},
    http::request::Parts,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use suzzai_core::{
    password,
    secret::{self, TokenHash},
};
use suzzai_db::{Membership, organizations, rate_limits, sessions, users, users::User};

use crate::{AppState, pages::PageError};

const LOGIN_ATTEMPTS: i32 = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

/// The signed-in user. Extracting it sends everyone else to the login page.
pub struct Viewer {
    pub user: User,
    pub session: TokenHash,
}

impl OptionalFromRequestParts<AppState> for Viewer {
    type Rejection = PageError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Option<Self>, PageError> {
        let jar = CookieJar::from_headers(&parts.headers);
        let Some(cookie) = jar.get(cookie_name(state)) else {
            return Ok(None);
        };
        let session = secret::hash(cookie.value());
        let user = sessions::find_user(&state.db, &session).await?;
        Ok(user.map(|user| Self { user, session }))
    }
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = PageError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, PageError> {
        <Self as OptionalFromRequestParts<AppState>>::from_request_parts(parts, state)
            .await?
            .ok_or(PageError::LoginRequired)
    }
}

/// The signed-in user in the organization named by the `{org}` part of the
/// path. Extracting it responds with "not found" to anyone who isn't a member.
pub struct InOrg {
    pub viewer: Viewer,
    pub org: Membership,
}

impl FromRequestParts<AppState> for InOrg {
    type Rejection = PageError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, PageError> {
        let viewer =
            <Viewer as FromRequestParts<AppState>>::from_request_parts(parts, state).await?;
        let params = RawPathParams::from_request_parts(parts, state)
            .await
            .map_err(|_| PageError::NotFound)?;
        let slug = params
            .iter()
            .find(|(name, _)| *name == "org")
            .map(|(_, slug)| slug)
            .ok_or(PageError::NotFound)?;
        let org = organizations::membership(&state.db, viewer.user.id, slug).await?;
        Ok(Self { viewer, org })
    }
}

/// Like [`InOrg`], for people who may change the organization.
pub struct ManagesOrg(pub InOrg);

impl FromRequestParts<AppState> for ManagesOrg {
    type Rejection = PageError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, PageError> {
        let in_org = InOrg::from_request_parts(parts, state).await?;
        if in_org.org.role.can_manage() {
            Ok(Self(in_org))
        } else {
            Err(PageError::Forbidden)
        }
    }
}

/// The address of the connecting client, which is the proxy if there is one.
pub struct Peer(String);

impl FromRequestParts<AppState> for Peer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        let address = parts.extensions.get::<ConnectInfo<SocketAddr>>();
        Ok(Self(address.map_or_else(
            || "unknown".to_owned(),
            |ConnectInfo(address)| address.ip().to_string(),
        )))
    }
}

/// Browsers only accept `__Host-` cookies over HTTPS and from this exact host.
fn cookie_name(state: &AppState) -> &'static str {
    if state.settings.secure_cookies {
        "__Host-suzzai_session"
    } else {
        "suzzai_session"
    }
}

fn session_cookie(state: &AppState, value: String) -> Cookie<'static> {
    Cookie::build((cookie_name(state), value))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(state.settings.secure_cookies)
        .build()
}

pub async fn sign_in(state: &AppState, user_id: uuid::Uuid) -> Result<CookieJar, PageError> {
    let token = sessions::create(&state.db, user_id).await?;
    let mut cookie = session_cookie(state, token.reveal().to_owned());
    // The server decides when the session really ends.
    cookie.make_permanent();
    Ok(CookieJar::new().add(cookie))
}

pub async fn sign_out(state: &AppState, viewer: &Viewer) -> Result<CookieJar, PageError> {
    sessions::delete(&state.db, &viewer.session).await?;
    let mut cookie = session_cookie(state, String::new());
    cookie.make_removal();
    Ok(CookieJar::new().add(cookie))
}

pub async fn hash_password(state: &AppState, password: String) -> Result<String, PageError> {
    blocking(state, move || password::hash(&password))
        .await?
        .map_err(|error| {
            tracing::error!(%error, "could not hash a password");
            PageError::Internal
        })
}

pub enum Login {
    Accepted(uuid::Uuid),
    Rejected,
    TooManyAttempts,
}

pub async fn check_login(
    state: &AppState,
    email: &str,
    password: String,
    Peer(peer): &Peer,
) -> Result<Login, PageError> {
    let key = format!("login:{email}:{peer}");
    if !rate_limits::hit(&state.db, &key, 1, LOGIN_ATTEMPTS, LOGIN_WINDOW).await? {
        return Ok(Login::TooManyAttempts);
    }
    let credentials = users::credentials(&state.db, email).await?;
    let (id, hash) = credentials.map_or((None, None), |c| (Some(c.id), Some(c.password_hash)));
    // An unknown email takes as long as a wrong password, so that response
    // times don't reveal who has an account.
    let matches = blocking(state, move || {
        password::verify(
            &password,
            hash.as_deref().unwrap_or_else(|| placeholder_hash()),
        )
    })
    .await?;
    match id {
        Some(id) if matches => {
            rate_limits::clear(&state.db, &key).await?;
            Ok(Login::Accepted(id))
        }
        _ => Ok(Login::Rejected),
    }
}

fn placeholder_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| password::hash("placeholder").unwrap_or_default())
}

async fn blocking<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, PageError> {
    let _permit = state.hashing.acquire().await;
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        tracing::error!(%error, "password task failed");
        PageError::Internal
    })
}

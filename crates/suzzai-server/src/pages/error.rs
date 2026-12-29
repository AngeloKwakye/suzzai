use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{FromRequest, FromRequestParts, Request, State, rejection::JsonRejection},
    http::{HeaderMap, Method, StatusCode, Uri, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::CookieJar;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::{
    AppState,
    inertia::{Inertia, errors_cookie},
};

/// Why a page or action failed. [`guard`] turns it into something to look at.
#[derive(Clone, Debug)]
pub enum PageError {
    LoginRequired,
    NotFound,
    Forbidden,
    BadRequest,
    /// Sends the user back to the form, with these errors by field name.
    Invalid(Errors),
    Internal,
    Unavailable,
}

impl PageError {
    pub fn field(name: &'static str, message: &'static str) -> Self {
        Self::Invalid(Errors(BTreeMap::from([(name, message)])))
    }
}

impl From<suzzai_db::Error> for PageError {
    fn from(error: suzzai_db::Error) -> Self {
        match error {
            suzzai_db::Error::NotFound => Self::NotFound,
            suzzai_db::Error::Forbidden => Self::Forbidden,
            error if error.is_unavailable() => {
                tracing::error!(%error, "the database is unavailable");
                Self::Unavailable
            }
            error => {
                tracing::error!(%error, "unexpected database error");
                Self::Internal
            }
        }
    }
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        let mut response = StatusCode::INTERNAL_SERVER_ERROR.into_response();
        response.extensions_mut().insert(self);
        response
    }
}

/// Problems found in a form, by field name.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Errors(BTreeMap<&'static str, &'static str>);

impl Errors {
    /// Unwraps a checked value, or notes its error and returns a placeholder.
    pub fn check<T: Default>(&mut self, field: &'static str, result: Result<T, &'static str>) -> T {
        result.unwrap_or_else(|message| {
            self.0.insert(field, message);
            T::default()
        })
    }

    pub fn finish(self) -> Result<(), PageError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(PageError::Invalid(self))
        }
    }
}

/// The JSON body of a form.
pub struct Form<T>(pub T);

impl<T: DeserializeOwned> FromRequest<AppState> for Form<T> {
    type Rejection = PageError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, PageError> {
        Json::from_request(request, state)
            .await
            .map(|Json(form)| Self(form))
            .map_err(|_: JsonRejection| PageError::BadRequest)
    }
}

/// Rejects requests from other sites and renders errors.
pub async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let (mut parts, body) = request.into_parts();
    let inertia = match Inertia::from_request_parts(&mut parts, &state).await {
        Ok(inertia) => inertia,
        Err(reload) => return reload,
    };
    let changes_state = parts.method != Method::GET && parts.method != Method::HEAD;
    if changes_state && !is_same_origin(&parts.headers) {
        return error_page(inertia, StatusCode::FORBIDDEN);
    }
    let back = back_path(&parts.headers);

    let mut response = next.run(Request::from_parts(parts, body)).await;
    match response.extensions_mut().remove::<PageError>() {
        // Axum's own rejections, such as a malformed ID in the path.
        None if response.status().is_client_error() => error_page(inertia, response.status()),
        None => response,
        Some(PageError::LoginRequired) => Redirect::to("/login").into_response(),
        Some(PageError::Invalid(errors)) => {
            let cookies = CookieJar::new().add(errors_cookie(&errors));
            (cookies, Redirect::to(&back)).into_response()
        }
        Some(PageError::NotFound) => error_page(inertia, StatusCode::NOT_FOUND),
        Some(PageError::Forbidden) => error_page(inertia, StatusCode::FORBIDDEN),
        Some(PageError::BadRequest) => error_page(inertia, StatusCode::BAD_REQUEST),
        Some(PageError::Internal) => error_page(inertia, StatusCode::INTERNAL_SERVER_ERROR),
        Some(PageError::Unavailable) => error_page(inertia, StatusCode::SERVICE_UNAVAILABLE),
    }
}

fn error_page(inertia: Inertia, status: StatusCode) -> Response {
    let page = inertia.render("Error", json!({ "status": status.as_u16() }));
    (status, page).into_response()
}

/// Browsers state where a request came from, and a page can't change that.
/// Requests without either header don't come from a browser, so they can't be
/// using someone else's cookies.
fn is_same_origin(headers: &HeaderMap) -> bool {
    let text = |name| headers.get(name).map(|v| v.to_str().unwrap_or_default());
    if let Some(site) = text(header::HeaderName::from_static("sec-fetch-site")) {
        return site == "same-origin" || site == "none";
    }
    match text(header::ORIGIN) {
        Some(origin) => {
            let origin = origin.split_once("://").map(|(_, host)| host);
            origin.is_some() && origin == text(header::HOST)
        }
        None => true,
    }
}

/// The path of the page that sent the request. Only the path is used, so this
/// can't redirect to another site.
fn back_path(headers: &HeaderMap) -> String {
    headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<Uri>().ok())
        .and_then(|uri| uri.path_and_query().map(ToString::to_string))
        .filter(|path| path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'))
        .unwrap_or_else(|| "/".to_owned())
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(name, value)| {
                let name = header::HeaderName::from_static(name);
                (name, HeaderValue::from_static(value))
            })
            .collect()
    }

    #[test]
    fn only_this_site_can_change_things() {
        for (allowed, pairs) in [
            (true, &[("sec-fetch-site", "same-origin")][..]),
            (false, &[("sec-fetch-site", "cross-site")]),
            (false, &[("sec-fetch-site", "same-site")]),
            (
                true,
                &[("origin", "http://a.test:80"), ("host", "a.test:80")],
            ),
            (false, &[("origin", "http://b.test"), ("host", "a.test")]),
            (false, &[("origin", "null"), ("host", "a.test")]),
            (false, &[("origin", "null")]),
            (true, &[("host", "a.test")]),
        ] {
            assert_eq!(is_same_origin(&headers(pairs)), allowed, "{pairs:?}");
        }
    }

    #[test]
    fn going_back_stays_on_this_site() {
        for (referer, path) in [
            ("http://a.test/login?invite=1", "/login?invite=1"),
            ("http://a.test//evil.test", "/"),
            ("nonsense", "/"),
        ] {
            assert_eq!(back_path(&headers(&[("referer", referer)])), path);
        }
    }
}

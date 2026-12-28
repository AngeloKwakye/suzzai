//! Server side of the Inertia v3 protocol: <https://inertiajs.com/the-protocol>.

use std::sync::Arc;

use axum::{
    Json,
    extract::{FromRequestParts, OriginalUri},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header, request::Parts},
    response::{Html, IntoResponse, Response},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::{ApiError, AppState};

/// Carries form errors across the redirect back to the form.
const ERRORS_COOKIE: &str = "suzzai_errors";
const PAGE_PLACEHOLDER: &str = "<!--inertia-page-->";

/// The HTML document pages load into, and the asset version it belongs to.
#[derive(Clone)]
pub struct Shell {
    html: Arc<str>,
    version: Arc<str>,
    pub(crate) uses_dev_server: bool,
}

impl Shell {
    pub fn new(html: &str, version: &str) -> Self {
        Self {
            html: html.into(),
            version: version.into(),
            uses_dev_server: false,
        }
    }
}

/// Extract this in a handler, then call [`Inertia::render`].
#[derive(Clone)]
pub struct Inertia {
    shell: Shell,
    url: String,
    is_inertia: bool,
    partial: Option<Partial>,
    errors: Option<Value>,
    flash: Map<String, Value>,
}

#[derive(Clone)]
struct Partial {
    component: String,
    only: Option<Vec<String>>,
    except: Vec<String>,
}

impl Partial {
    fn from_headers(headers: &HeaderMap) -> Option<Self> {
        let list = |name| {
            header_str(headers, name).map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_owned())
                    .collect::<Vec<_>>()
            })
        };
        Some(Self {
            component: header_str(headers, "x-inertia-partial-component")?.to_owned(),
            only: list("x-inertia-partial-data"),
            except: list("x-inertia-partial-except").unwrap_or_default(),
        })
    }

    fn wants(&self, prop: &str) -> bool {
        self.only
            .as_ref()
            .is_none_or(|only| only.iter().any(|p| p == prop))
            && !self.except.iter().any(|p| p == prop)
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

impl FromRequestParts<AppState> for Inertia {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Response> {
        let url = match OriginalUri::from_request_parts(parts, state).await {
            Ok(OriginalUri(uri)) => uri
                .path_and_query()
                .map_or_else(|| "/".to_owned(), ToString::to_string),
            Err(never) => match never {},
        };
        let headers = &parts.headers;
        let is_inertia = headers.contains_key("x-inertia");

        // An open tab from an older build must do a full reload to get new assets.
        if is_inertia
            && parts.method == Method::GET
            && header_str(headers, "x-inertia-version") != Some(&state.shell.version)
        {
            return Err((
                StatusCode::CONFLICT,
                [
                    ("x-inertia-location", url),
                    ("x-inertia-version", state.shell.version.to_string()),
                ],
            )
                .into_response());
        }

        Ok(Self {
            shell: state.shell.clone(),
            url,
            is_inertia,
            partial: Partial::from_headers(headers),
            errors: read_errors(headers),
            flash: Map::new(),
        })
    }
}

#[derive(Serialize)]
struct Page<'a> {
    component: &'a str,
    props: Map<String, Value>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    flash: Map<String, Value>,
    url: &'a str,
    version: &'a str,
}

impl Inertia {
    /// Sets the address the browser shows, for a page rendered by a POST.
    pub fn at(mut self, url: String) -> Self {
        self.url = url;
        self
    }

    /// Adds data the client shows once and keeps out of the browser history.
    pub fn flash(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.flash.insert(name.to_owned(), value.into());
        self
    }

    /// Responds with a page component and its props. `props` must serialize to
    /// a JSON object.
    pub fn render(self, component: &str, props: impl Serialize) -> Response {
        let mut props = match serde_json::to_value(props) {
            Ok(Value::Object(props)) => props,
            Ok(_) => return props_error(component, "props are not an object"),
            Err(error) => return props_error(component, &error.to_string()),
        };
        if let Some(partial) = self.partial.filter(|p| p.component == component) {
            props.retain(|name, _| partial.wants(name));
        }
        // The client expects `errors` on every page.
        let has_errors = self.errors.is_some();
        props.insert(
            "errors".to_owned(),
            self.errors.unwrap_or_else(|| Value::Object(Map::new())),
        );

        let page = Page {
            component,
            props,
            flash: self.flash,
            url: &self.url,
            version: &self.shell.version,
        };
        let mut response = if self.is_inertia {
            ([("x-inertia", "true")], Json(page)).into_response()
        } else {
            match serde_json::to_string(&page) {
                Ok(json) => {
                    let html = self
                        .shell
                        .html
                        .replacen(PAGE_PLACEHOLDER, &script(&json), 1);
                    Html(html).into_response()
                }
                Err(error) => return props_error(component, &error.to_string()),
            }
        };
        let headers = response.headers_mut();
        headers.insert(header::VARY, HeaderValue::from_static("X-Inertia"));
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if has_errors {
            let mut expired = errors_cookie_with(String::new());
            expired.make_removal();
            if let Ok(value) = HeaderValue::from_str(&expired.to_string()) {
                headers.append(header::SET_COOKIE, value);
            }
        }
        response
    }
}

/// Stores form errors for the next page to show.
pub fn errors_cookie(errors: &impl Serialize) -> Cookie<'static> {
    let json = serde_json::to_vec(errors).unwrap_or_default();
    let value: String = json.iter().map(|b| format!("{b:02x}")).collect();
    errors_cookie_with(value)
}

fn errors_cookie_with(value: String) -> Cookie<'static> {
    Cookie::build((ERRORS_COOKIE, value))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .build()
}

fn read_errors(headers: &HeaderMap) -> Option<Value> {
    let jar = CookieJar::from_headers(headers);
    let value = jar.get(ERRORS_COOKIE)?.value().as_bytes();
    let json: Option<Vec<u8>> = value
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    serde_json::from_slice(&json?).ok().filter(Value::is_object)
}

/// Escaping `<` keeps text such as `</script>` in props from ending the tag.
fn script(json: &str) -> String {
    format!(
        r#"<script type="application/json" data-page="app">{}</script>"#,
        json.replace('<', "\\u003c")
    )
}

fn props_error(component: &str, error: &str) -> Response {
    tracing::error!(component, error, "could not serialize page props");
    ApiError::internal().into_response()
}

#[cfg(test)]
mod tests {
    use axum::{
        Router,
        body::{Body, to_bytes},
        http::Request,
        routing::get,
    };
    use serde_json::json;
    use tower::ServiceExt;

    use super::*;
    use crate::Settings;

    const HOSTILE: &str = "</script><script>alert(1)</script>";

    async fn request(headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
        let state = AppState::new(
            suzzai_db::connect_lazy("postgres://127.0.0.1:1/none", 1).unwrap(),
            Shell::new("<body><!--inertia-page--></body>", "v1"),
            Settings::default(),
        );
        let app = Router::new()
            .route(
                "/page",
                get(async |inertia: Inertia| {
                    inertia.render("Example", json!({"a": HOSTILE, "b": 2}))
                }),
            )
            .with_state(state);
        let mut request = Request::get("/page?q=1");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = app
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, 65536).await.unwrap();
        (
            parts.status,
            parts.headers,
            String::from_utf8(body.to_vec()).unwrap(),
        )
    }

    #[tokio::test]
    async fn first_visit_embeds_the_page_without_letting_props_escape() {
        let (status, headers, body) = request(&[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::VARY], "X-Inertia");
        assert_eq!(body.matches("</script>").count(), 1);

        let json = body
            .split_once("data-page=\"app\">")
            .and_then(|(_, rest)| rest.split_once("</script>"))
            .unwrap()
            .0;
        let page: Value = serde_json::from_str(json).unwrap();
        assert_eq!(page["props"]["a"], HOSTILE);
        assert_eq!(page["url"], "/page?q=1");
    }

    #[tokio::test]
    async fn inertia_visit_returns_json() {
        let (_, headers, body) =
            request(&[("x-inertia", "true"), ("x-inertia-version", "v1")]).await;
        assert_eq!(headers["x-inertia"], "true");
        let page: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(page["component"], "Example");
        assert_eq!(page["props"]["errors"], json!({}));
    }

    #[tokio::test]
    async fn stale_assets_force_a_reload() {
        let (status, headers, _) =
            request(&[("x-inertia", "true"), ("x-inertia-version", "v0")]).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(headers["x-inertia-location"], "/page?q=1");
    }

    #[tokio::test]
    async fn partial_reload_filters_props_for_the_same_component_only() {
        let base = [("x-inertia", "true"), ("x-inertia-version", "v1")];
        for (component, filter, expected) in [
            (
                "Example",
                ("x-inertia-partial-data", "b"),
                json!({"b": 2, "errors": {}}),
            ),
            (
                "Example",
                ("x-inertia-partial-except", "a"),
                json!({"b": 2, "errors": {}}),
            ),
            (
                "Other",
                ("x-inertia-partial-data", "b"),
                json!({"a": HOSTILE, "b": 2, "errors": {}}),
            ),
        ] {
            let mut headers = base.to_vec();
            headers.extend([("x-inertia-partial-component", component), filter]);
            let (_, _, body) = request(&headers).await;
            let page: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(page["props"], expected);
        }
    }
}

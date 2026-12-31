//! Drives the server the way a browser does.

#![allow(clippy::unwrap_used, dead_code)]

use std::collections::BTreeMap;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_core::vault::Vault;
use suzzai_db::jobs::Lane;
use suzzai_providers::{Network, ai, notify::Notifier};
use suzzai_server::{AppState, Settings, inertia::Shell, router, worker::Worker};
use tower::ServiceExt;
use uuid::Uuid;

pub const PASSWORD: &str = "correct horse battery";

/// A browser: keeps cookies and sends what Inertia sends.
#[derive(Clone)]
pub struct Browser {
    pub app: Router,
    pub cookies: BTreeMap<String, String>,
    pub set_cookie: Vec<String>,
}

pub struct Reply {
    pub status: StatusCode,
    pub location: String,
    pub page: Value,
}

impl Browser {
    pub fn new(db: &PgPool, settings: Settings) -> Self {
        Self {
            app: router(AppState::new(db.clone(), Shell::new("", "test"), settings)),
            cookies: BTreeMap::new(),
            set_cookie: Vec::new(),
        }
    }

    pub async fn send(&mut self, method: &str, path: &str, body: Value) -> Reply {
        self.send_with(method, path, body, "same-origin").await
    }

    pub async fn send_with(&mut self, method: &str, path: &str, body: Value, site: &str) -> Reply {
        let cookies: Vec<_> = self
            .cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("x-inertia", "true")
            .header("x-inertia-version", "test")
            .header("sec-fetch-site", site)
            .header(header::REFERER, "http://suzzai.test/back")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, cookies.join("; "))
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        self.set_cookie.clear();
        for cookie in parts.headers.get_all(header::SET_COOKIE) {
            let cookie = cookie.to_str().unwrap();
            self.set_cookie.push(cookie.to_owned());
            let (name, value) = cookie.split(';').next().unwrap().split_once('=').unwrap();
            if cookie.contains("Max-Age=0") {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.to_owned(), value.to_owned());
            }
        }
        let bytes = to_bytes(body, 1 << 20).await.unwrap();
        Reply {
            status: parts.status,
            location: parts
                .headers
                .get(header::LOCATION)
                .map(|v| v.to_str().unwrap().to_owned())
                .unwrap_or_default(),
            page: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    pub async fn get(&mut self, path: &str) -> Reply {
        self.send("GET", path, Value::Null).await
    }

    pub async fn post(&mut self, path: &str, body: Value) -> Reply {
        self.send("POST", path, body).await
    }

    /// Sends a form that should be sent back, and returns its errors.
    pub async fn errors(&mut self, path: &str, body: Value) -> Value {
        let reply = self.post(path, body).await;
        assert_eq!(
            (reply.status, &*reply.location),
            (StatusCode::SEE_OTHER, "/back")
        );
        self.get("/status").await.page["props"]["errors"].clone()
    }

    pub async fn register(&mut self, name: &str, invite: Option<&str>) -> Reply {
        let email = format!("{name}@example.com");
        self.post(
            "/register",
            json!({"name": name, "email": email, "password": PASSWORD, "invite": invite}),
        )
        .await
    }

    pub async fn login(&mut self, name: &str, password: &str) -> Reply {
        let email = format!("{name}@example.com");
        self.post("/login", json!({"email": email, "password": password}))
            .await
    }

    pub async fn is_signed_in(&mut self) -> bool {
        self.get("/account").await.status == StatusCode::OK
    }
}

pub const OPEN: Settings = Settings {
    open_registration: true,
    secure_cookies: false,
    events_per_minute: 1000,
    vault: Some(VAULT),
    sends_email: true,
};

pub const VAULT: Vault = Vault::new([7; 32]);

/// A worker as it runs by default.
pub fn worker(db: &PgPool) -> Worker {
    Worker {
        db: db.clone(),
        reopen_days: 7,
        ai: ai::Client::new(Network::Any).unwrap(),
        notifier: Notifier::new(None).unwrap(),
        public_url: "https://suzzai.test".into(),
        vault: Some(VAULT),
    }
}

/// Processes every waiting event.
pub async fn work(db: &PgPool) {
    let worker = worker(db);
    while worker.run_next(Lane::Events).await.unwrap() {}
}

/// Registers someone with their own organization, and returns its path.
pub async fn owner(db: &PgPool, name: &str) -> (Browser, String) {
    let mut browser = Browser::new(db, OPEN);
    assert_eq!(
        browser.register(name, None).await.location,
        "/organizations/new"
    );
    let reply = browser
        .post("/organizations/new", json!({"name": format!("{name} Inc")}))
        .await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    (browser, reply.location)
}

/// Invites and registers someone, and returns their user ID.
pub async fn join(
    db: &PgPool,
    by: &mut Browser,
    org: &str,
    name: &str,
    role: &str,
) -> (Browser, String) {
    let token = invite(by, org, name, role).await;
    let mut browser = Browser::new(db, Settings::default());
    assert_eq!(browser.register(name, Some(&token)).await.location, org);
    let id = browser.get("/account").await.page["props"]["user"]["id"].clone();
    (browser, id.as_str().unwrap().to_owned())
}

pub async fn invite(by: &mut Browser, org: &str, name: &str, role: &str) -> String {
    let reply = by
        .post(
            &format!("{org}/invitations"),
            json!({"email": format!("{name}@example.com"), "role": role}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let path = reply.page["flash"]["invitationPath"].as_str().unwrap();
    path.strip_prefix("/invitations/").unwrap().to_owned()
}

/// Creates an application, and returns its path and production environment.
pub async fn application(browser: &mut Browser, org: &str) -> (String, String) {
    let reply = browser
        .post(org, json!({"name": "Payments", "framework": "node"}))
        .await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    let page = browser.get(&reply.location).await.page;
    let environment = &page["props"]["environments"][0];
    assert_eq!(environment["name"], "production");
    (
        reply.location,
        environment["id"].as_str().unwrap().to_owned(),
    )
}

pub const EVENTS: &str = "/api/v1/ingest/events";
pub const BATCH: &str = "/api/v1/ingest/batch";

pub struct Sdk {
    pub db: PgPool,
    pub key: String,
    pub settings: Settings,
}

impl Sdk {
    pub async fn send(&self, path: &str, body: String) -> (StatusCode, HeaderMap, Value) {
        let state = AppState::new(self.db.clone(), Shell::new("", "test"), self.settings);
        let request = Request::post(path)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.key))
            .body(Body::from(body))
            .unwrap();
        let response = router(state).oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        let body = serde_json::from_slice(&body).unwrap();
        (parts.status, parts.headers, body)
    }
}

/// An application at the returned path, with an SDK that can report to it.
pub async fn set_up(db: &PgPool) -> (Browser, String, Sdk) {
    let (mut ada, org) = owner(db, "ada").await;
    let (app, environment) = application(&mut ada, &org).await;
    let keys = format!("{app}/environments/{environment}/keys");
    let reply = ada.post(&keys, json!({"name": "web"})).await;
    let sdk = Sdk {
        db: db.clone(),
        key: reply.page["flash"]["apiKey"].as_str().unwrap().to_owned(),
        settings: OPEN,
    };
    (ada, app, sdk)
}

pub fn event(message: &str) -> Value {
    let example = include_str!("../../../../packages/contracts/examples/valid/exception.json");
    let mut event: Value = serde_json::from_str(example).unwrap();
    event["event_id"] = json!(Uuid::from_bytes(rand_bytes()));
    event["exception"]["message"] = json!(message);
    event
}

fn rand_bytes() -> [u8; 16] {
    let hash = suzzai_core::secret::Token::random().hash();
    std::array::from_fn(|i| hash[i])
}

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_core::secret;
use suzzai_db::applications::authenticate_key;
use suzzai_server::{AppState, Settings, inertia::Shell, router};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery";

/// A browser: keeps cookies and sends what Inertia sends.
#[derive(Clone)]
struct Browser {
    app: Router,
    cookies: BTreeMap<String, String>,
    set_cookie: Vec<String>,
}

struct Reply {
    status: StatusCode,
    location: String,
    page: Value,
}

impl Browser {
    fn new(db: &PgPool, settings: Settings) -> Self {
        Self {
            app: router(AppState::new(db.clone(), Shell::new("", "test"), settings)),
            cookies: BTreeMap::new(),
            set_cookie: Vec::new(),
        }
    }

    async fn send(&mut self, method: &str, path: &str, body: Value) -> Reply {
        self.send_with(method, path, body, "same-origin").await
    }

    async fn send_with(&mut self, method: &str, path: &str, body: Value, site: &str) -> Reply {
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

    async fn get(&mut self, path: &str) -> Reply {
        self.send("GET", path, Value::Null).await
    }

    async fn post(&mut self, path: &str, body: Value) -> Reply {
        self.send("POST", path, body).await
    }

    /// Sends a form that should be sent back, and returns its errors.
    async fn errors(&mut self, path: &str, body: Value) -> Value {
        let reply = self.post(path, body).await;
        assert_eq!(
            (reply.status, &*reply.location),
            (StatusCode::SEE_OTHER, "/back")
        );
        self.get("/status").await.page["props"]["errors"].clone()
    }

    async fn register(&mut self, name: &str, invite: Option<&str>) -> Reply {
        let email = format!("{name}@example.com");
        self.post(
            "/register",
            json!({"name": name, "email": email, "password": PASSWORD, "invite": invite}),
        )
        .await
    }

    async fn login(&mut self, name: &str, password: &str) -> Reply {
        let email = format!("{name}@example.com");
        self.post("/login", json!({"email": email, "password": password}))
            .await
    }

    async fn is_signed_in(&mut self) -> bool {
        self.get("/account").await.status == StatusCode::OK
    }
}

const OPEN: Settings = Settings {
    open_registration: true,
    secure_cookies: false,
};

/// Registers someone with their own organization, and returns its path.
async fn owner(db: &PgPool, name: &str) -> (Browser, String) {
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
async fn join(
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

async fn invite(by: &mut Browser, org: &str, name: &str, role: &str) -> String {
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
async fn application(browser: &mut Browser, org: &str) -> (String, String) {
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

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn a_new_user_can_create_an_application_and_issue_a_key(db: PgPool) {
    let (mut ada, org) = owner(&db, "ada").await;
    assert_eq!(org, "/orgs/ada-inc");
    assert_eq!(ada.get("/").await.location, org);
    let (app, environment) = application(&mut ada, &org).await;

    let reply = ada
        .post(
            &format!("{app}/environments/{environment}/keys"),
            json!({"name": "web"}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.page["url"], app);
    let key = reply.page["flash"]["apiKey"].as_str().unwrap().to_owned();

    // The key is shown once, and stored only as a hash.
    let page = ada.get(&app).await.page;
    assert!(!page.to_string().contains(&key));
    let shown = &page["props"]["environments"][0]["keys"][0];
    assert!(key.starts_with(shown["hint"].as_str().unwrap()));
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT k::text FROM api_keys k UNION ALL SELECT a::text FROM audit_logs a",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(!stored.iter().any(|row| row.contains(&key)));

    // It identifies its environment until it is revoked.
    let scope = authenticate_key(&db, &secret::hash(&key)).await.unwrap();
    assert_eq!(scope.environment_id.to_string(), environment);
    let id = shown["id"].as_str().unwrap();
    assert!(
        authenticate_key(&db, &secret::hash("szi_wrong"))
            .await
            .is_err()
    );
    let reply = ada
        .send("DELETE", &format!("{app}/keys/{id}"), Value::Null)
        .await;
    assert_eq!(reply.location, app);
    assert!(authenticate_key(&db, &secret::hash(&key)).await.is_err());

    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_logs ORDER BY id")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(
        actions,
        [
            "organization.created",
            "application.created",
            "environment.created",
            "api_key.created",
            "api_key.revoked"
        ]
    );
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn another_organization_can_neither_see_nor_change_anything(db: PgPool) {
    let (mut ada, org) = owner(&db, "ada").await;
    let (app, environment) = application(&mut ada, &org).await;
    let reply = ada
        .post(
            &format!("{app}/environments/{environment}/keys"),
            json!({"name": "web"}),
        )
        .await;
    let key = reply.page["props"]["environments"][0]["keys"][0]["id"].clone();
    let key = key.as_str().unwrap();
    let (_, bob) = join(&db, &mut ada, &org, "bob", "member").await;
    invite(&mut ada, &org, "carol", "member").await;
    let invitation = ada.get(&format!("{org}/members")).await.page["props"]["invitations"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = snapshot(&db).await;

    let (mut eve, eves_org) = owner(&db, "eve").await;
    let app_id = app.rsplit('/').next().unwrap();
    // First through Ada's organization, then with Ada's IDs in Eve's own.
    for base in [&org, &eves_org] {
        let app = format!("{base}/applications/{app_id}");
        let mut requests = vec![
            ("GET", app.clone(), Value::Null),
            ("POST", format!("{app}/environments"), json!({"name": "x"})),
            (
                "POST",
                format!("{app}/environments/{environment}/keys"),
                json!({"name": "x"}),
            ),
            ("DELETE", format!("{app}/keys/{key}"), Value::Null),
            (
                "POST",
                format!("{base}/members/{bob}"),
                json!({"role": "owner"}),
            ),
            ("DELETE", format!("{base}/members/{bob}"), Value::Null),
            (
                "DELETE",
                format!("{base}/invitations/{invitation}"),
                Value::Null,
            ),
        ];
        if base == &org {
            requests.extend([
                ("GET", org.clone(), Value::Null),
                (
                    "POST",
                    org.clone(),
                    json!({"name": "x", "framework": "node"}),
                ),
                ("GET", format!("{org}/members"), Value::Null),
                (
                    "POST",
                    format!("{org}/invitations"),
                    json!({"email": "x@y", "role": "member"}),
                ),
            ]);
        }
        for (method, path, body) in requests {
            let reply = eve.send(method, &path, body).await;
            assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method} {path}");
            assert_eq!(reply.page["props"], json!({"status": 404, "errors": {}}));
            let anonymous = Browser::new(&db, OPEN)
                .send(method, &path, Value::Null)
                .await;
            assert_eq!(anonymous.location, "/login", "{method} {path}");
        }
    }
    let after = snapshot(&db).await;
    assert!(before.iter().all(|row| after.contains(row)));
}

/// Everything an outsider might have changed.
async fn snapshot(db: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT t::text FROM applications t UNION ALL SELECT t::text FROM environments t
         UNION ALL SELECT t::text FROM api_keys t UNION ALL SELECT t::text FROM invitations t
         UNION ALL SELECT t::text FROM organization_members t",
    )
    .fetch_all(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn the_database_rejects_rows_that_mix_organizations(db: PgPool) {
    let (mut ada, org) = owner(&db, "ada").await;
    application(&mut ada, &org).await;
    owner(&db, "eve").await;
    let mixed = sqlx::query(
        "INSERT INTO environments (organization_id, application_id, name)
         SELECT o.id, a.id, 'x' FROM organizations o, applications a WHERE o.slug = 'eve-inc'",
    )
    .execute(&db)
    .await;
    assert!(mixed.is_err());
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn roles_limit_what_people_can_do(db: PgPool) {
    let (mut ada, org) = owner(&db, "ada").await;
    let ada_id = ada.get("/account").await.page["props"]["user"]["id"].clone();
    let ada_id = ada_id.as_str().unwrap();
    let (app, environment) = application(&mut ada, &org).await;
    let (mut admin, admin_id) = join(&db, &mut ada, &org, "admin", "admin").await;
    let (mut member, member_id) = join(&db, &mut ada, &org, "member", "member").await;

    // Members can look, but not change anything or see invitations.
    invite(&mut ada, &org, "carol", "owner").await;
    assert_eq!(member.get(&app).await.status, StatusCode::OK);
    let page = member.get(&format!("{org}/members")).await.page;
    assert_eq!(page["props"]["invitations"], json!([]));
    for (method, path, body) in [
        (
            "POST",
            org.clone(),
            json!({"name": "x", "framework": "node"}),
        ),
        ("POST", format!("{app}/environments"), json!({"name": "x"})),
        (
            "POST",
            format!("{app}/environments/{environment}/keys"),
            json!({"name": "x"}),
        ),
        (
            "POST",
            format!("{org}/invitations"),
            json!({"email": "x@y", "role": "member"}),
        ),
        (
            "POST",
            format!("{org}/members/{member_id}"),
            json!({"role": "owner"}),
        ),
        ("DELETE", format!("{org}/members/{admin_id}"), Value::Null),
    ] {
        let reply = member.send(method, &path, body).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
    }

    // Admins manage people, but can't create, change or remove owners.
    for (method, path, body) in [
        (
            "POST",
            format!("{org}/members/{admin_id}"),
            json!({"role": "owner"}),
        ),
        (
            "POST",
            format!("{org}/members/{ada_id}"),
            json!({"role": "member"}),
        ),
        ("DELETE", format!("{org}/members/{ada_id}"), Value::Null),
        (
            "POST",
            format!("{org}/invitations"),
            json!({"email": "x@y", "role": "owner"}),
        ),
        (
            "POST",
            format!("{org}/invitations"),
            json!({"email": "carol@example.com", "role": "member"}),
        ),
    ] {
        let reply = admin.send(method, &path, body).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    let members = format!("{org}/members");
    let promote = admin
        .post(&format!("{members}/{member_id}"), json!({"role": "admin"}))
        .await;
    assert_eq!(promote.location, members);

    // The only owner can't step down or leave, but anyone else can.
    let errors = ada
        .errors(&format!("{members}/{ada_id}"), json!({"role": "admin"}))
        .await;
    assert!(
        errors["form"]
            .as_str()
            .unwrap()
            .contains("at least one owner")
    );
    let leave = member
        .send("DELETE", &format!("{members}/{member_id}"), Value::Null)
        .await;
    assert_eq!(leave.location, "/");
    assert_eq!(member.get(&org).await.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn owners_demoting_each_other_at_once_leaves_one(db: PgPool) {
    let (mut ada, org) = owner(&db, "ada").await;
    let ada_id = ada.get("/account").await.page["props"]["user"]["id"].clone();
    let (mut bob, bob_id) = join(&db, &mut ada, &org, "bob", "owner").await;
    let (demote_bob, demote_ada) = (
        format!("{org}/members/{bob_id}"),
        format!("{org}/members/{}", ada_id.as_str().unwrap()),
    );
    tokio::join!(
        ada.post(&demote_bob, json!({"role": "member"})),
        bob.post(&demote_ada, json!({"role": "member"})),
    );
    let owners: i64 =
        sqlx::query_scalar("SELECT count(*) FROM organization_members WHERE role = 'owner'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(owners, 1);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn invitations_work_once_and_only_for_their_address(db: PgPool) {
    let (mut ada, org) = owner(&db, "ada").await;
    let (mut eve, _) = owner(&db, "eve").await;

    let token = invite(&mut ada, &org, "bob", "member").await;
    let errors = eve
        .errors(&format!("/invitations/{token}"), Value::Null)
        .await;
    assert!(errors["form"].as_str().unwrap().contains("different email"));
    assert_eq!(eve.get(&org).await.status, StatusCode::NOT_FOUND);

    // Registering through a link uses the invited address, whatever was typed.
    let mut bob = Browser::new(&db, Settings::default());
    assert_eq!(bob.register("mallory", Some(&token)).await.location, org);
    let page = bob.get("/account").await.page;
    assert_eq!(page["props"]["user"]["email"], "bob@example.com");
    let errors = Browser::new(&db, Settings::default())
        .errors(
            "/register",
            json!({"name": "x", "email": "x@y", "password": PASSWORD, "invite": token}),
        )
        .await;
    assert!(errors["form"].as_str().unwrap().contains("already used"));

    // Existing accounts can accept. A newer invitation replaces the older one.
    let old = invite(&mut ada, &org, "eve", "member").await;
    let new = invite(&mut ada, &org, "eve", "admin").await;
    let stale = eve.post(&format!("/invitations/{old}"), Value::Null).await;
    assert_eq!(stale.status, StatusCode::NOT_FOUND);
    let accepted = eve.post(&format!("/invitations/{new}"), Value::Null).await;
    assert_eq!(accepted.location, org);
    assert_eq!(
        eve.get(&org).await.page["props"]["organization"]["role"],
        "admin"
    );

    let expired = invite(&mut ada, &org, "late", "member").await;
    sqlx::query("UPDATE invitations SET expires_at = now()")
        .execute(&db)
        .await
        .unwrap();
    let page = eve.get(&format!("/invitations/{expired}")).await.page;
    assert_eq!(page["props"]["offer"], Value::Null);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn registration_closes_after_the_first_user(db: PgPool) {
    let mut first = Browser::new(&db, Settings::default());
    let mut second = first.clone();
    let mut third = first.clone();
    assert_eq!(first.get("/").await.location, "/register");
    let (a, b) = tokio::join!(first.register("a", None), second.register("b", None));
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::SEE_OTHER, StatusCode::FORBIDDEN]);

    assert_eq!(
        third.register("c", None).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(third.get("/register").await.page["props"]["open"], false);
    assert_eq!(third.get("/").await.location, "/login");
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn sessions_end_when_they_should(db: PgPool) {
    let (mut laptop, _) = owner(&db, "ada").await;
    let mut phone = Browser::new(&db, OPEN);
    assert_eq!(phone.login("ada", PASSWORD).await.location, "/");
    assert!(phone.is_signed_in().await);

    // Changing the password needs the old one, and signs out other devices.
    let change = |current| json!({"current": current, "password": "a brand new password"});
    let errors = laptop.errors("/account/password", change("wrong")).await;
    assert_eq!(errors["current"], "This password is wrong.");
    let reply = laptop.post("/account/password", change(PASSWORD)).await;
    assert_eq!(reply.location, "/account");
    assert!(laptop.is_signed_in().await);
    assert!(!phone.is_signed_in().await);

    // Logging out ends the session itself, not just the cookie.
    let stolen = laptop.clone();
    assert_eq!(laptop.post("/logout", Value::Null).await.location, "/login");
    assert!(laptop.cookies.is_empty());
    assert!(!stolen.clone().is_signed_in().await);

    let reply = phone.login("ada", "a brand new password").await;
    assert_eq!(reply.location, "/");
    sqlx::query("UPDATE sessions SET expires_at = now()")
        .execute(&db)
        .await
        .unwrap();
    assert!(!phone.is_signed_in().await);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn login_failures_look_alike_and_are_limited(db: PgPool) {
    owner(&db, "ada").await;
    let mut browser = Browser::new(&db, OPEN);
    let attempt = |email: &str, password: &str| json!({"email": email, "password": password});
    let wrong = browser
        .errors("/login", attempt("ada@example.com", "nope"))
        .await;
    let unknown = browser
        .errors("/login", attempt("nobody@example.com", "nope"))
        .await;
    assert_eq!(wrong, unknown);

    for _ in 0..9 {
        browser
            .errors("/login", attempt("ada@example.com", "nope"))
            .await;
    }
    let errors = browser
        .errors("/login", attempt("ada@example.com", PASSWORD))
        .await;
    assert!(
        errors["form"]
            .as_str()
            .unwrap()
            .contains("Too many attempts")
    );

    sqlx::query("UPDATE rate_limits SET resets_at = now()")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(browser.login("ada", PASSWORD).await.location, "/");
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn cookies_and_requests_are_protected(db: PgPool) {
    let secure = Settings {
        open_registration: true,
        secure_cookies: true,
    };
    let mut ada = Browser::new(&db, secure);
    ada.register("ada", None).await;
    let cookie = &ada.set_cookie[0];
    assert!(cookie.starts_with("__Host-suzzai_session="));
    for attribute in ["HttpOnly", "SameSite=Lax", "Secure", "Path=/"] {
        assert!(cookie.contains(attribute), "{cookie}");
    }

    // Another site can't act for someone who is signed in.
    let body = json!({"name": "Evil"});
    let reply = ada
        .send_with("POST", "/organizations/new", body, "cross-site")
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(ada.get("/").await.location, "/organizations/new");

    // Bad input gives a page, not a raw error.
    let reply = ada.post("/organizations/new", json!({"nome": 1})).await;
    assert_eq!(reply.page["props"]["status"], 400);
    let org = ada
        .post("/organizations/new", json!({"name": "日本"}))
        .await
        .location;
    assert_eq!(org, "/orgs/org");
    let reply = ada.get("/orgs/org/applications/not-an-id").await;
    assert_eq!(reply.page["component"], "Error");
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn names_are_checked(db: PgPool) {
    let (mut ada, org) = owner(&db, "ada").await;
    let (app, _) = application(&mut ada, &org).await;
    let errors = ada
        .errors(&org, json!({"name": "PAYMENTS", "framework": "node"}))
        .await;
    assert_eq!(errors["name"], "An application already has this name.");
    let errors = ada
        .errors(
            &format!("{app}/environments"),
            json!({"name": "Production"}),
        )
        .await;
    assert_eq!(errors["name"], "An environment already has this name.");
    let errors = ada
        .errors(&format!("{app}/environments"), json!({"name": " "}))
        .await;
    assert_eq!(errors["name"], "Enter a name.");

    let body = json!({"name": "", "email": "nope", "password": "short"});
    let errors = Browser::new(&db, OPEN).errors("/register", body).await;
    assert_eq!(errors.as_object().unwrap().len(), 3);

    let body = json!({"name": "Ada", "email": "ADA@example.com", "password": PASSWORD});
    let errors = Browser::new(&db, OPEN).errors("/register", body).await;
    assert!(
        errors["email"]
            .as_str()
            .unwrap()
            .contains("already has an account")
    );

    // Organizations may share a name, but not an address.
    let twin = ada
        .post("/organizations/new", json!({"name": "ada Inc"}))
        .await;
    assert!(twin.location.starts_with("/orgs/ada-inc-"));
}

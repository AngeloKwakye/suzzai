#![allow(clippy::unwrap_used)]

mod common;

use axum::http::StatusCode;
use common::{Browser, OPEN, PASSWORD, application, invite, join, owner};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_core::secret;
use suzzai_db::applications::authenticate_key;
use suzzai_server::Settings;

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
    let event: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO events (organization_id, environment_id, event_id, type, severity, title,
                             occurred_at, payload)
         SELECT organization_id, id, id, 'log', 'info', 'x', now(), '{}' FROM environments
         RETURNING id",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let incident: uuid::Uuid = sqlx::query_scalar(
        "WITH s AS (
             INSERT INTO issues (organization_id, environment_id, fingerprint, title,
                                 first_seen_at, last_seen_at)
             SELECT organization_id, id, '', 'x', now(), now() FROM environments
             RETURNING organization_id, id
         ) INSERT INTO incidents (organization_id, issue_id, severity)
         SELECT organization_id, id, 'high' FROM s RETURNING id",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let (_, bob) = join(&db, &mut ada, &org, "bob", "member").await;
    invite(&mut ada, &org, "carol", "member").await;
    let invitation = ada.get(&format!("{org}/members")).await.page["props"]["invitations"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ada.post(&format!("{org}/ai"), ai_settings()).await;
    let destinations = format!("{org}/notifications/destinations");
    ada.post(&destinations, destination()).await;
    let page = ada.get(&format!("{org}/notifications")).await.page;
    let destination_id = page["props"]["destinations"][0]["id"].as_str().unwrap();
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
                format!("{app}/environments/{environment}/ai"),
                json!({"enabled": false}),
            ),
            ("GET", format!("{app}/events"), Value::Null),
            ("GET", format!("{app}/events/{event}"), Value::Null),
            ("GET", format!("{app}/issues"), Value::Null),
            ("GET", format!("{base}/incidents/{incident}"), Value::Null),
            (
                "POST",
                format!("{base}/incidents/{incident}/status"),
                json!({"status": "resolved"}),
            ),
            (
                "POST",
                format!("{base}/incidents/{incident}/severity"),
                json!({"severity": "low"}),
            ),
            (
                "POST",
                format!("{base}/incidents/{incident}/assignee"),
                json!({"assignee_id": bob}),
            ),
            (
                "POST",
                format!("{base}/incidents/{incident}/investigations"),
                json!({}),
            ),
            ("POST", format!("{base}/notifications/destinations"), {
                let mut form = destination();
                form["application_id"] = json!(app_id);
                form
            }),
            (
                "POST",
                format!("{base}/notifications/destinations/{destination_id}"),
                destination(),
            ),
            (
                "POST",
                format!("{base}/notifications/destinations/{destination_id}/test"),
                json!({}),
            ),
            (
                "DELETE",
                format!("{base}/notifications/destinations/{destination_id}"),
                Value::Null,
            ),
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
                ("GET", format!("{org}/incidents"), Value::Null),
                ("GET", format!("{org}/ai"), Value::Null),
                ("POST", format!("{org}/ai"), ai_settings()),
                ("DELETE", format!("{org}/ai"), Value::Null),
                ("GET", format!("{org}/notifications"), Value::Null),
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

/// An ID that nothing has.
const NOBODY: &str = "00000000-0000-0000-0000-000000000000";

fn destination() -> Value {
    json!({
        "name": "On call", "channel": "email", "email": "team@example.com", "webhook": "",
        "application_id": null, "environment": null, "min_severity": "high",
        "on_opened": true, "on_investigated": true,
    })
}

fn ai_settings() -> Value {
    json!({
        "provider": "openai_compatible", "model": "m", "base_url": "http://localhost/v1",
        "api_key": "", "automatic": false, "daily_limit": 5,
    })
}

/// Everything an outsider might have changed.
async fn snapshot(db: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT t::text FROM applications t UNION ALL SELECT t::text FROM environments t
         UNION ALL SELECT t::text FROM api_keys t UNION ALL SELECT t::text FROM invitations t
         UNION ALL SELECT t::text FROM organization_members t
         UNION ALL SELECT t::text FROM events t UNION ALL SELECT t::text FROM incidents t
         UNION ALL SELECT t::text FROM ai_providers t
         UNION ALL SELECT t::text FROM destinations t",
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
            format!("{app}/environments/{environment}/ai"),
            json!({"enabled": false}),
        ),
        ("GET", format!("{org}/ai"), Value::Null),
        ("POST", format!("{org}/ai"), ai_settings()),
        ("DELETE", format!("{org}/ai"), Value::Null),
        ("GET", format!("{org}/notifications"), Value::Null),
        (
            "POST",
            format!("{org}/notifications/destinations"),
            destination(),
        ),
        (
            "POST",
            format!("{org}/notifications/destinations/{NOBODY}"),
            destination(),
        ),
        (
            "POST",
            format!("{org}/notifications/destinations/{NOBODY}/test"),
            json!({}),
        ),
        (
            "DELETE",
            format!("{org}/notifications/destinations/{NOBODY}"),
            Value::Null,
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
        secure_cookies: true,
        ..OPEN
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

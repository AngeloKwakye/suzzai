#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use axum::{Router, extract::State, http::StatusCode, routing::post};
use common::{Browser, EVENTS, Sdk, event, set_up, work, worker};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_db::jobs::Lane;
use suzzai_providers::notify::Notifier;

const ORG: &str = "/orgs/ada-inc";
const WEBHOOK: &str = "https://hooks.slack.com/services/T0/B0/secret1";

/// A stand-in for Slack that gives prepared statuses, then accepts messages.
#[derive(Clone, Default)]
struct Slack {
    origin: String,
    statuses: Arc<Mutex<Vec<u16>>>,
    received: Arc<Mutex<Vec<String>>>,
}

impl Slack {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let slack = Self {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            ..Self::default()
        };
        let app = Router::new()
            .route("/services/T0/B0/secret1", post(Self::reply))
            .with_state(slack.clone());
        tokio::spawn(async { axum::serve(listener, app).await });
        slack
    }

    async fn reply(State(slack): State<Self>, body: String) -> StatusCode {
        slack.received.lock().unwrap().push(body);
        let next = slack.statuses.lock().unwrap().pop();
        StatusCode::from_u16(next.unwrap_or(200)).unwrap()
    }

    /// Sends everything that waits, including attempts that wait for later,
    /// and returns what Slack received.
    async fn deliver(&self, db: &PgPool) -> Vec<String> {
        let mut worker = worker(db);
        worker.notifier = Notifier::new(None).unwrap().with_slack_at(&self.origin);
        while worker.run_next(Lane::Notifications).await.unwrap() {
            run(db, "UPDATE jobs SET run_at = now()").await;
        }
        std::mem::take(&mut self.received.lock().unwrap())
    }
}

async fn run(db: &PgPool, sql: &'static str) {
    sqlx::query(sql).execute(db).await.unwrap();
}

fn destination(changes: Value) -> Value {
    let mut form = json!({
        "name": "On call", "channel": "slack", "email": "", "webhook": WEBHOOK,
        "application_id": null, "environment": null, "min_severity": "high",
        "on_opened": true, "on_investigated": true,
    });
    for (name, value) in changes.as_object().unwrap() {
        form[name] = value.clone();
    }
    form
}

const DESTINATIONS: &str = "/orgs/ada-inc/notifications/destinations";

async fn add(browser: &mut Browser, changes: Value) {
    let reply = browser.post(DESTINATIONS, destination(changes)).await;
    assert_eq!(reply.location, format!("{ORG}/notifications"));
}

async fn settings(browser: &mut Browser) -> Value {
    let reply = browser.get(&format!("{ORG}/notifications")).await;
    reply.page["props"].clone()
}

async fn send(sdk: &Sdk, message: &str, severity: &str) {
    let mut event = event(message);
    event["severity"] = json!(severity);
    let (status, ..) = sdk.send(EVENTS, event.to_string()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    work(&sdk.db).await;
}

async fn newest(browser: &mut Browser) -> (String, Value) {
    let list = browser.get(&format!("{ORG}/incidents?status=all")).await;
    let id = &list.page["props"]["incidents"][0]["id"];
    let path = format!("{ORG}/incidents/{}", id.as_str().unwrap());
    let page = browser.get(&path).await.page["props"].clone();
    (path, page)
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn a_new_incident_is_reported_once(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let slack = Slack::start().await;
    add(&mut ada, json!({})).await;

    send(&sdk, "harmless", "warning").await;
    assert!(slack.deliver(&db).await.is_empty());
    send(&sdk, "no answer from postgres://shop:hunter2@db", "error").await;
    send(&sdk, "no answer from postgres://shop:hunter2@db", "error").await;
    let received = slack.deliver(&db).await;
    assert_eq!(received.len(), 1);
    let (path, page) = newest(&mut ada).await;
    for part in [
        "New incident: ",
        "no answer from",
        "Payments",
        "production",
        "high",
        &format!("https://suzzai.test{path}"),
    ] {
        assert!(received[0].contains(part), "{part}: {}", received[0]);
    }
    assert!(!received[0].contains("hunter2"));
    assert_eq!(page["activity"][0]["kind"], "notification_sent");
    assert_eq!(page["activity"][0]["data"]["name"], "On call");

    ada.post(&format!("{path}/status"), json!({"status": "resolved"}))
        .await;
    send(&sdk, "no answer from postgres://shop:hunter2@db", "error").await;
    let received = slack.deliver(&db).await;
    assert_eq!(received.len(), 1);
    assert!(received[0].contains("Reopened: "));
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn a_finished_investigation_is_reported(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let slack = Slack::start().await;
    add(&mut ada, json!({"on_opened": false})).await;
    add(
        &mut ada,
        json!({"name": "Not me", "on_investigated": false}),
    )
    .await;
    send(&sdk, "boom", "error").await;
    slack.deliver(&db).await;

    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO investigations (organization_id, incident_id, trigger, status)
         SELECT organization_id, id, 'opened', 'running' FROM incidents RETURNING id",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let analysis = json!({
        "summary": "Payments fail.", "severity": "high",
        "probable_cause": {"description": "The database is down", "confidence": 0.6},
        "evidence": [], "affected_components": [], "limitations": [],
        "recommended_actions": [{"description": "Start the database", "risk": "low"}],
    });
    let analysis = serde_json::from_value(analysis).unwrap();
    // Reporting it twice, as a repeated job would, must not notify twice.
    for _ in 0..2 {
        let done = suzzai_db::investigations::complete(&db, id, &analysis, "m", Default::default());
        done.await.unwrap();
    }
    let received = slack.deliver(&db).await;
    assert_eq!(received.len(), 1);
    for part in [
        "Investigated: ",
        "The database is down",
        "1. Start the database",
    ] {
        assert!(received[0].contains(part), "{part}");
    }
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn destinations_choose_what_they_hear_about(db: PgPool) {
    let (mut ada, app, sdk) = set_up(&db).await;
    let other = ada
        .post(ORG, json!({"name": "Other", "framework": "node"}))
        .await
        .location;
    let id = |path: &str| path.rsplit('/').next().unwrap().to_owned();
    for (name, wants, changes) in [
        ("everything", true, json!({"min_severity": "informational"})),
        ("this app", true, json!({"application_id": id(&app)})),
        (
            "this environment",
            true,
            json!({"environment": "production"}),
        ),
        ("critical", false, json!({"min_severity": "critical"})),
        ("other app", false, json!({"application_id": id(&other)})),
        ("staging", false, json!({"environment": "staging"})),
        ("paused", false, json!({"on_opened": false})),
    ] {
        run(&db, "DELETE FROM destinations").await;
        run(&db, "DELETE FROM issues").await;
        let mut changes = changes;
        changes["name"] = json!(name);
        add(&mut ada, changes).await;
        send(&sdk, "boom", "error").await;
        let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(waiting == 1, wants, "{name}");
    }
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn delivery_is_retried_and_problems_are_shown(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let slack = Slack::start().await;
    add(&mut ada, json!({})).await;
    for (statuses, attempts, status) in [
        (vec![200, 503, 429], 3, "sent"),
        (vec![404], 1, "failed"),
        (vec![503; 10], 10, "failed"),
    ] {
        run(&db, "DELETE FROM issues").await;
        *slack.statuses.lock().unwrap() = statuses.clone();
        send(&sdk, "boom", "error").await;
        assert_eq!(slack.deliver(&db).await.len(), attempts, "{statuses:?}");
        let latest = settings(&mut ada).await["latest"][0].clone();
        assert_eq!(latest["status"], status, "{statuses:?}");
        assert_eq!(latest["attempts"], attempts);
        assert_eq!(latest["error"].is_null(), status == "sent");
        // The incident exists whatever happens to its notifications.
        let (_, page) = newest(&mut ada).await;
        assert_eq!(page["incident"]["status"], "open");
        let kind = format!("notification_{status}");
        assert_eq!(page["activity"][0]["kind"], kind);
    }
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn destinations_can_be_managed_without_revealing_the_webhook(db: PgPool) {
    let (mut ada, app, _) = set_up(&db).await;
    let slack = Slack::start().await;
    let wrong = json!({"name": " ", "webhook": "https://evil.test/services/x"});
    let errors = ada.errors(DESTINATIONS, destination(wrong)).await;
    assert_eq!(errors.as_object().unwrap().len(), 2, "{errors}");
    let wrong = json!({"channel": "email", "email": "nobody"});
    let errors = ada.errors(DESTINATIONS, destination(wrong)).await;
    assert_eq!(errors["email"], "Enter a valid email address.");

    add(&mut ada, json!({})).await;
    let taken = json!({"name": "ON CALL"});
    let errors = ada.errors(DESTINATIONS, destination(taken)).await;
    assert_eq!(errors["name"], "This name is already used.");
    let page = settings(&mut ada).await;
    assert!(!page.to_string().contains("secret1"));
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT d::text || encode(encrypted_webhook, 'escape') FROM destinations d
         UNION ALL SELECT a::text FROM audit_logs a",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(!stored.concat().contains("secret1"));

    // An empty webhook keeps the saved one.
    let id = page["destinations"][0]["id"].as_str().unwrap();
    let path = format!("{DESTINATIONS}/{id}");
    let app_id = app.rsplit('/').next().unwrap();
    let change = json!({"name": "Shop team", "webhook": "", "application_id": app_id});
    ada.post(&path, destination(change)).await;
    let page = settings(&mut ada).await;
    assert_eq!(page["destinations"][0]["name"], "Shop team");
    assert_eq!(page["destinations"][0]["application"], "Payments");
    // Clicking twice sends one test.
    ada.post(&format!("{path}/test"), json!({})).await;
    ada.post(&format!("{path}/test"), json!({})).await;
    let received = slack.deliver(&db).await;
    assert_eq!(received.len(), 1);
    assert!(received[0].contains("Test from suzzai"));

    ada.send("DELETE", &path, Value::Null).await;
    let page = settings(&mut ada).await;
    assert_eq!(page["destinations"], json!([]));
    assert_eq!(page["latest"], json!([]));

    for i in 0..20 {
        add(&mut ada, json!({"name": format!("d{i}")})).await;
    }
    let errors = ada.errors(DESTINATIONS, destination(json!({}))).await;
    assert!(errors["form"].as_str().unwrap().contains("20"));
}

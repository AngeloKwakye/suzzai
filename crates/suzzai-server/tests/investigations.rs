#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use common::{Browser, EVENTS, Sdk, event, join, set_up, work, worker};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_core::vault::Vault;
use suzzai_db::jobs::Lane;

const ORG: &str = "/orgs/ada-inc";
const KEY: &str = "test-key-0123456789";

/// An AI provider that gives prepared replies, then good ones.
#[derive(Clone, Default)]
struct Model {
    url: String,
    replies: Arc<Mutex<Vec<(u16, String)>>>,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl Model {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let model = Self {
            url: format!("http://{}/v1", listener.local_addr().unwrap()),
            ..Self::default()
        };
        let app = Router::new()
            .route("/v1/chat/completions", post(Self::reply))
            .with_state(model.clone());
        tokio::spawn(async { axum::serve(listener, app).await });
        model
    }

    async fn reply(
        State(model): State<Self>,
        Json(request): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        model.requests.lock().unwrap().push(request);
        let mut replies = model.replies.lock().unwrap();
        let (status, content) = if replies.is_empty() {
            (200, answer("E1"))
        } else {
            replies.remove(0)
        };
        let body = json!({
            "model": "tiny-1",
            "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 100, "completion_tokens": 10},
            "error": {"message": "from the provider"},
        });
        (StatusCode::from_u16(status).unwrap(), Json(body))
    }

    fn will_reply(&self, replies: &[(u16, &str)]) {
        let replies = replies.iter().map(|(s, text)| (*s, (*text).to_owned()));
        self.replies.lock().unwrap().extend(replies);
    }

    fn asked(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

fn answer(evidence: &str) -> String {
    json!({
        "summary": "Payments fail.",
        "severity": "critical",
        "probable_cause": {"description": "The database is down", "confidence": 0.6},
        "evidence": [{"event_id": evidence, "explanation": "It could not connect"}],
        "affected_components": ["payments"],
        "recommended_actions": [{"description": "Start the database", "risk": "low"}],
        "limitations": ["No access to the source code"],
    })
    .to_string()
}

fn settings(model: &Model) -> Value {
    json!({
        "provider": "openai_compatible", "model": "tiny", "base_url": model.url,
        "api_key": KEY, "automatic": true, "daily_limit": 50,
    })
}

async fn save(browser: &mut Browser, settings: Value) {
    let reply = browser.post(&format!("{ORG}/ai"), settings).await;
    assert_eq!(reply.location, format!("{ORG}/ai"));
}

async fn send(sdk: &Sdk, message: &str, severity: &str) {
    let mut event = event(message);
    event["severity"] = json!(severity);
    let (status, ..) = sdk.send(EVENTS, event.to_string()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    work(&sdk.db).await;
}

/// Carries out every investigation, including attempts that wait for later.
async fn investigate(db: &PgPool) {
    let worker = worker(db);
    while worker.run_next(Lane::Investigations).await.unwrap() {
        run(db, "UPDATE jobs SET run_at = now()").await;
    }
}

async fn run(db: &PgPool, sql: &'static str) {
    sqlx::query(sql).execute(db).await.unwrap();
}

/// The path of the newest incident, and its page.
async fn newest(browser: &mut Browser) -> (String, Value) {
    let list = browser.get(&format!("{ORG}/incidents?status=all")).await;
    let id = &list.page["props"]["incidents"][0]["id"];
    let path = format!("{ORG}/incidents/{}", id.as_str().unwrap());
    let page = browser.get(&path).await.page["props"].clone();
    (path, page)
}

/// The triggers and statuses of an incident's investigations, newest first.
async fn investigations(browser: &mut Browser) -> Vec<(String, String)> {
    let (_, page) = newest(browser).await;
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let all = page["investigations"].as_array().unwrap().iter();
    all.map(|i| (text(&i["trigger"]), text(&i["status"])))
        .collect()
}

fn is(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |(a, b): &(&str, &str)| ((*a).to_owned(), (*b).to_owned());
    expected.iter().map(owned).collect()
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn a_new_incident_gets_an_investigation_that_cites_its_evidence(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let model = Model::start().await;
    save(&mut ada, settings(&model)).await;

    send(&sdk, "unrelated", "warning").await;
    assert_eq!(model.asked(), 0);
    model.will_reply(&[(200, &answer("E2"))]);
    send(&sdk, "no answer from postgres://shop:hunter2@db", "error").await;
    assert_eq!(investigations(&mut ada).await, is(&[("opened", "queued")]));
    investigate(&db).await;

    let (_, page) = newest(&mut ada).await;
    let investigation = &page["investigations"][0];
    assert_eq!(investigation["status"], "completed");
    assert_eq!(investigation["model"], "tiny-1");
    assert_eq!(investigation["result"]["summary"], "Payments fail.");
    // E2 is the other issue, because E1 is the incident's only event.
    let cited = &investigation["result"]["evidence"][0]["event_id"];
    let title: String = sqlx::query_scalar("SELECT title FROM events WHERE id::text = $1")
        .bind(cited.as_str())
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(title.ends_with("unrelated"), "{title}");
    assert_eq!(investigation["available_events"], json!([cited]));
    assert_eq!(page["activity"][0]["kind"], "investigation_completed");
    // The model's opinion changes nothing.
    assert_eq!(page["incident"]["severity"], "high");
    assert_eq!(page["incident"]["status"], "open");

    let request = model.requests.lock().unwrap()[0].to_string();
    assert!(request.contains("no answer from"));
    assert!(!request.contains("hunter2"));
    let usage = ada.get(&format!("{ORG}/ai")).await.page["props"]["usage"].clone();
    let expected = json!({"today": 1, "input_tokens": 100, "output_tokens": 10});
    assert_eq!(usage, expected);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn temporary_problems_are_retried_and_others_are_explained(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let model = Model::start().await;
    save(&mut ada, settings(&model)).await;

    let good = answer("E1");
    let uncited = answer("E9");
    for (replies, asked, status, error) in [
        (
            vec![(503, ""), (429, ""), (200, &*good)],
            3,
            "completed",
            "",
        ),
        (vec![(401, "")], 1, "failed", "rejected the API key"),
        (vec![(200, "Sure!"), (200, &*good)], 2, "completed", ""),
        (
            vec![(200, &*uncited), (200, "{}")],
            2,
            "failed",
            "can't be used",
        ),
        (vec![(500, ""); 6], 6, "failed", "from the provider"),
    ] {
        run(&db, "DELETE FROM issues").await;
        model.requests.lock().unwrap().clear();
        model.will_reply(&replies);
        send(&sdk, "boom", "error").await;
        investigate(&db).await;
        assert_eq!(model.asked(), asked, "{replies:?}");
        let (_, page) = newest(&mut ada).await;
        let investigation = &page["investigations"][0];
        assert_eq!(investigation["status"], status, "{replies:?}");
        let shown = investigation["error"].as_str().unwrap_or_default();
        assert!(shown.contains(error), "{shown}");
    }
    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(waiting, 0);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn only_new_evidence_starts_another_investigation(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let model = Model::start().await;
    save(&mut ada, settings(&model)).await;
    let an_hour_later = "UPDATE investigations SET created_at = created_at - interval '61 minutes'";

    send(&sdk, "boom", "error").await;
    investigate(&db).await;
    run(&db, an_hour_later).await;
    send(&sdk, "boom", "error").await;
    let first = ("opened", "completed");
    assert_eq!(investigations(&mut ada).await, is(&[first]));

    // The first critical event is news. The second is not.
    send(&sdk, "boom", "critical").await;
    investigate(&db).await;
    run(&db, an_hour_later).await;
    send(&sdk, "boom", "critical").await;
    let second = ("critical", "completed");
    assert_eq!(investigations(&mut ada).await, is(&[second, first]));

    // So is a problem that returns, but not again within the hour.
    let (path, _) = newest(&mut ada).await;
    for _ in 0..2 {
        let status = format!("{path}/status");
        ada.post(&status, json!({"status": "resolved", "note": "More disk"}))
            .await;
        send(&sdk, "boom", "error").await;
        investigate(&db).await;
    }
    let third = ("reopened", "completed");
    assert_eq!(investigations(&mut ada).await, is(&[third, second, first]));
    let request = model.requests.lock().unwrap()[2].to_string();
    assert!(request.contains("More disk"));
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn people_can_ask_for_investigations_within_the_limits(db: PgPool) {
    let (mut ada, app, sdk) = set_up(&db).await;
    let (mut bob, _) = join(&db, &mut ada, ORG, "bob", "member").await;
    let model = Model::start().await;
    send(&sdk, "boom", "error").await;
    let (path, page) = newest(&mut bob).await;
    assert_eq!(page["hasAi"], false);
    let ask = format!("{path}/investigations");
    let refusal = async |browser: &mut Browser| {
        let errors = browser.errors(&ask, json!({})).await;
        errors["investigation"].as_str().unwrap().to_owned()
    };
    assert!(refusal(&mut bob).await.contains("not set up"));

    let mut settings = settings(&model);
    settings["automatic"] = json!(false);
    settings["daily_limit"] = json!(2);
    save(&mut ada, settings).await;
    send(&sdk, "another", "error").await;
    assert_eq!(investigations(&mut ada).await, is(&[]));

    // A second request joins the one that is already waiting.
    assert_eq!(bob.post(&ask, json!({})).await.location, path);
    assert_eq!(bob.post(&ask, json!({})).await.location, path);
    investigate(&db).await;
    assert_eq!(model.asked(), 1);
    let page = bob.get(&path).await.page["props"].clone();
    assert_eq!(page["investigations"][0]["requested_by"], "bob");
    let kinds: Vec<_> = page["activity"].as_array().unwrap().iter().collect();
    assert_eq!(kinds[1]["kind"], "investigation_requested");

    // AI can be turned off for the environment, even while a request waits.
    bob.post(&ask, json!({})).await;
    let page = ada.get(&app).await.page;
    let environment = page["props"]["environments"][0]["id"].clone();
    let toggle = format!("{app}/environments/{}/ai", environment.as_str().unwrap());
    ada.post(&toggle, json!({"enabled": false})).await;
    investigate(&db).await;
    assert_eq!(model.asked(), 1);
    let page = bob.get(&path).await.page["props"].clone();
    assert_eq!(page["investigations"][0]["status"], "failed");
    assert!(refusal(&mut bob).await.contains("turned off"));
    ada.post(&toggle, json!({"enabled": true})).await;
    assert!(refusal(&mut bob).await.contains("limit"));
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn investigations_need_events_and_a_readable_key(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let model = Model::start().await;
    save(&mut ada, settings(&model)).await;
    send(&sdk, "boom", "error").await;
    let mut other = worker(&db);
    other.vault = Some(Vault::new([8; 32]));
    assert!(other.run_next(Lane::Investigations).await.unwrap());
    let (path, page) = newest(&mut ada).await;
    let error = page["investigations"][0]["error"].as_str().unwrap();
    assert!(error.contains("SUZZAI_ENCRYPTION_KEY"));

    run(&db, "DELETE FROM events").await;
    ada.post(&format!("{path}/investigations"), json!({})).await;
    investigate(&db).await;
    let (_, page) = newest(&mut ada).await;
    let error = page["investigations"][0]["error"].as_str().unwrap();
    assert!(error.contains("deleted"));
    assert_eq!(model.asked(), 0);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn provider_keys_stay_secret(db: PgPool) {
    let (mut ada, ..) = set_up(&db).await;
    let page = format!("{ORG}/ai");
    let form = |changes: Value| {
        let mut form = json!({
            "provider": "anthropic", "model": "claude-opus-5-6", "base_url": "",
            "api_key": "", "automatic": true, "daily_limit": 5,
        });
        for (name, value) in changes.as_object().unwrap() {
            form[name] = value.clone();
        }
        form
    };
    let invalid = json!({"model": " ", "daily_limit": 0});
    let errors = ada.errors(&page, form(invalid)).await;
    assert_eq!(errors.as_object().unwrap().len(), 2, "{errors}");
    assert_eq!(
        ada.errors(&page, form(json!({}))).await["api_key"],
        "Enter an API key."
    );

    save(&mut ada, form(json!({"api_key": KEY}))).await;
    let reply = ada.get(&page).await;
    assert_eq!(reply.page["props"]["settings"]["key_hint"], "6789");
    assert!(!reply.page.to_string().contains(KEY));
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT p::text || encode(encrypted_key, 'escape') FROM ai_providers p
         UNION ALL SELECT a::text FROM audit_logs a",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(!stored.concat().contains(KEY));

    // The key is kept with its provider, but never sent anywhere else.
    save(&mut ada, form(json!({"model": "claude-haiku-5-5"}))).await;
    let hint = async |browser: &mut Browser| {
        browser.get(&page).await.page["props"]["settings"]["key_hint"].clone()
    };
    assert_eq!(hint(&mut ada).await, "6789");
    let openai = form(json!({"provider": "openai"}));
    assert_eq!(
        ada.errors(&page, openai).await["api_key"],
        "Enter an API key."
    );
    let elsewhere = json!({"provider": "openai_compatible", "base_url": "http://evil.test/v1"});
    save(&mut ada, form(elsewhere)).await;
    assert_eq!(hint(&mut ada).await, Value::Null);

    assert_eq!(ada.send("DELETE", &page, Value::Null).await.location, page);
    let reply = ada.get(&page).await;
    assert_eq!(reply.page["props"]["settings"], Value::Null);
}

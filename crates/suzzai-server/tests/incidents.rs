#![allow(clippy::unwrap_used)]

mod common;

use axum::http::StatusCode;
use common::{BATCH, Browser, EVENTS, Sdk, event, join, owner, set_up};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_db::cleanup;
use suzzai_server::worker;

const REOPEN_DAYS: u32 = 7;
const ORG: &str = "/orgs/ada-inc";

async fn send(sdk: &Sdk, message: &str) {
    send_with(sdk, message, "error").await;
}

async fn send_with(sdk: &Sdk, message: &str, severity: &str) {
    let mut event = event(message);
    event["severity"] = json!(severity);
    let (status, ..) = sdk.send(EVENTS, event.to_string()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    work(&sdk.db).await;
}

async fn work(db: &PgPool) {
    while worker::run_next(db, REOPEN_DAYS).await.unwrap() {}
}

/// The incidents that match a search, as `status title`.
async fn list(browser: &mut Browser, query: &str) -> Vec<String> {
    let page = browser.get(&format!("{ORG}/incidents{query}")).await.page;
    let incidents = page["props"]["incidents"].as_array().unwrap().clone();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    incidents
        .iter()
        .map(|i| format!("{} {}", text(&i["status"]), text(&i["title"])))
        .collect()
}

/// The path of the newest incident.
async fn newest(browser: &mut Browser) -> String {
    let page = browser
        .get(&format!("{ORG}/incidents?status=all"))
        .await
        .page;
    let id = &page["props"]["incidents"][0]["id"];
    format!("{ORG}/incidents/{}", id.as_str().unwrap())
}

async fn set(browser: &mut Browser, incident: &str, status: &str) -> String {
    let path = format!("{incident}/status");
    browser
        .post(&path, json!({"status": status}))
        .await
        .location
}

async fn props(browser: &mut Browser, path: &str) -> Value {
    browser.get(path).await.page["props"].clone()
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn repeated_errors_become_one_issue_with_one_incident(db: PgPool) {
    let (mut ada, app, sdk) = set_up(&db).await;
    let mut events: Vec<_> = (0..20).map(|i| event(&format!("no user {i}"))).collect();
    events.push(event("something else"));
    sdk.send(BATCH, json!({ "events": events }).to_string())
        .await;
    // Several workers at once must not create it twice or miscount.
    tokio::join!(work(&db), work(&db), work(&db), work(&db));

    let issues = props(&mut ada, &format!("{app}/issues")).await["issues"].clone();
    let mut counts: Vec<_> = issues
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| issue["occurrences"].as_i64().unwrap())
        .collect();
    counts.sort_unstable();
    assert_eq!(counts, [1, 20]);
    assert_eq!(list(&mut ada, "").await.len(), 2);

    let repeated = issues
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["occurrences"] == 20);
    let id = repeated.unwrap()["id"].as_str().unwrap().to_owned();
    let events = props(&mut ada, &format!("{app}/events?issue={id}")).await["events"].clone();
    assert_eq!(events.as_array().unwrap().len(), 20);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn only_serious_events_open_incidents(db: PgPool) {
    let (mut ada, app, sdk) = set_up(&db).await;
    send_with(&sdk, "slow", "warning").await;
    assert!(list(&mut ada, "?status=all").await.is_empty());
    let issues = props(&mut ada, &format!("{app}/issues")).await["issues"].clone();
    assert_eq!(issues[0]["incident_id"], Value::Null);

    send_with(&sdk, "slow", "critical").await;
    assert_eq!(list(&mut ada, "?severity=critical").await.len(), 1);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn people_can_assign_and_resolve_an_incident(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let (mut bob, bob_id) = join(&db, &mut ada, ORG, "bob", "member").await;
    send(&sdk, "boom").await;
    let incident = newest(&mut ada).await;

    // Any member can handle incidents.
    let assignee = format!("{incident}/assignee");
    bob.post(&assignee, json!({"assignee_id": bob_id})).await;
    assert_eq!(list(&mut bob, "?mine=true").await.len(), 1);
    assert!(list(&mut ada, "?mine=true").await.is_empty());
    bob.post(&format!("{incident}/severity"), json!({"severity": "low"}))
        .await;
    assert_eq!(set(&mut bob, &incident, "acknowledged").await, incident);
    bob.post(
        &format!("{incident}/status"),
        json!({"status": "resolved", "note": " Rolled back.\nAll good. "}),
    )
    .await;

    let page = props(&mut ada, &incident).await;
    assert_eq!(page["incident"]["status"], "resolved");
    assert_eq!(page["incident"]["severity"], "low");
    assert_eq!(page["nextStatuses"], json!(["open"]));
    assert_eq!(
        page["latestEvent"]["payload"]["exception"]["message"],
        "boom"
    );
    let timeline: Vec<_> = page["activity"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["kind"].as_str().unwrap(), a["actor"].as_str()))
        .collect();
    assert_eq!(
        timeline,
        [
            ("status_changed", Some("bob")),
            ("status_changed", Some("bob")),
            ("severity_changed", Some("bob")),
            ("assigned", Some("bob")),
            ("opened", None),
        ]
    );
    assert_eq!(
        page["activity"][0]["data"],
        json!({"from": "acknowledged", "to": "resolved", "note": "Rolled back.\nAll good."})
    );
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action LIKE 'incident.%'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(audited, 4);

    // Someone who leaves is no longer assigned, and outsiders never can be.
    ada.send("DELETE", &format!("{ORG}/members/{bob_id}"), Value::Null)
        .await;
    let page = props(&mut ada, &incident).await;
    assert_eq!(page["incident"]["assignee_id"], Value::Null);
    let (mut eve, _) = owner(&db, "eve").await;
    let eve_id = props(&mut eve, "/account").await["user"]["id"].clone();
    for outsider in [json!(bob_id), eve_id] {
        let reply = ada.post(&assignee, json!({"assignee_id": outsider})).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND);
    }
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn impossible_changes_are_refused(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    send(&sdk, "boom").await;
    let incident = newest(&mut ada).await;
    let status = format!("{incident}/status");
    let errors = ada.errors(&status, json!({"status": "open"})).await;
    assert!(errors["form"].is_string());
    let long = json!({"status": "resolved", "note": "x".repeat(2001)});
    assert!(ada.errors(&status, long).await["note"].is_string());
    let reply = ada.post(&status, json!({"status": "nonsense"})).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(list(&mut ada, "").await, ["open TypeError: boom"]);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn a_problem_that_returns_reopens_its_incident_or_opens_another(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    send(&sdk, "boom").await;
    let first = newest(&mut ada).await;

    // An event received before the resolution but processed after it.
    sdk.send(EVENTS, event("boom").to_string()).await;
    set(&mut ada, &first, "resolved").await;
    work(&db).await;
    assert_eq!(
        list(&mut ada, "?status=all").await,
        ["resolved TypeError: boom"]
    );

    send(&sdk, "boom").await;
    let page = props(&mut ada, &first).await;
    assert_eq!(page["incident"]["status"], "open");
    assert_eq!(page["activity"][0]["kind"], "reopened");
    assert_eq!(page["activity"][0]["actor"], Value::Null);

    // Past the window, the old incident stays as it was.
    set(&mut ada, &first, "resolved").await;
    sqlx::query("UPDATE incidents SET resolved_at = now() - interval '8 days'")
        .execute(&db)
        .await
        .unwrap();
    send(&sdk, "boom").await;
    let mut all = list(&mut ada, "?status=all").await;
    all.sort();
    assert_eq!(all, ["open TypeError: boom", "resolved TypeError: boom"]);

    // Only one incident per issue can be unresolved.
    let errors = ada
        .errors(&format!("{first}/status"), json!({"status": "open"}))
        .await;
    assert!(errors["form"].is_string());

    // Ignored problems stay quiet.
    let second = newest(&mut ada).await;
    assert_ne!(first, second);
    set(&mut ada, &second, "ignored").await;
    send(&sdk, "boom").await;
    assert!(list(&mut ada, "").await.is_empty());
    assert_eq!(list(&mut ada, "?status=ignored").await.len(), 1);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn incidents_can_be_searched_and_paged(db: PgPool) {
    let (mut ada, _, sdk) = set_up(&db).await;
    let names: Vec<_> = (0..60)
        .map(|i| {
            let letters = [b'a' + i / 26, b'a' + i % 26];
            String::from_utf8(letters.to_vec()).unwrap()
        })
        .collect();
    let events: Vec<_> = names.iter().map(|n| event(&format!("100% {n}"))).collect();
    sdk.send(BATCH, json!({ "events": events }).to_string())
        .await;
    work(&db).await;

    let first = props(&mut ada, &format!("{ORG}/incidents")).await;
    assert_eq!(first["incidents"].as_array().unwrap().len(), 50);
    assert_eq!(first["more"], true);
    let last = first["incidents"][49]["id"].as_str().unwrap();
    assert_eq!(list(&mut ada, &format!("?before={last}")).await.len(), 10);

    // Percent signs and underscores are ordinary text here.
    assert_eq!(list(&mut ada, "?q=100%25%20AB").await.len(), 1);
    assert_eq!(list(&mut ada, "?q=payments").await.len(), 50);
    assert!(list(&mut ada, "?q=1_0").await.is_empty());
    assert!(list(&mut ada, "?q=%00nothing").await.is_empty());
    let reply = ada.get(&format!("{ORG}/incidents?status=nonsense")).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn incidents_outlive_their_events(db: PgPool) {
    let (mut ada, app, sdk) = set_up(&db).await;
    send(&sdk, "boom").await;
    send_with(&sdk, "slow", "warning").await;
    sqlx::query("UPDATE events SET received_at = now() - interval '31 days'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE issues SET last_seen_at = now() - interval '31 days'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(cleanup::run(&db, 30).await.unwrap(), 2);

    let incident = newest(&mut ada).await;
    let page = props(&mut ada, &incident).await;
    assert_eq!(page["incident"]["title"], "TypeError: boom");
    assert_eq!(page["latestEvent"], Value::Null);
    let issues = props(&mut ada, &format!("{app}/issues")).await["issues"].clone();
    assert_eq!(issues.as_array().unwrap().len(), 1);
}

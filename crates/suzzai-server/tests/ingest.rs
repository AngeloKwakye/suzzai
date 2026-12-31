#![allow(clippy::unwrap_used)]

mod common;

use axum::http::{StatusCode, header};
use common::{BATCH, EVENTS, event, set_up, worker};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_db::{cleanup, jobs::Lane};

async fn count(db: &PgPool, table: &'static str) -> i64 {
    let sql = match table {
        "events" => "SELECT count(*) FROM events",
        _ => "SELECT count(*) FROM jobs",
    };
    sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn an_event_is_received_processed_and_shown_without_secrets(db: PgPool) {
    let (mut ada, app, sdk) = set_up(&db).await;
    let mut sent = event("login failed for postgres://app:hunter2@db/shop");
    // Claims to belong elsewhere are ignored: the key decides.
    sent["project_id"] = json!("someone-else");
    let (status, _, body) = sdk.send(EVENTS, sent.to_string()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(
        body,
        json!({"accepted": 1, "duplicates": 0, "rejected": []})
    );

    assert!(worker(&db).run_next(Lane::Events).await.unwrap());
    assert!(!worker(&db).run_next(Lane::Events).await.unwrap());
    let environment = &ada.get(&app).await.page["props"]["environments"][0];
    assert!(environment["last_event_at"].is_string());

    let page = ada.get(&format!("{app}/events")).await.page;
    let listed = &page["props"]["events"][0];
    assert_eq!(listed["environment"], "production");
    let id = listed["id"].as_str().unwrap();
    let page = ada.get(&format!("{app}/events/{id}")).await.page;
    let payload = &page["props"]["event"]["payload"];
    assert_eq!(payload["exception"]["type"], "TypeError");

    let stored: String = sqlx::query_scalar("SELECT string_agg(e::text, '') FROM events e")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(stored.contains("postgres://app:[redacted]@db"));
    assert!(!stored.contains("hunter2") && !stored.contains("someone-else"));
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn sending_again_stores_nothing_and_bad_events_do_not_block_good_ones(db: PgPool) {
    let (_, _, sdk) = set_up(&db).await;
    let (first, second) = (event("a"), event("b"));
    let batch = json!({"events": [first, {"type": "nonsense"}, second, first]}).to_string();
    let (status, _, body) = sdk.send(BATCH, batch.clone()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(
        (&body["accepted"], &body["duplicates"]),
        (&json!(2), &json!(1))
    );
    assert_eq!(body["rejected"][0]["index"], 1);

    let (_, _, body) = sdk.send(BATCH, batch).await;
    assert_eq!(
        (&body["accepted"], &body["duplicates"]),
        (&json!(0), &json!(3))
    );
    assert_eq!(
        (count(&db, "events").await, count(&db, "jobs").await),
        (2, 2)
    );
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn bad_requests_are_refused_with_a_clear_status(db: PgPool) {
    let (mut ada, app, mut sdk) = set_up(&db).await;
    let too_big = json!({"events": ["x".repeat(1 << 20)]}).to_string();
    let too_many = json!({"events": vec![0; 101]}).to_string();
    for (path, body, expected) in [
        (EVENTS, "not json".to_owned(), StatusCode::BAD_REQUEST),
        (
            EVENTS,
            json!({"a": 1}).to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (BATCH, event("x").to_string(), StatusCode::BAD_REQUEST),
        (BATCH, too_many, StatusCode::BAD_REQUEST),
        (BATCH, too_big, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        assert_eq!(sdk.send(path, body).await.0, expected);
    }
    let mut large = event("x");
    large["padding"] = json!("x".repeat(257 * 1024));
    let (_, _, body) = sdk
        .send(BATCH, json!({"events": [large]}).to_string())
        .await;
    assert_eq!(body["rejected"][0]["message"], "is larger than 256 KB");

    let page = ada.get(&app).await.page;
    let key = page["props"]["environments"][0]["keys"][0]["id"].clone();
    let path = format!("{app}/keys/{}", key.as_str().unwrap());
    ada.send("DELETE", &path, Value::Null).await;
    let (status, _, body) = sdk.send(EVENTS, event("x").to_string()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "invalid_key");
    sdk.key = String::new();
    let (status, ..) = sdk.send(EVENTS, event("x").to_string()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(count(&db, "events").await, 0);
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn each_environment_has_a_rate_limit(db: PgPool) {
    let (_, _, mut sdk) = set_up(&db).await;
    sdk.settings.events_per_minute = 3;
    let batch = |n| json!({"events": (0..n).map(|_| event("x")).collect::<Vec<_>>()}).to_string();
    assert_eq!(sdk.send(BATCH, batch(3)).await.0, StatusCode::ACCEPTED);
    let (status, headers, _) = sdk.send(BATCH, batch(1)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(headers[header::RETRY_AFTER], "60");
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn jobs_survive_crashes_and_give_up_eventually(db: PgPool) {
    let (_, _, sdk) = set_up(&db).await;
    sdk.send(EVENTS, event("x").to_string()).await;

    // A worker takes the job and dies. Nobody else gets it until its lock ends.
    assert!(
        suzzai_db::jobs::claim(&db, Lane::Events)
            .await
            .unwrap()
            .is_some()
    );
    assert!(!worker(&db).run_next(Lane::Events).await.unwrap());
    sqlx::query("UPDATE jobs SET locked_until = now()")
        .execute(&db)
        .await
        .unwrap();
    assert!(worker(&db).run_next(Lane::Events).await.unwrap());
    assert_eq!(count(&db, "jobs").await, 0);

    // A job this version can't do is retried, then kept as failed.
    sqlx::query("INSERT INTO jobs (kind, payload) VALUES ('from_the_future', '{}')")
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..10 {
        assert!(worker(&db).run_next(Lane::Events).await.unwrap());
        assert!(
            !worker(&db).run_next(Lane::Events).await.unwrap(),
            "waits before trying again"
        );
        sqlx::query("UPDATE jobs SET run_at = now()")
            .execute(&db)
            .await
            .unwrap();
    }
    assert!(!worker(&db).run_next(Lane::Events).await.unwrap());
    let error: String =
        sqlx::query_scalar("SELECT last_error FROM jobs WHERE failed_at IS NOT NULL")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(error.contains("from_the_future"));
}

#[sqlx::test(migrations = "../suzzai-db/migrations")]
async fn events_are_paged_and_deleted_when_old(db: PgPool) {
    let (mut ada, app, sdk) = set_up(&db).await;
    let events: Vec<_> = (0..60).map(|i| event(&format!("n{i}"))).collect();
    sdk.send(BATCH, json!({ "events": events }).to_string())
        .await;

    let first = ada.get(&format!("{app}/events")).await.page["props"].clone();
    assert_eq!(
        (first["events"].as_array().unwrap().len(), &first["more"]),
        (50, &json!(true))
    );
    assert_eq!(first["events"][0]["title"], "TypeError: n59");
    let last = first["events"][49]["id"].as_str().unwrap();
    let second = ada.get(&format!("{app}/events?before={last}")).await.page["props"].clone();
    assert_eq!(
        (second["events"].as_array().unwrap().len(), &second["more"]),
        (10, &json!(false))
    );

    sqlx::query(
        "UPDATE events SET received_at = now() - interval '31 days' WHERE title LIKE '%n1%'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(cleanup::run(&db, 30).await.unwrap(), 11);
    assert_eq!(count(&db, "events").await, 49);
}

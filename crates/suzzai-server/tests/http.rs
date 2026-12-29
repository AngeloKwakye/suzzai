#![allow(clippy::unwrap_used)]

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use suzzai_server::{AppState, Settings, dashboard, healthcheck, router};
use tower::ServiceExt;

fn state(db: PgPool) -> AppState {
    AppState::new(db, dashboard::shell(), Settings::default())
}

async fn get(db: PgPool, path: &str) -> Response {
    let request = Request::get(path).body(Body::empty()).unwrap();
    router(state(db)).oneshot(request).await.unwrap()
}

async fn body(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap()
}

fn unreachable_db() -> PgPool {
    suzzai_db::connect_lazy("postgres://user:secret@127.0.0.1:1/none", 1).unwrap()
}

#[tokio::test]
async fn stays_live_but_not_ready_without_a_database() {
    let live = get(unreachable_db(), "/api/v1/health/live").await;
    assert_eq!(live.status(), StatusCode::OK);

    let ready = get(unreachable_db(), "/api/v1/health/ready").await;
    assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body(ready).await, json!({"status": "database_unavailable"}));
}

#[sqlx::test(migrations = false)]
async fn is_not_ready_until_migrated(pool: PgPool) {
    let before = get(pool.clone(), "/api/v1/health/ready").await;
    assert_eq!(before.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body(before).await, json!({"status": "migrations_pending"}));

    suzzai_db::migrate(&pool).await.unwrap();
    let after = get(pool, "/api/v1/health/ready").await;
    assert_eq!(after.status(), StatusCode::OK);
}

#[tokio::test]
async fn unknown_api_paths_return_json_not_the_dashboard() {
    for path in ["/api/v1/nope", "/api/v2/nope"] {
        let response = get(unreachable_db(), path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert_eq!(body(response).await["error"]["code"], "not_found", "{path}");
    }
}

#[tokio::test]
async fn unknown_pages_render_not_found() {
    let response = get(unreachable_db(), "/nope").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let html = to_bytes(response.into_body(), 65536).await.unwrap();
    assert!(String::from_utf8_lossy(&html).contains(r#""component":"Error""#));
}

#[tokio::test]
async fn missing_assets_are_not_replaced_by_the_dashboard() {
    let response = get(unreachable_db(), "/assets/missing.js").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn every_response_has_security_headers() {
    for path in ["/status", "/api/v1/health/live", "/api/v1/nope"] {
        let response = get(unreachable_db(), path).await;
        let headers = response.headers();
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff", "{path}");
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY", "{path}");
        assert!(
            headers.contains_key(header::CONTENT_SECURITY_POLICY),
            "{path}"
        );
    }
}

#[sqlx::test(migrations = false)]
async fn healthcheck_follows_readiness(pool: PgPool) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router(state(pool.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await });

    assert!(healthcheck::run(addr).await.is_err());
    suzzai_db::migrate(&pool).await.unwrap();
    healthcheck::run(addr).await.unwrap();
}

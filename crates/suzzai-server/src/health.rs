use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;
use suzzai_db::PgPool;

use crate::AppState;

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    MigrationsPending,
    DatabaseUnavailable,
}

#[derive(Serialize)]
pub struct Health {
    status: Status,
}

/// Whether the database is reachable and migrated.
pub async fn check(db: &PgPool) -> Status {
    match suzzai_db::is_ready(db).await {
        Ok(true) => Status::Ok,
        Ok(false) => Status::MigrationsPending,
        Err(error) => {
            tracing::warn!(%error, "health check could not query the database");
            Status::DatabaseUnavailable
        }
    }
}

/// The process is up. Does not touch the database.
pub async fn live() -> Json<Health> {
    Json(Health { status: Status::Ok })
}

/// The server can do useful work.
pub async fn ready(State(state): State<AppState>) -> (StatusCode, Json<Health>) {
    let status = check(&state.db).await;
    let code = if status == Status::Ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(Health { status }))
}

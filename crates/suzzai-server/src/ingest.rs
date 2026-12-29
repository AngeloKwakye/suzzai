//! Receives telemetry from SDKs.

use std::time::Duration;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequestParts, State},
    http::{StatusCode, header, request::Parts},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use suzzai_core::{secret, telemetry::Event};
use suzzai_db::{
    Error,
    applications::{KeyScope, authenticate_key},
    events, rate_limits,
};

use crate::{ApiError, AppState};

const MAX_BATCH_BYTES: usize = 1024 * 1024;
const MAX_EVENT_BYTES: usize = 256 * 1024;
const MAX_BATCH_EVENTS: usize = 100;
const RATE_WINDOW: Duration = Duration::from_secs(60);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/events", post(one))
        .route("/batch", post(batch))
        .layer(DefaultBodyLimit::max(MAX_BATCH_BYTES))
}

/// The environment that the request's SDK key belongs to.
struct IngestKey(KeyScope);

impl FromRequestParts<AppState> for IngestKey {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let key = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(ApiError::unauthorized)?;
        match authenticate_key(&state.db, &secret::hash(key.trim())).await {
            Ok(scope) => Ok(Self(scope)),
            Err(Error::NotFound) => Err(ApiError::unauthorized()),
            Err(error) => Err(error.into()),
        }
    }
}

#[derive(Serialize)]
struct Receipt {
    accepted: usize,
    /// Events that had already been received.
    duplicates: usize,
    /// Events that will never be accepted, so sending them again is useless.
    rejected: Vec<Rejection>,
}

#[derive(Serialize)]
struct Rejection {
    index: usize,
    message: String,
}

async fn one(
    State(state): State<AppState>,
    IngestKey(scope): IngestKey,
    body: Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<(StatusCode, Json<Receipt>), ApiError> {
    let event = parse(body)?;
    let receipt = receive(&state, &scope, vec![event]).await?;
    let status = if receipt.rejected.is_empty() {
        StatusCode::ACCEPTED
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    Ok((status, Json(receipt)))
}

#[derive(Deserialize)]
struct Batch {
    events: Vec<Value>,
}

async fn batch(
    State(state): State<AppState>,
    IngestKey(scope): IngestKey,
    body: Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<(StatusCode, Json<Receipt>), ApiError> {
    let Batch { events } = parse(body)?;
    if events.len() > MAX_BATCH_EVENTS {
        return Err(ApiError::bad_request("Send at most 100 events at a time."));
    }
    let receipt = receive(&state, &scope, events).await?;
    Ok((StatusCode::ACCEPTED, Json(receipt)))
}

fn parse<T: serde::de::DeserializeOwned>(
    body: Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<T, ApiError> {
    let body = body.map_err(|_| ApiError::too_large())?;
    serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("The request body is not in the expected format."))
}

async fn receive(
    state: &AppState,
    scope: &KeyScope,
    values: Vec<Value>,
) -> Result<Receipt, ApiError> {
    let limit = state.settings.events_per_minute;
    let key = format!("ingest:{}", scope.environment_id);
    let cost = i32::try_from(values.len()).unwrap_or(i32::MAX);
    if !rate_limits::hit(&state.db, &key, cost, limit, RATE_WINDOW).await? {
        return Err(ApiError::too_many_requests());
    }

    let mut events = Vec::with_capacity(values.len());
    let mut rejected = Vec::new();
    for (index, value) in values.into_iter().enumerate() {
        let parsed = if value.to_string().len() > MAX_EVENT_BYTES {
            Err("is larger than 256 KB".to_owned())
        } else {
            Event::parse(value)
        };
        match parsed {
            Ok(event) => events.push(event),
            Err(message) => rejected.push(Rejection { index, message }),
        }
    }
    let accepted = events::insert(&state.db, scope, &events).await?;
    Ok(Receipt {
        accepted,
        duplicates: events.len() - accepted,
        rejected,
    })
}

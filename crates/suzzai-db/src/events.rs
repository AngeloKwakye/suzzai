use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, types::Json};
use suzzai_core::{incident::Severity, telemetry::Event};
use uuid::Uuid;

use crate::{
    Membership, Result,
    applications::KeyScope,
    incidents, issues,
    jobs::{self, Work},
};

const PAGE_SIZE: i64 = 50;

/// Stores events with the jobs that process them, all or nothing. Returns how
/// many were new; the rest had been sent before.
pub async fn insert(pool: &PgPool, scope: &KeyScope, events: &[Event]) -> Result<usize> {
    let mut tx = pool.begin().await?;
    let mut added = 0;
    for event in events {
        let id = sqlx::query_scalar(
            "INSERT INTO events (organization_id, environment_id, event_id, type, severity,
                                 title, occurred_at, payload)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (environment_id, event_id) DO NOTHING RETURNING id",
        )
        .bind(scope.organization_id)
        .bind(scope.environment_id)
        .bind(event.event_id)
        .bind(event.kind.as_str())
        .bind(event.severity.as_str())
        .bind(event.title())
        .bind(event.occurred_at)
        .bind(Json(event))
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = id {
            jobs::push(&mut tx, &Work::ProcessEvent { id }).await?;
            added += 1;
        }
    }
    tx.commit().await?;
    Ok(added)
}

/// Adds an event to its issue, and opens or reopens an incident if needed.
/// Repeating it has no effect.
pub async fn process(pool: &PgPool, id: Uuid, reopen_window: TimeDelta) -> Result<()> {
    let mut tx = pool.begin().await?;
    let row: Option<(Uuid, Uuid, DateTime<Utc>, Json<Event>)> = sqlx::query_as(
        "SELECT organization_id, environment_id, received_at, payload FROM events
         WHERE id = $1 AND processed_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    // It was processed before, or its application was deleted meanwhile.
    let Some((organization_id, environment_id, received_at, Json(event))) = row else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE environments SET last_event_at = greatest(last_event_at, $2) WHERE id = $1",
    )
    .bind(environment_id)
    .bind(received_at)
    .execute(&mut *tx)
    .await?;

    let mut issue_id = None;
    if let Some(fingerprint) = event.fingerprint() {
        let issue = issues::record(
            &mut tx,
            organization_id,
            environment_id,
            fingerprint,
            &event,
            received_at,
        )
        .await?;
        issue_id = Some(issue);
        if let Some(severity) = Severity::of_event(event.severity) {
            incidents::event_received(
                &mut tx,
                organization_id,
                issue,
                severity,
                received_at,
                reopen_window,
            )
            .await?;
        }
    }
    sqlx::query("UPDATE events SET processed_at = now(), issue_id = $2 WHERE id = $1")
        .bind(id)
        .bind(issue_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Summary {
    pub id: Uuid,
    pub environment: String,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String,
    pub severity: String,
    pub title: String,
    pub received_at: DateTime<Utc>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Detail {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub summary: Summary,
    pub occurred_at: DateTime<Utc>,
    pub payload: Value,
}

/// A page of an application's events, or those of one issue, newest first, and
/// whether more follow.
pub async fn list(
    pool: &PgPool,
    org: &Membership,
    application_id: Uuid,
    issue_id: Option<Uuid>,
    before: Option<Uuid>,
) -> Result<(Vec<Summary>, bool)> {
    let mut events: Vec<Summary> = sqlx::query_as(
        "SELECT v.id, e.name AS environment, v.type, v.severity, v.title, v.received_at
         FROM environments e CROSS JOIN LATERAL (
             SELECT * FROM events
             WHERE environment_id = e.id AND ($3::uuid IS NULL OR id < $3)
               AND ($5::uuid IS NULL OR issue_id = $5)
             ORDER BY id DESC LIMIT $4
         ) v
         WHERE e.organization_id = $1 AND e.application_id = $2
         ORDER BY v.id DESC LIMIT $4",
    )
    .bind(org.organization_id)
    .bind(application_id)
    .bind(before)
    .bind(PAGE_SIZE + 1)
    .bind(issue_id)
    .fetch_all(pool)
    .await?;
    let more = events.len() as i64 > PAGE_SIZE;
    events.truncate(PAGE_SIZE as usize);
    Ok((events, more))
}

pub async fn find(
    pool: &PgPool,
    org: &Membership,
    application_id: Uuid,
    id: Uuid,
) -> Result<Detail> {
    Ok(sqlx::query_as(
        "SELECT v.id, e.name AS environment, v.type, v.severity, v.title, v.received_at,
                v.occurred_at, v.payload
         FROM events v JOIN environments e ON e.id = v.environment_id
         WHERE v.organization_id = $1 AND e.application_id = $2 AND v.id = $3",
    )
    .bind(org.organization_id)
    .bind(application_id)
    .bind(id)
    .fetch_one(pool)
    .await?)
}

/// The newest event of an issue that hasn't been deleted yet.
pub async fn latest(pool: &PgPool, org: &Membership, issue_id: Uuid) -> Result<Option<Detail>> {
    Ok(sqlx::query_as(
        "SELECT v.id, e.name AS environment, v.type, v.severity, v.title, v.received_at,
                v.occurred_at, v.payload
         FROM events v JOIN environments e ON e.id = v.environment_id
         WHERE v.organization_id = $1 AND v.issue_id = $2 ORDER BY v.id DESC LIMIT 1",
    )
    .bind(org.organization_id)
    .bind(issue_id)
    .fetch_optional(pool)
    .await?)
}

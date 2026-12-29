//! Events with the same cause.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use suzzai_core::telemetry::Event;
use uuid::Uuid;

use crate::{Membership, Result};

const PAGE_SIZE: i64 = 50;

/// Counts an event towards its issue, which is created if it is new. The issue
/// stays locked until the transaction ends, so its events are handled in turn.
pub(crate) async fn record(
    conn: &mut PgConnection,
    organization_id: Uuid,
    environment_id: Uuid,
    fingerprint: [u8; 32],
    event: &Event,
    received_at: DateTime<Utc>,
) -> Result<Uuid> {
    Ok(sqlx::query_scalar(
        "INSERT INTO issues (organization_id, environment_id, fingerprint, title,
                             first_seen_at, last_seen_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (environment_id, fingerprint) DO UPDATE
         SET occurrences = issues.occurrences + 1,
             first_seen_at = least(issues.first_seen_at, excluded.first_seen_at),
             last_seen_at = greatest(issues.last_seen_at, excluded.last_seen_at)
         RETURNING id",
    )
    .bind(organization_id)
    .bind(environment_id)
    .bind(fingerprint.as_slice())
    .bind(event.title())
    .bind(received_at)
    .fetch_one(conn)
    .await?)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Issue {
    pub id: Uuid,
    pub environment: String,
    pub title: String,
    pub occurrences: i64,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    /// The latest incident, if there was one.
    pub incident_id: Option<Uuid>,
    pub incident_status: Option<String>,
}

/// An application's issues, the most recent ones first.
pub async fn list(pool: &PgPool, org: &Membership, application_id: Uuid) -> Result<Vec<Issue>> {
    Ok(sqlx::query_as(
        "SELECT s.id, e.name AS environment, s.title, s.occurrences, s.first_seen_at,
                s.last_seen_at, i.id AS incident_id, i.status AS incident_status
         FROM issues s JOIN environments e ON e.id = s.environment_id
         LEFT JOIN LATERAL (
             SELECT id, status FROM incidents WHERE issue_id = s.id
             ORDER BY status <> 'resolved' DESC, id DESC LIMIT 1
         ) i ON true
         WHERE s.organization_id = $1 AND e.application_id = $2
         ORDER BY s.last_seen_at DESC, s.id DESC LIMIT $3",
    )
    .bind(org.organization_id)
    .bind(application_id)
    .bind(PAGE_SIZE)
    .fetch_all(pool)
    .await?)
}

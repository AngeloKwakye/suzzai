//! A queue of background jobs. A job runs at least once, so its work must be
//! safe to repeat.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use crate::Result;

const MAX_ATTEMPTS: i32 = 10;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum Work {
    ProcessEvent { id: Uuid },
    Investigate { id: Uuid },
    Notify { id: Uuid },
}

/// Which jobs to take. Investigations and notifications wait for other
/// services, so they must not hold up events or each other.
#[derive(Clone, Copy, Debug)]
pub enum Lane {
    Events,
    Investigations,
    Notifications,
}

#[derive(Debug)]
pub struct Job {
    pub id: Uuid,
    pub attempts: i32,
    /// Fails for a job from a newer version of suzzai.
    pub work: std::result::Result<Work, String>,
}

pub(crate) async fn push(conn: &mut PgConnection, work: &Work) -> Result<()> {
    sqlx::query("INSERT INTO jobs (kind, payload) SELECT j->>'kind', j->'payload' FROM (SELECT $1::jsonb AS j)")
        .bind(Json(work))
        .execute(conn)
        .await?;
    Ok(())
}

/// Takes the next due job, for up to 5 minutes.
pub async fn claim(pool: &PgPool, lane: Lane) -> Result<Option<Job>> {
    let row: Option<(Uuid, i32, serde_json::Value)> = sqlx::query_as(
        "UPDATE jobs SET attempts = attempts + 1, locked_until = now() + interval '5 minutes'
         WHERE id = (
             SELECT id FROM jobs
             WHERE failed_at IS NULL AND run_at <= now() AND $1 = CASE kind
                   WHEN 'investigate' THEN 'investigations'
                   WHEN 'notify' THEN 'notifications'
                   ELSE 'events' END
               AND (locked_until IS NULL OR locked_until <= now())
             ORDER BY run_at, id LIMIT 1 FOR UPDATE SKIP LOCKED
         )
         RETURNING id, attempts, jsonb_build_object('kind', kind, 'payload', payload)",
    )
    .bind(match lane {
        Lane::Events => "events",
        Lane::Investigations => "investigations",
        Lane::Notifications => "notifications",
    })
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id, attempts, work)| Job {
        id,
        attempts,
        work: serde_json::from_value(work).map_err(|error| error.to_string()),
    }))
}

pub async fn complete(pool: &PgPool, job: &Job) -> Result<()> {
    sqlx::query("DELETE FROM jobs WHERE id = $1")
        .bind(job.id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Schedules another attempt, or gives up after ten. Returns whether it will
/// be tried again.
pub async fn retry_later(pool: &PgPool, job: &Job, error: &str) -> Result<bool> {
    let again = job.attempts < MAX_ATTEMPTS;
    sqlx::query(
        "UPDATE jobs SET locked_until = NULL, last_error = left($2, 1000),
             run_at = now() + make_interval(secs => $3),
             failed_at = CASE WHEN $4 THEN NULL ELSE now() END
         WHERE id = $1",
    )
    .bind(job.id)
    .bind(error)
    .bind(delay(job.attempts).as_secs_f64())
    .bind(again)
    .execute(pool)
    .await?;
    Ok(again)
}

/// 2, 4, 8 seconds and so on, up to an hour.
fn delay(attempts: i32) -> Duration {
    let exponent = u32::try_from(attempts).unwrap_or(0).min(12);
    Duration::from_secs(2_u64.pow(exponent).min(3600))
}

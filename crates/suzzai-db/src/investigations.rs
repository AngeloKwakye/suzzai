//! AI investigations of incidents.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, types::Json};
use suzzai_core::{
    incident::Severity,
    investigation::{Analysis, Context, OtherIssue, PROMPT_VERSION, Release, Resolution, Sample},
    report::Kind,
    telemetry::Event,
};
use uuid::Uuid;

use crate::{
    Membership, Result, incidents,
    jobs::{self, Work},
    notifications,
};

/// Why suzzai starts an investigation on its own.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Trigger {
    Opened,
    Reopened,
    /// A critical event arrived for an incident that was less serious so far.
    Critical,
}

impl Trigger {
    fn as_str(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Reopened => "reopened",
            Self::Critical => "critical",
        }
    }
}

/// Starts an investigation if the organization wants that, unless the same
/// issue was investigated within the last hour. The caller must have locked
/// the incident.
pub(crate) async fn start(
    conn: &mut PgConnection,
    organization_id: Uuid,
    incident_id: Uuid,
    trigger: Trigger,
) -> Result<()> {
    let wanted: bool = sqlx::query_scalar(
        "SELECT p.automatic AND e.ai_enabled AND NOT EXISTS (
             SELECT FROM investigations v JOIN incidents o ON o.id = v.incident_id
             WHERE o.issue_id = i.issue_id AND v.created_at > now() - interval '1 hour'
         )
         FROM incidents i
         JOIN issues s ON s.id = i.issue_id
         JOIN environments e ON e.id = s.environment_id
         JOIN ai_providers p ON p.organization_id = i.organization_id
         WHERE i.id = $1",
    )
    .bind(incident_id)
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or(false);
    if wanted {
        insert(conn, organization_id, incident_id, trigger.as_str(), None).await?;
    }
    Ok(())
}

/// Whether a critical event of this incident was already looked at.
pub(crate) async fn knows_critical(conn: &mut PgConnection, incident_id: Uuid) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT i.severity = 'critical' OR EXISTS (
             SELECT FROM investigations WHERE incident_id = i.id AND trigger = 'critical'
         ) FROM incidents i WHERE i.id = $1",
    )
    .bind(incident_id)
    .fetch_one(conn)
    .await?)
}

/// What came of an attempt to start an investigation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    Started,
    /// The organization has no AI provider.
    NotConfigured,
    /// AI is turned off for the environment.
    TurnedOff,
    AlreadyRunning,
    LimitReached,
}

pub async fn request(pool: &PgPool, org: &Membership, incident_id: Uuid) -> Result<Start> {
    let mut tx = pool.begin().await?;
    let ai_enabled: bool = sqlx::query_scalar(
        "SELECT e.ai_enabled FROM incidents i
         JOIN issues s ON s.id = i.issue_id
         JOIN environments e ON e.id = s.environment_id
         WHERE i.organization_id = $1 AND i.id = $2 FOR UPDATE OF i",
    )
    .bind(org.organization_id)
    .bind(incident_id)
    .fetch_one(&mut *tx)
    .await?;
    if !ai_enabled {
        return Ok(Start::TurnedOff);
    }
    let start = insert(
        &mut tx,
        org.organization_id,
        incident_id,
        "requested",
        Some(org.user_id),
    )
    .await?;
    if start == Start::Started {
        let kind = "investigation_requested";
        incidents::record(&mut tx, org, incident_id, kind, json!({})).await?;
        tx.commit().await?;
    }
    Ok(start)
}

async fn insert(
    conn: &mut PgConnection,
    organization_id: Uuid,
    incident_id: Uuid,
    trigger: &str,
    requested_by: Option<Uuid>,
) -> Result<Start> {
    // The lock makes others wait, so that they can't pass the limit together.
    let limit: Option<i32> = sqlx::query_scalar(
        "SELECT daily_limit FROM ai_providers WHERE organization_id = $1 FOR UPDATE",
    )
    .bind(organization_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(limit) = limit else {
        return Ok(Start::NotConfigured);
    };
    let recent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM investigations
         WHERE organization_id = $1 AND created_at > now() - interval '24 hours'",
    )
    .bind(organization_id)
    .fetch_one(&mut *conn)
    .await?;
    if recent >= limit.into() {
        return Ok(Start::LimitReached);
    }
    let id = sqlx::query_scalar(
        "INSERT INTO investigations (organization_id, incident_id, trigger, requested_by)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (incident_id) WHERE status IN ('queued', 'running') DO NOTHING
         RETURNING id",
    )
    .bind(organization_id)
    .bind(incident_id)
    .bind(trigger)
    .bind(requested_by)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(id) = id else {
        return Ok(Start::AlreadyRunning);
    };
    jobs::push(conn, &Work::Investigate { id }).await?;
    Ok(Start::Started)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Investigation {
    pub id: Uuid,
    pub trigger: String,
    pub requested_by: Option<String>,
    pub status: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// An [`Analysis`].
    pub result: Option<Value>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    /// The cited events that haven't been deleted because of their age.
    pub available_events: Vec<Uuid>,
}

/// An incident's latest investigations, newest first.
pub async fn list(
    pool: &PgPool,
    org: &Membership,
    incident_id: Uuid,
) -> Result<Vec<Investigation>> {
    Ok(sqlx::query_as(
        "SELECT v.id, v.trigger, u.name AS requested_by, v.status, v.provider, v.model,
                v.result, v.error, v.created_at, v.completed_at,
                ARRAY(
                    SELECT e.id FROM jsonb_array_elements(v.result->'evidence') c
                    JOIN events e ON e.id = (c->>'event_id')::uuid
                    WHERE e.organization_id = v.organization_id
                ) AS available_events
         FROM investigations v LEFT JOIN users u ON u.id = v.requested_by
         WHERE v.organization_id = $1 AND v.incident_id = $2 ORDER BY v.id DESC LIMIT 20",
    )
    .bind(org.organization_id)
    .bind(incident_id)
    .fetch_all(pool)
    .await?)
}

/// An investigation that a worker is about to carry out.
pub struct Task {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub provider: String,
    pub model: String,
    pub base_url: Option<String>,
    pub encrypted_key: Option<Vec<u8>>,
    pub context: Context,
}

#[derive(sqlx::FromRow)]
struct Provider {
    provider: String,
    model: String,
    base_url: Option<String>,
    encrypted_key: Option<Vec<u8>>,
}

pub enum Next {
    Ask(Box<Task>),
    /// It can't be carried out, for this reason.
    Impossible(&'static str),
    /// It is finished, or it was deleted with its incident.
    Nothing,
}

/// Marks an investigation as running, and loads what it needs.
pub async fn begin(pool: &PgPool, id: Uuid) -> Result<Next> {
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE investigations SET status = 'running'
         WHERE id = $1 AND status IN ('queued', 'running')
         RETURNING organization_id, incident_id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some((organization_id, incident_id)) = row else {
        return Ok(Next::Nothing);
    };
    // These may have changed while it was waiting.
    let provider: Option<Provider> = sqlx::query_as(
        "SELECT p.provider, p.model, p.base_url, p.encrypted_key
         FROM incidents i
         JOIN issues s ON s.id = i.issue_id
         JOIN environments e ON e.id = s.environment_id AND e.ai_enabled
         JOIN ai_providers p ON p.organization_id = i.organization_id
         WHERE i.id = $1",
    )
    .bind(incident_id)
    .fetch_optional(pool)
    .await?;
    let Some(provider) = provider else {
        return Ok(Next::Impossible("AI investigation was turned off."));
    };
    let context = context(pool, incident_id).await?;
    if context.events.is_empty() {
        return Ok(Next::Impossible(
            "The events of this incident have been deleted because of their age.",
        ));
    }
    sqlx::query(
        "UPDATE investigations SET provider = $2, model = $3, prompt_version = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(&provider.provider)
    .bind(&provider.model)
    .bind(PROMPT_VERSION)
    .execute(pool)
    .await?;
    Ok(Next::Ask(Box::new(Task {
        id,
        organization_id,
        provider: provider.provider,
        model: provider.model,
        base_url: provider.base_url,
        encrypted_key: provider.encrypted_key,
        context,
    })))
}

#[derive(sqlx::FromRow)]
struct Overview {
    issue_id: Uuid,
    environment_id: Uuid,
    opened_at: DateTime<Utc>,
    application: String,
    framework: String,
    environment: String,
    #[sqlx(try_from = "String")]
    severity: Severity,
    occurrences: i64,
    first_seen_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
}

async fn context(pool: &PgPool, incident_id: Uuid) -> Result<Context> {
    let incident: Overview = sqlx::query_as(
        "SELECT s.id AS issue_id, e.id AS environment_id, i.opened_at, a.name AS application,
                a.framework, e.name AS environment, i.severity, s.occurrences,
                s.first_seen_at, s.last_seen_at
         FROM incidents i
         JOIN issues s ON s.id = i.issue_id
         JOIN environments e ON e.id = s.environment_id
         JOIN applications a ON a.id = e.application_id
         WHERE i.id = $1",
    )
    .bind(incident_id)
    .fetch_one(pool)
    .await?;
    let events: Vec<(Uuid, DateTime<Utc>, Json<Event>)> = sqlx::query_as(
        "SELECT id, received_at, payload FROM events WHERE id IN (
             (SELECT id FROM events WHERE issue_id = $1 ORDER BY id LIMIT 1)
             UNION (SELECT id FROM events WHERE issue_id = $1 ORDER BY id DESC LIMIT 4)
         ) ORDER BY id",
    )
    .bind(incident.issue_id)
    .fetch_all(pool)
    .await?;
    let releases: Vec<(String, i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT version, count(*), min(received_at) FROM (
             SELECT payload->'service'->>'version' AS version, received_at FROM events
             WHERE issue_id = $1 ORDER BY id DESC LIMIT 1000
         ) latest
         WHERE version IS NOT NULL GROUP BY version ORDER BY min(received_at) DESC LIMIT 5",
    )
    .bind(incident.issue_id)
    .fetch_all(pool)
    .await?;
    let resolutions: Vec<(DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "SELECT t.created_at, t.data->>'note'
         FROM incidents i JOIN incident_activity t ON t.incident_id = i.id
         WHERE i.issue_id = $1 AND t.kind = 'status_changed' AND t.data->>'to' = 'resolved'
         ORDER BY t.id DESC LIMIT 5",
    )
    .bind(incident.issue_id)
    .fetch_all(pool)
    .await?;
    // Only looks through the latest events, to stay fast in busy environments.
    let other_issues: Vec<(Uuid, DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT id, received_at, title FROM (
             SELECT DISTINCT ON (issue_id) id, received_at, title FROM (
                 SELECT id, issue_id, received_at, title FROM events
                 WHERE environment_id = $1 ORDER BY id DESC LIMIT 1000
             ) latest
             WHERE issue_id <> $2 AND received_at BETWEEN $3 - interval '10 minutes'
                                                      AND $3 + interval '10 minutes'
             ORDER BY issue_id, id DESC
         ) others ORDER BY id DESC LIMIT 5",
    )
    .bind(incident.environment_id)
    .bind(incident.issue_id)
    .bind(incident.opened_at)
    .fetch_all(pool)
    .await?;
    Ok(Context {
        application: incident.application,
        framework: incident.framework,
        environment: incident.environment,
        severity: incident.severity,
        occurrences: incident.occurrences,
        first_seen_at: incident.first_seen_at,
        last_seen_at: incident.last_seen_at,
        events: events
            .into_iter()
            .map(|(id, received_at, Json(event))| Sample {
                id,
                received_at,
                event,
            })
            .collect(),
        releases: releases
            .into_iter()
            .map(|(version, events, first_event_at)| Release {
                version,
                events,
                first_event_at,
            })
            .collect(),
        resolutions: resolutions
            .into_iter()
            .map(|(resolved_at, note)| Resolution { resolved_at, note })
            .collect(),
        other_issues: other_issues
            .into_iter()
            .map(|(id, received_at, title)| OtherIssue {
                id,
                received_at,
                title,
            })
            .collect(),
    })
}

/// Tokens that an attempt used, whether or not it worked.
#[derive(Clone, Copy, Default)]
pub struct Tokens {
    pub input: i64,
    pub output: i64,
}

pub async fn complete(
    pool: &PgPool,
    id: Uuid,
    analysis: &Analysis,
    model: &str,
    tokens: Tokens,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE investigations SET status = 'completed', completed_at = now(), error = NULL,
             result = $2, model = $3, input_tokens = input_tokens + $4,
             output_tokens = output_tokens + $5
         WHERE id = $1 AND status = 'running' RETURNING organization_id, incident_id",
    )
    .bind(id)
    .bind(Json(analysis))
    .bind(model)
    .bind(tokens.input)
    .bind(tokens.output)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((organization_id, incident_id)) = row {
        let kind = "investigation_completed";
        incidents::add_activity(&mut tx, organization_id, incident_id, None, kind, json!({}))
            .await?;
        notifications::announce(&mut tx, incident_id, Kind::Investigated).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn fail(pool: &PgPool, id: Uuid, error: &str, tokens: Tokens) -> Result<()> {
    stop(pool, id, "failed", error, tokens).await
}

/// Notes why an attempt failed. The caller will make another one.
pub async fn postpone(pool: &PgPool, id: Uuid, error: &str, tokens: Tokens) -> Result<()> {
    stop(pool, id, "queued", error, tokens).await
}

async fn stop(pool: &PgPool, id: Uuid, status: &str, error: &str, tokens: Tokens) -> Result<()> {
    sqlx::query(
        "UPDATE investigations SET status = $2, error = $3,
             completed_at = CASE WHEN $2 = 'failed' THEN now() END,
             input_tokens = input_tokens + $4, output_tokens = output_tokens + $5
         WHERE id = $1 AND status IN ('queued', 'running')",
    )
    .bind(id)
    .bind(status)
    .bind(error)
    .bind(tokens.input)
    .bind(tokens.output)
    .execute(pool)
    .await?;
    Ok(())
}

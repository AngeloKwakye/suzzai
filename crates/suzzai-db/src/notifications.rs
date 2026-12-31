//! Where organizations want to hear about incidents, and what was sent there.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, types::Json};
use suzzai_core::{
    incident::Severity,
    investigation::Analysis,
    report::{Incident, Kind},
};
use uuid::Uuid;

use crate::{
    Error, Membership, Result, audit, incidents,
    jobs::{self, Work},
};

const DESTINATIONS_MAX: i64 = 20;

/// What people may see of a destination. It leaves out the webhook.
#[derive(Serialize, sqlx::FromRow)]
pub struct Destination {
    pub id: Uuid,
    pub name: String,
    pub channel: String,
    pub email: Option<String>,
    pub application_id: Option<Uuid>,
    pub application: Option<String>,
    pub environment: Option<String>,
    pub min_severity: String,
    pub on_opened: bool,
    pub on_investigated: bool,
}

pub async fn destinations(pool: &PgPool, org: &Membership) -> Result<Vec<Destination>> {
    Ok(sqlx::query_as(
        "SELECT d.id, d.name, d.channel, d.email, d.application_id, a.name AS application,
                d.environment, d.min_severity, d.on_opened, d.on_investigated
         FROM destinations d LEFT JOIN applications a ON a.id = d.application_id
         WHERE d.organization_id = $1 ORDER BY lower(d.name)",
    )
    .bind(org.organization_id)
    .fetch_all(pool)
    .await?)
}

/// The names of the organization's environments, to choose from.
pub async fn environments(pool: &PgPool, org: &Membership) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT name FROM environments WHERE organization_id = $1 ORDER BY name",
    )
    .bind(org.organization_id)
    .fetch_all(pool)
    .await?)
}

pub enum Channel<'a> {
    /// The encrypted webhook. `None` keeps the saved one.
    Slack(Option<Vec<u8>>),
    Email(&'a str),
}

pub struct Change<'a> {
    pub name: &'a str,
    pub channel: Channel<'a>,
    pub application_id: Option<Uuid>,
    pub environment: Option<&'a str>,
    pub min_severity: Severity,
    pub on_opened: bool,
    pub on_investigated: bool,
}

/// Creates a destination, or changes the one with this ID. Its channel stays
/// the same.
///
/// Fails with [`Error::Duplicate`] if the name is taken, and with
/// [`Error::Conflict`] if the organization has too many destinations.
pub async fn save(
    pool: &PgPool,
    org: &Membership,
    id: Option<Uuid>,
    change: Change<'_>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    if let Some(application_id) = change.application_id {
        // Also keeps it from being deleted before this is saved.
        let _: Uuid = sqlx::query_scalar(
            "SELECT id FROM applications WHERE organization_id = $1 AND id = $2 FOR KEY SHARE",
        )
        .bind(org.organization_id)
        .bind(application_id)
        .fetch_one(&mut *tx)
        .await?;
    }
    let (channel, email, webhook) = match change.channel {
        Channel::Slack(webhook) => ("slack", None, webhook),
        Channel::Email(email) => ("email", Some(email), None),
    };
    let address_changed = webhook.is_some();
    let sql = if id.is_some() {
        "UPDATE destinations SET name = $4, email = $5,
             encrypted_webhook = coalesce($6, encrypted_webhook), application_id = $7,
             environment = $8, min_severity = $9, on_opened = $10, on_investigated = $11
         WHERE organization_id = $1 AND id = $2 AND channel = $3 RETURNING id"
    } else {
        // The lock makes others wait, so that they can't pass the limit together.
        sqlx::query("SELECT 1 FROM organizations WHERE id = $1 FOR UPDATE")
            .bind(org.organization_id)
            .execute(&mut *tx)
            .await?;
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM destinations WHERE organization_id = $1")
                .bind(org.organization_id)
                .fetch_one(&mut *tx)
                .await?;
        if count >= DESTINATIONS_MAX {
            return Err(Error::Conflict);
        }
        "INSERT INTO destinations (organization_id, id, channel, name, email, encrypted_webhook,
                                   application_id, environment, min_severity, on_opened,
                                   on_investigated)
         VALUES ($1, coalesce($2, uuidv7()), $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id"
    };
    let saved: Uuid = sqlx::query_scalar(sql)
        .bind(org.organization_id)
        .bind(id)
        .bind(channel)
        .bind(change.name)
        .bind(email)
        .bind(webhook)
        .bind(change.application_id)
        .bind(change.environment)
        .bind(change.min_severity.as_str())
        .bind(change.on_opened)
        .bind(change.on_investigated)
        .fetch_one(&mut *tx)
        .await?;
    let metadata = json!({
        "name": change.name,
        "channel": channel,
        "email": email,
        "webhook_changed": address_changed,
        "application_id": change.application_id,
        "environment": change.environment,
        "min_severity": change.min_severity,
        "on_opened": change.on_opened,
        "on_investigated": change.on_investigated,
    });
    record(&mut tx, org, "destination.saved", saved, metadata).await?;
    tx.commit().await?;
    Ok(())
}

/// Deletes a destination and what is known about its notifications. The
/// timelines of incidents still mention them.
pub async fn remove(pool: &PgPool, org: &Membership, id: Uuid) -> Result<()> {
    let mut tx = pool.begin().await?;
    let name: String = sqlx::query_scalar(
        "DELETE FROM destinations WHERE organization_id = $1 AND id = $2 RETURNING name",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let metadata = json!({ "name": name });
    record(&mut tx, org, "destination.removed", id, metadata).await?;
    tx.commit().await?;
    Ok(())
}

/// Sends a test, unless one is already waiting.
pub async fn test(pool: &PgPool, org: &Membership, id: Uuid) -> Result<()> {
    let mut tx = pool.begin().await?;
    let _: Uuid = sqlx::query_scalar(
        "SELECT id FROM destinations WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let new: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO notifications (organization_id, destination_id, kind)
         SELECT $1, $2, 'test' WHERE NOT EXISTS (
             SELECT FROM notifications
             WHERE destination_id = $2 AND kind = 'test' AND status = 'queued'
         ) RETURNING id",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = new {
        jobs::push(&mut tx, &Work::Notify { id }).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn record(
    conn: &mut PgConnection,
    org: &Membership,
    action: &str,
    id: Uuid,
    metadata: Value,
) -> Result<()> {
    audit::record(conn, org.organization_id, org.user_id, action, id, metadata).await
}

/// Queues a notification for every destination that wants to know. Part of
/// the caller's transaction, so that it happens exactly once.
pub(crate) async fn announce(conn: &mut PgConnection, incident_id: Uuid, kind: Kind) -> Result<()> {
    let severities: Vec<_> = Severity::ALL.iter().map(|s| s.as_str()).collect();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO notifications (organization_id, destination_id, incident_id, kind)
         SELECT i.organization_id, d.id, i.id, $2
         FROM incidents i
         JOIN issues s ON s.id = i.issue_id
         JOIN environments e ON e.id = s.environment_id
         JOIN destinations d ON d.organization_id = i.organization_id
         WHERE i.id = $1 AND i.status NOT IN ('resolved', 'ignored')
           AND CASE WHEN $2 = 'investigated' THEN d.on_investigated ELSE d.on_opened END
           AND (d.application_id IS NULL OR d.application_id = e.application_id)
           AND (d.environment IS NULL OR d.environment = e.name)
           AND array_position($3::text[], i.severity) <= array_position($3, d.min_severity)
         RETURNING id",
    )
    .bind(incident_id)
    .bind(kind.as_str())
    .bind(severities)
    .fetch_all(&mut *conn)
    .await?;
    for id in ids {
        jobs::push(conn, &Work::Notify { id }).await?;
    }
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Notification {
    pub id: Uuid,
    pub destination: String,
    pub kind: String,
    pub incident_id: Option<Uuid>,
    pub title: Option<String>,
    pub status: String,
    pub attempts: i32,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// The organization's latest notifications, newest first.
pub async fn latest(pool: &PgPool, org: &Membership) -> Result<Vec<Notification>> {
    Ok(sqlx::query_as(
        "SELECT n.id, d.name AS destination, n.kind, n.incident_id, s.title, n.status,
                n.attempts, n.error, n.created_at
         FROM notifications n
         JOIN destinations d ON d.id = n.destination_id
         LEFT JOIN incidents i ON i.id = n.incident_id
         LEFT JOIN issues s ON s.id = i.issue_id
         WHERE n.organization_id = $1 ORDER BY n.id DESC LIMIT 20",
    )
    .bind(org.organization_id)
    .fetch_all(pool)
    .await?)
}

/// A notification that a worker is about to send.
pub struct Task {
    pub organization_id: Uuid,
    pub organization_slug: String,
    pub kind: Kind,
    pub email: Option<String>,
    pub encrypted_webhook: Option<Vec<u8>>,
    /// Missing for a test.
    pub incident: Option<(Uuid, Incident)>,
}

#[derive(sqlx::FromRow)]
struct Waiting {
    organization_id: Uuid,
    slug: String,
    #[sqlx(try_from = "String")]
    kind: Kind,
    email: Option<String>,
    encrypted_webhook: Option<Vec<u8>>,
    incident_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct Overview {
    title: String,
    #[sqlx(try_from = "String")]
    severity: Severity,
    application: String,
    environment: String,
    occurrences: i64,
    assignee: Option<String>,
    analysis: Option<Json<Analysis>>,
}

/// Counts an attempt and loads what it needs. `None` means that there is
/// nothing to do, because it was sent or its destination is gone.
pub async fn begin(pool: &PgPool, id: Uuid) -> Result<Option<Task>> {
    let waiting: Option<Waiting> = sqlx::query_as(
        "UPDATE notifications n SET attempts = attempts + 1
         FROM destinations d, organizations o
         WHERE n.id = $1 AND n.status = 'queued' AND d.id = n.destination_id
           AND o.id = n.organization_id
         RETURNING n.organization_id, o.slug, n.kind, d.email, d.encrypted_webhook,
                   n.incident_id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some(waiting) = waiting else {
        return Ok(None);
    };
    let incident = match waiting.incident_id {
        Some(id) => Some((id, incident(pool, id).await?)),
        None => None,
    };
    Ok(Some(Task {
        organization_id: waiting.organization_id,
        organization_slug: waiting.slug,
        kind: waiting.kind,
        email: waiting.email,
        encrypted_webhook: waiting.encrypted_webhook,
        incident,
    }))
}

async fn incident(pool: &PgPool, id: Uuid) -> Result<Incident> {
    let row: Overview = sqlx::query_as(
        "SELECT s.title, i.severity, a.name AS application, e.name AS environment,
                s.occurrences, u.name AS assignee,
                (SELECT result FROM investigations
                 WHERE incident_id = i.id AND status = 'completed'
                 ORDER BY completed_at DESC LIMIT 1) AS analysis
         FROM incidents i
         JOIN issues s ON s.id = i.issue_id
         JOIN environments e ON e.id = s.environment_id
         JOIN applications a ON a.id = e.application_id
         LEFT JOIN users u ON u.id = i.assignee_id
         WHERE i.id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(Incident {
        title: row.title,
        severity: row.severity,
        application: row.application,
        environment: row.environment,
        occurrences: row.occurrences,
        assignee: row.assignee,
        analysis: row.analysis.map(|Json(analysis)| analysis),
    })
}

/// Notes why an attempt failed. The caller will make another one.
pub async fn postpone(pool: &PgPool, id: Uuid, error: &str) -> Result<()> {
    sqlx::query("UPDATE notifications SET error = $2 WHERE id = $1 AND status = 'queued'")
        .bind(id)
        .bind(error)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn sent(pool: &PgPool, id: Uuid) -> Result<()> {
    finish(pool, id, "sent", None).await
}

/// `None` keeps the reason of the last attempt.
pub async fn fail(pool: &PgPool, id: Uuid, error: Option<&str>) -> Result<()> {
    finish(pool, id, "failed", error).await
}

async fn finish(pool: &PgPool, id: Uuid, status: &str, error: Option<&str>) -> Result<()> {
    let mut tx = pool.begin().await?;
    let row: Option<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "UPDATE notifications n SET status = $2, finished_at = now(),
             error = CASE WHEN $2 = 'failed'
                 THEN coalesce($3, error, 'Something went wrong on the server.') END
         FROM destinations d
         WHERE n.id = $1 AND n.status = 'queued' AND d.id = n.destination_id
         RETURNING n.organization_id, n.incident_id, d.name",
    )
    .bind(id)
    .bind(status)
    .bind(error)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((organization_id, Some(incident_id), name)) = row {
        let kind = format!("notification_{status}");
        let data = json!({ "name": name });
        incidents::add_activity(&mut tx, organization_id, incident_id, None, &kind, data).await?;
    }
    tx.commit().await?;
    Ok(())
}

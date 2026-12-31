//! Incidents: issues that someone needs to act on.

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use suzzai_core::{
    incident::{Recurrence, Severity, Status},
    report::Kind,
};
use uuid::Uuid;

use crate::{
    Error, Membership, Result, audit,
    investigations::{self, Trigger},
    notifications,
};

const PAGE_SIZE: i64 = 50;

/// Opens or reopens the issue's incident if a new event calls for it, and
/// starts an investigation if there is something new to find out. The caller
/// must have locked the issue. Whoever wants to know is notified.
pub(crate) async fn event_received(
    conn: &mut PgConnection,
    organization_id: Uuid,
    issue_id: Uuid,
    severity: Severity,
    received_at: DateTime<Utc>,
    reopen_window: TimeDelta,
) -> Result<()> {
    let latest: Option<(Uuid, Option<DateTime<Utc>>, String)> = sqlx::query_as(
        "SELECT id, resolved_at, status FROM incidents WHERE issue_id = $1
         ORDER BY status <> 'resolved' DESC, resolved_at DESC LIMIT 1 FOR UPDATE",
    )
    .bind(issue_id)
    .fetch_optional(&mut *conn)
    .await?;
    let recurrence = match latest {
        Some((_, resolved_at, _)) => Recurrence::decide(resolved_at, received_at, reopen_window),
        None => Recurrence::OpenAnother,
    };
    let (id, trigger) = match (recurrence, latest) {
        (Recurrence::Reopen, Some((id, ..))) => {
            write_status(conn, id, Status::Open).await?;
            add_activity(conn, organization_id, id, None, "reopened", json!({})).await?;
            notifications::announce(conn, id, Kind::Reopened).await?;
            (id, Trigger::Reopened)
        }
        (Recurrence::OpenAnother, _) => {
            let id = sqlx::query_scalar(
                "INSERT INTO incidents (organization_id, issue_id, severity)
                 VALUES ($1, $2, $3) RETURNING id",
            )
            .bind(organization_id)
            .bind(issue_id)
            .bind(severity.as_str())
            .fetch_one(&mut *conn)
            .await?;
            add_activity(conn, organization_id, id, None, "opened", json!({})).await?;
            notifications::announce(conn, id, Kind::Opened).await?;
            (id, Trigger::Opened)
        }
        (Recurrence::Covered, Some((id, None, status)))
            if severity == Severity::Critical
                && status != Status::Ignored.as_str()
                && !investigations::knows_critical(conn, id).await? =>
        {
            (id, Trigger::Critical)
        }
        _ => return Ok(()),
    };
    investigations::start(conn, organization_id, id, trigger).await
}

#[derive(Default)]
pub struct Filter<'a> {
    /// Any status if empty.
    pub statuses: &'a [Status],
    pub severity: Option<Severity>,
    /// Text in the title or the application's name.
    pub search: &'a str,
    /// Only those assigned to the person asking.
    pub mine: bool,
    /// Only those after this one, for the next page.
    pub before: Option<Uuid>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Incident {
    pub id: Uuid,
    pub title: String,
    pub severity: String,
    #[sqlx(try_from = "String")]
    pub status: Status,
    pub application_id: Uuid,
    pub application: String,
    pub environment: String,
    pub assignee_id: Option<Uuid>,
    pub assignee: Option<String>,
    pub occurrences: i64,
    pub detected_at: DateTime<Utc>,
    pub opened_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    #[serde(skip)]
    pub issue_id: Uuid,
}

const SELECT: &str = "SELECT i.id, s.title, i.severity, i.status, a.id AS application_id,
            a.name AS application, e.name AS environment, i.assignee_id, u.name AS assignee,
            s.occurrences, i.detected_at, i.opened_at, s.last_seen_at, i.issue_id
     FROM incidents i
     JOIN issues s ON s.id = i.issue_id
     JOIN environments e ON e.id = s.environment_id
     JOIN applications a ON a.id = e.application_id
     LEFT JOIN users u ON u.id = i.assignee_id";

/// A page of incidents, the most recently opened ones first, and whether more
/// follow.
pub async fn list(
    pool: &PgPool,
    org: &Membership,
    filter: &Filter<'_>,
) -> Result<(Vec<Incident>, bool)> {
    let statuses: Vec<_> = filter.statuses.iter().map(|s| s.as_str()).collect();
    let sql = format!(
        "{SELECT}
         WHERE i.organization_id = $1
           AND (cardinality($2::text[]) = 0 OR i.status = ANY($2))
           AND ($3::text IS NULL OR i.severity = $3)
           AND (strpos(lower(s.title), lower($4)) > 0 OR strpos(lower(a.name), lower($4)) > 0)
           AND ($5::uuid IS NULL OR i.assignee_id = $5)
           AND ($6::uuid IS NULL OR (i.opened_at, i.id) <
                (SELECT opened_at, id FROM incidents WHERE organization_id = $1 AND id = $6))
         ORDER BY i.opened_at DESC, i.id DESC LIMIT $7"
    );
    let mut incidents: Vec<Incident> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(org.organization_id)
        .bind(statuses)
        .bind(filter.severity.map(Severity::as_str))
        .bind(filter.search)
        .bind(filter.mine.then_some(org.user_id))
        .bind(filter.before)
        .bind(PAGE_SIZE + 1)
        .fetch_all(pool)
        .await?;
    let more = incidents.len() as i64 > PAGE_SIZE;
    incidents.truncate(PAGE_SIZE as usize);
    Ok((incidents, more))
}

pub async fn find(pool: &PgPool, org: &Membership, id: Uuid) -> Result<Incident> {
    let sql = format!("{SELECT} WHERE i.organization_id = $1 AND i.id = $2");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(org.organization_id)
        .bind(id)
        .fetch_one(pool)
        .await?)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Activity {
    pub id: Uuid,
    pub kind: String,
    pub data: Value,
    pub actor: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// An incident's timeline, newest first.
pub async fn activity(pool: &PgPool, org: &Membership, id: Uuid) -> Result<Vec<Activity>> {
    Ok(sqlx::query_as(
        "SELECT t.id, t.kind, t.data, u.name AS actor, t.created_at
         FROM incident_activity t LEFT JOIN users u ON u.id = t.actor_id
         WHERE t.organization_id = $1 AND t.incident_id = $2 ORDER BY t.id DESC LIMIT 200",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_all(pool)
    .await?)
}

/// Fails with [`Error::Conflict`] if the incident can't get this status now,
/// for example because someone else just changed it.
pub async fn set_status(
    pool: &PgPool,
    org: &Membership,
    id: Uuid,
    status: Status,
    note: &str,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let current = lock(&mut tx, org, id).await?;
    if !current.status.next().contains(&status) {
        return Err(Error::Conflict);
    }
    // The database allows one unresolved incident for each issue.
    write_status(&mut tx, id, status)
        .await
        .map_err(|error| match error {
            Error::Duplicate => Error::Conflict,
            error => error,
        })?;
    let mut data = json!({ "from": current.status, "to": status });
    if !note.is_empty() {
        data["note"] = json!(note);
    }
    record(&mut tx, org, id, "status_changed", data).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn set_severity(
    pool: &PgPool,
    org: &Membership,
    id: Uuid,
    severity: Severity,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let current = lock(&mut tx, org, id).await?;
    if current.severity == severity {
        return Ok(());
    }
    sqlx::query("UPDATE incidents SET severity = $2 WHERE id = $1")
        .bind(id)
        .bind(severity.as_str())
        .execute(&mut *tx)
        .await?;
    let data = json!({ "from": current.severity, "to": severity });
    record(&mut tx, org, id, "severity_changed", data).await?;
    tx.commit().await?;
    Ok(())
}

/// Assigns an incident to a member, or to nobody. Fails with
/// [`Error::NotFound`] if the person isn't in the organization.
pub async fn assign(
    pool: &PgPool,
    org: &Membership,
    id: Uuid,
    assignee: Option<Uuid>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let current = lock(&mut tx, org, id).await?;
    if current.assignee_id == assignee {
        return Ok(());
    }
    let name: Option<String> = match assignee {
        // The lock keeps the person from being removed before this is saved.
        Some(user_id) => Some(
            sqlx::query_scalar(
                "SELECT u.name FROM organization_members m JOIN users u ON u.id = m.user_id
                 WHERE m.organization_id = $1 AND m.user_id = $2 FOR KEY SHARE OF m",
            )
            .bind(org.organization_id)
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?,
        ),
        None => None,
    };
    sqlx::query("UPDATE incidents SET assignee_id = $2 WHERE id = $1")
        .bind(id)
        .bind(assignee)
        .execute(&mut *tx)
        .await?;
    let data = json!({ "user_id": assignee, "name": name });
    record(&mut tx, org, id, "assigned", data).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Current {
    #[sqlx(try_from = "String")]
    status: Status,
    #[sqlx(try_from = "String")]
    severity: Severity,
    assignee_id: Option<Uuid>,
}

async fn lock(conn: &mut PgConnection, org: &Membership, id: Uuid) -> Result<Current> {
    Ok(sqlx::query_as(
        "SELECT status, severity, assignee_id FROM incidents
         WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_one(conn)
    .await?)
}

/// `id` must come from a row that was checked and locked.
async fn write_status(conn: &mut PgConnection, id: Uuid, status: Status) -> Result<()> {
    sqlx::query(
        "UPDATE incidents SET status = $2,
             resolved_at = CASE WHEN $2 = 'resolved' THEN now() END,
             opened_at = CASE WHEN $2 = 'open' THEN now() ELSE opened_at END
         WHERE id = $1",
    )
    .bind(id)
    .bind(status.as_str())
    .execute(conn)
    .await?;
    Ok(())
}

/// Adds what a person did to the timeline and to the audit log.
pub(crate) async fn record(
    conn: &mut PgConnection,
    org: &Membership,
    id: Uuid,
    kind: &str,
    data: Value,
) -> Result<()> {
    let action = format!("incident.{kind}");
    audit::record(
        conn,
        org.organization_id,
        org.user_id,
        &action,
        id,
        data.clone(),
    )
    .await?;
    add_activity(conn, org.organization_id, id, Some(org.user_id), kind, data).await
}

pub(crate) async fn add_activity(
    conn: &mut PgConnection,
    organization_id: Uuid,
    incident_id: Uuid,
    actor_id: Option<Uuid>,
    kind: &str,
    data: Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO incident_activity (organization_id, incident_id, actor_id, kind, data)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(organization_id)
    .bind(incident_id)
    .bind(actor_id)
    .bind(kind)
    .bind(data)
    .execute(conn)
    .await?;
    Ok(())
}

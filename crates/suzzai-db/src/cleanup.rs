use sqlx::PgPool;

use crate::Result;

/// Deletes events past their retention period, along with expired sessions,
/// invitations and rate limits. Incidents and their issues are kept. Returns the number of events deleted.
pub async fn run(pool: &PgPool, event_retention_days: u32) -> Result<u64> {
    let mut deleted = 0;
    loop {
        // Small batches keep locks short while events are arriving.
        let batch = sqlx::query(
            "DELETE FROM events WHERE id IN (
                 SELECT id FROM events
                 WHERE received_at < now() - make_interval(days => $1) LIMIT 5000
             )",
        )
        .bind(i32::try_from(event_retention_days).unwrap_or(i32::MAX))
        .execute(pool)
        .await?
        .rows_affected();
        deleted += batch;
        if batch < 5000 {
            break;
        }
    }
    // Without this, issues that never became an incident would pile up.
    sqlx::query(
        "DELETE FROM issues s WHERE last_seen_at < now() - make_interval(days => $1)
           AND NOT EXISTS (SELECT 1 FROM incidents WHERE issue_id = s.id)",
    )
    .bind(i32::try_from(event_retention_days).unwrap_or(i32::MAX))
    .execute(pool)
    .await?;
    for expired in [
        "DELETE FROM sessions WHERE expires_at <= now()",
        "DELETE FROM invitations WHERE expires_at <= now()",
        "DELETE FROM rate_limits WHERE resets_at <= now()",
        "DELETE FROM jobs WHERE failed_at < now() - interval '30 days'",
    ] {
        sqlx::query(expired).execute(pool).await?;
    }
    Ok(deleted)
}

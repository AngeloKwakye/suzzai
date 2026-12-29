use std::time::Duration;

use sqlx::PgPool;
use suzzai_core::secret;

use crate::Result;

/// Counts an attempt and returns whether it is within `limit` for the window.
/// Keys are hashed, because they contain email and IP addresses.
pub async fn hit(pool: &PgPool, key: &str, limit: i32, window: Duration) -> Result<bool> {
    let hits: i32 = sqlx::query_scalar(
        "INSERT INTO rate_limits AS r (key, hits, resets_at)
         VALUES ($1, 1, now() + make_interval(secs => $2))
         ON CONFLICT (key) DO UPDATE SET
             hits = CASE WHEN r.resets_at <= now() THEN 1 ELSE r.hits + 1 END,
             resets_at = CASE WHEN r.resets_at <= now() THEN excluded.resets_at ELSE r.resets_at END
         RETURNING hits",
    )
    .bind(secret::hash(key).as_slice())
    .bind(window.as_secs_f64())
    .fetch_one(pool)
    .await?;
    Ok(hits <= limit)
}

pub async fn clear(pool: &PgPool, key: &str) -> Result<()> {
    sqlx::query("DELETE FROM rate_limits WHERE key = $1 OR resets_at <= now()")
        .bind(secret::hash(key).as_slice())
        .execute(pool)
        .await?;
    Ok(())
}

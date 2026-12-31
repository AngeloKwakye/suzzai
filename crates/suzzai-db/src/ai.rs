//! The AI provider that an organization has chosen.

use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;

use crate::{Error, Membership, Result, audit};

/// What people may see of the settings. It leaves out the key.
#[derive(Serialize, sqlx::FromRow)]
pub struct Settings {
    pub provider: String,
    pub model: String,
    pub base_url: Option<String>,
    pub key_hint: Option<String>,
    pub automatic: bool,
    pub daily_limit: i32,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Usage {
    /// Investigations that started in the last 24 hours.
    pub today: i64,
    /// Tokens in the last 30 days.
    pub input_tokens: i64,
    pub output_tokens: i64,
}

pub async fn find(pool: &PgPool, org: &Membership) -> Result<Option<Settings>> {
    Ok(sqlx::query_as(
        "SELECT provider, model, base_url, key_hint, automatic, daily_limit
         FROM ai_providers WHERE organization_id = $1",
    )
    .bind(org.organization_id)
    .fetch_optional(pool)
    .await?)
}

pub async fn usage(pool: &PgPool, org: &Membership) -> Result<Usage> {
    Ok(sqlx::query_as(
        "SELECT count(*) FILTER (WHERE created_at > now() - interval '24 hours') AS today,
                coalesce(sum(input_tokens), 0)::bigint AS input_tokens,
                coalesce(sum(output_tokens), 0)::bigint AS output_tokens
         FROM investigations
         WHERE organization_id = $1 AND created_at > now() - interval '30 days'",
    )
    .bind(org.organization_id)
    .fetch_one(pool)
    .await?)
}

pub struct Change<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub base_url: Option<&'a str>,
    /// `None` keeps the saved key.
    pub key: Option<NewKey>,
    pub automatic: bool,
    pub daily_limit: i32,
}

pub struct NewKey {
    pub encrypted: Vec<u8>,
    pub hint: String,
}

/// Fails with [`Error::Conflict`] if a key is needed. The saved one is only
/// kept while the provider and its address stay the same, so that nobody can
/// have it sent to a server of their own.
pub async fn save(pool: &PgPool, org: &Membership, change: Change<'_>) -> Result<()> {
    let mut tx = pool.begin().await?;
    let saved: Option<(Option<Vec<u8>>, Option<String>)> = sqlx::query_as(
        "SELECT encrypted_key, key_hint FROM ai_providers
         WHERE organization_id = $1 AND provider = $2 AND base_url IS NOT DISTINCT FROM $3
         FOR UPDATE",
    )
    .bind(org.organization_id)
    .bind(change.provider)
    .bind(change.base_url)
    .fetch_optional(&mut *tx)
    .await?;
    let key_changed = change.key.is_some();
    let (key, hint) = match change.key {
        Some(key) => (Some(key.encrypted), Some(key.hint)),
        None => saved.unwrap_or_default(),
    };
    if key.is_none() && change.base_url.is_none() {
        return Err(Error::Conflict);
    }
    sqlx::query(
        "INSERT INTO ai_providers (organization_id, provider, model, base_url, encrypted_key,
                                   key_hint, automatic, daily_limit)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (organization_id) DO UPDATE SET
             provider = excluded.provider, model = excluded.model, base_url = excluded.base_url,
             encrypted_key = excluded.encrypted_key, key_hint = excluded.key_hint,
             automatic = excluded.automatic, daily_limit = excluded.daily_limit,
             updated_at = now()",
    )
    .bind(org.organization_id)
    .bind(change.provider)
    .bind(change.model)
    .bind(change.base_url)
    .bind(key)
    .bind(hint)
    .bind(change.automatic)
    .bind(change.daily_limit)
    .execute(&mut *tx)
    .await?;
    let metadata = json!({
        "provider": change.provider,
        "model": change.model,
        "base_url": change.base_url,
        "key_changed": key_changed,
        "automatic": change.automatic,
        "daily_limit": change.daily_limit,
    });
    record(&mut tx, org, "ai_provider.saved", metadata).await?;
    tx.commit().await?;
    Ok(())
}

/// Deletes the settings and the key. Finished investigations are kept.
pub async fn remove(pool: &PgPool, org: &Membership) -> Result<()> {
    let mut tx = pool.begin().await?;
    let provider: String = sqlx::query_scalar(
        "DELETE FROM ai_providers WHERE organization_id = $1 RETURNING provider",
    )
    .bind(org.organization_id)
    .fetch_one(&mut *tx)
    .await?;
    let metadata = json!({ "provider": provider });
    record(&mut tx, org, "ai_provider.removed", metadata).await?;
    tx.commit().await?;
    Ok(())
}

async fn record(
    conn: &mut sqlx::PgConnection,
    org: &Membership,
    action: &str,
    metadata: serde_json::Value,
) -> Result<()> {
    let id = org.organization_id;
    audit::record(conn, id, org.user_id, action, id, metadata).await
}

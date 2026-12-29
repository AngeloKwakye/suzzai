//! Applications, their environments, and the SDK keys for each environment.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use suzzai_core::secret::{Token, TokenHash};
use uuid::Uuid;

use crate::{Error, Membership, Result, audit};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Framework {
    Node,
    Laravel,
    Other,
}

impl Framework {
    fn as_str(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Laravel => "laravel",
            Self::Other => "other",
        }
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Application {
    pub id: Uuid,
    pub name: String,
    pub framework: String,
}

#[derive(Serialize)]
pub struct Environment {
    pub id: Uuid,
    pub name: String,
    pub last_event_at: Option<DateTime<Utc>>,
    /// Whether AI may investigate its incidents.
    pub ai_enabled: bool,
    pub keys: Vec<ApiKey>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct ApiKey {
    pub id: Uuid,
    #[serde(skip)]
    environment_id: Uuid,
    pub name: String,
    pub hint: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

pub async fn list(pool: &PgPool, org: &Membership) -> Result<Vec<Application>> {
    Ok(sqlx::query_as(
        "SELECT id, name, framework FROM applications
         WHERE organization_id = $1 ORDER BY lower(name)",
    )
    .bind(org.organization_id)
    .fetch_all(pool)
    .await?)
}

/// Creates an application with a "production" environment.
pub async fn create(
    pool: &PgPool,
    org: &Membership,
    name: &str,
    framework: Framework,
) -> Result<Uuid> {
    let mut tx = pool.begin().await?;
    let id = sqlx::query_scalar(
        "INSERT INTO applications (organization_id, name, framework) VALUES ($1, $2, $3)
         RETURNING id",
    )
    .bind(org.organization_id)
    .bind(name)
    .bind(framework.as_str())
    .fetch_one(&mut *tx)
    .await?;
    record(&mut tx, org, "application.created", id, name).await?;
    insert_environment(&mut tx, org, id, "production").await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn find(
    pool: &PgPool,
    org: &Membership,
    id: Uuid,
) -> Result<(Application, Vec<Environment>)> {
    let application = sqlx::query_as(
        "SELECT id, name, framework FROM applications WHERE organization_id = $1 AND id = $2",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_one(pool)
    .await?;
    let environments: Vec<(Uuid, String, Option<DateTime<Utc>>, bool)> = sqlx::query_as(
        "SELECT id, name, last_event_at, ai_enabled FROM environments
         WHERE organization_id = $1 AND application_id = $2 ORDER BY id",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_all(pool)
    .await?;
    let mut keys: Vec<ApiKey> = sqlx::query_as(
        "SELECT k.id, k.environment_id, k.name, k.hint, k.created_at, k.last_used_at, k.revoked_at
         FROM api_keys k JOIN environments e ON e.id = k.environment_id
         WHERE k.organization_id = $1 AND e.application_id = $2
         ORDER BY k.revoked_at IS NOT NULL, k.id DESC",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_all(pool)
    .await?;
    let environments = environments
        .into_iter()
        .map(|(id, name, last_event_at, ai_enabled)| Environment {
            id,
            name,
            last_event_at,
            ai_enabled,
            keys: keys
                .extract_if(.., |key| key.environment_id == id)
                .collect(),
        })
        .collect();
    Ok((application, environments))
}

pub async fn create_environment(
    pool: &PgPool,
    org: &Membership,
    application_id: Uuid,
    name: &str,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    insert_environment(&mut tx, org, application_id, name).await?;
    tx.commit().await?;
    Ok(())
}

async fn insert_environment(
    conn: &mut PgConnection,
    org: &Membership,
    application_id: Uuid,
    name: &str,
) -> Result<()> {
    let id = sqlx::query_scalar(
        "INSERT INTO environments (organization_id, application_id, name)
         SELECT organization_id, id, $3 FROM applications WHERE organization_id = $1 AND id = $2
         RETURNING id",
    )
    .bind(org.organization_id)
    .bind(application_id)
    .bind(name)
    .fetch_one(&mut *conn)
    .await?;
    record(conn, org, "environment.created", id, name).await
}

/// Allows AI to investigate an environment's incidents, or stops it.
pub async fn set_ai_enabled(
    pool: &PgPool,
    org: &Membership,
    application_id: Uuid,
    environment_id: Uuid,
    enabled: bool,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let name: String = sqlx::query_scalar(
        "UPDATE environments SET ai_enabled = $4
         WHERE organization_id = $1 AND application_id = $2 AND id = $3 RETURNING name",
    )
    .bind(org.organization_id)
    .bind(application_id)
    .bind(environment_id)
    .bind(enabled)
    .fetch_one(&mut *tx)
    .await?;
    let action = if enabled {
        "environment.ai_enabled"
    } else {
        "environment.ai_disabled"
    };
    record(&mut tx, org, action, environment_id, &name).await?;
    tx.commit().await?;
    Ok(())
}

/// Creates a key for an environment of the given application. The returned
/// token can't be recovered later.
pub async fn create_key(
    pool: &PgPool,
    org: &Membership,
    application_id: Uuid,
    environment_id: Uuid,
    name: &str,
) -> Result<Token> {
    let token = Token::api_key();
    let mut tx = pool.begin().await?;
    let id = sqlx::query_scalar(
        "INSERT INTO api_keys (organization_id, environment_id, name, hint, key_hash)
         SELECT organization_id, id, $4, $5, $6 FROM environments
         WHERE organization_id = $1 AND application_id = $2 AND id = $3
         RETURNING id",
    )
    .bind(org.organization_id)
    .bind(application_id)
    .bind(environment_id)
    .bind(name)
    .bind(token.hint())
    .bind(token.hash().as_slice())
    .fetch_one(&mut *tx)
    .await?;
    record(&mut tx, org, "api_key.created", id, name).await?;
    tx.commit().await?;
    Ok(token)
}

pub async fn revoke_key(pool: &PgPool, org: &Membership, id: Uuid) -> Result<()> {
    let mut tx = pool.begin().await?;
    let name: String = sqlx::query_scalar(
        "UPDATE api_keys SET revoked_at = now()
         WHERE organization_id = $1 AND id = $2 AND revoked_at IS NULL RETURNING name",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    record(&mut tx, org, "api_key.revoked", id, &name).await?;
    tx.commit().await?;
    Ok(())
}

async fn record(
    conn: &mut PgConnection,
    org: &Membership,
    action: &str,
    id: Uuid,
    name: &str,
) -> Result<()> {
    let metadata = json!({ "name": name });
    audit::record(conn, org.organization_id, org.user_id, action, id, metadata).await
}

/// Where telemetry sent with a key belongs.
#[derive(Debug, PartialEq, sqlx::FromRow)]
pub struct KeyScope {
    pub organization_id: Uuid,
    pub application_id: Uuid,
    pub environment_id: Uuid,
}

/// Checks an SDK key. Fails with [`Error::NotFound`] if it is unknown or revoked.
pub async fn authenticate_key(pool: &PgPool, key: &TokenHash) -> Result<KeyScope> {
    let scope = sqlx::query_as(
        "SELECT k.organization_id, e.application_id, k.environment_id
         FROM api_keys k JOIN environments e ON e.id = k.environment_id
         WHERE k.key_hash = $1 AND k.revoked_at IS NULL",
    )
    .bind(key.as_slice())
    .fetch_optional(pool)
    .await?
    .ok_or(Error::NotFound)?;
    // Once a minute is precise enough, and keeps busy keys from writing on
    // every request.
    sqlx::query(
        "UPDATE api_keys SET last_used_at = now()
         WHERE key_hash = $1
           AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')",
    )
    .bind(key.as_slice())
    .execute(pool)
    .await?;
    Ok(scope)
}

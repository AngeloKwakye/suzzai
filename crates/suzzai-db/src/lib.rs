//! PostgreSQL access for suzzai.
//!
//! Functions that touch an organization's data take a [`Membership`], which can
//! only be loaded for someone who belongs to that organization.

pub mod ai;
pub mod applications;
mod audit;
pub mod cleanup;
mod error;
pub mod events;
pub mod incidents;
pub mod investigations;
pub mod invitations;
pub mod issues;
pub mod jobs;
pub mod notifications;
pub mod organizations;
pub mod rate_limits;
pub mod sessions;
pub mod users;

pub use error::{Error, Result};
pub use organizations::Membership;

use std::{str::FromStr, time::Duration};

pub use sqlx::PgPool;
use sqlx::{
    migrate::{MigrateError, Migrator},
    postgres::{PgConnectOptions, PgPoolOptions},
};

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// Builds a pool without connecting, so the server can start and report itself
/// as not ready while the database is unavailable.
pub fn connect_lazy(url: &str, max_connections: u32) -> std::result::Result<PgPool, sqlx::Error> {
    let options = PgConnectOptions::from_str(url)?.application_name("suzzai");
    Ok(PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(3))
        .connect_lazy_with(options))
}

pub async fn migrate(pool: &PgPool) -> std::result::Result<(), MigrateError> {
    MIGRATOR.run(pool).await
}

/// True when every migration in this build has been applied. A newer schema
/// also passes, so old and new servers can overlap during an upgrade.
pub async fn is_ready(pool: &PgPool) -> Result<bool> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(pool)
        .await?;
    if !exists {
        return Ok(false);
    }
    let applied: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success")
            .fetch_all(pool)
            .await?;
    Ok(MIGRATOR.iter().all(|m| applied.contains(&m.version)))
}

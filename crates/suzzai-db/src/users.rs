use serde::Serialize;
use sqlx::PgPool;
use suzzai_core::secret::TokenHash;
use uuid::Uuid;

use crate::{Error, Result, invitations};

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct User {
    pub id: Uuid,
    pub name: String,
    pub email: String,
}

#[derive(sqlx::FromRow)]
pub struct Credentials {
    pub id: Uuid,
    pub password_hash: String,
}

pub struct NewUser<'a> {
    pub name: &'a str,
    pub email: &'a str,
    pub password_hash: &'a str,
}

/// Why someone is allowed to create an account.
pub enum Admission<'a> {
    Open,
    /// Only while there are no accounts, to set up a new installation.
    FirstUser,
    /// Holds an invitation, which is accepted along with creating the account.
    Invited(&'a TokenHash),
}

pub async fn any_exist(pool: &PgPool) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)")
        .fetch_one(pool)
        .await?)
}

pub async fn register(pool: &PgPool, new: NewUser<'_>, admission: Admission<'_>) -> Result<User> {
    let mut tx = pool.begin().await?;
    if matches!(admission, Admission::FirstUser) {
        // Two people setting up at once must not both become the first user.
        sqlx::query("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)")
            .fetch_one(&mut *tx)
            .await?;
        if taken {
            return Err(Error::Forbidden);
        }
    }
    let user: User = sqlx::query_as(
        "INSERT INTO users (name, email, password_hash) VALUES ($1, $2, $3)
         RETURNING id, name, email",
    )
    .bind(new.name)
    .bind(new.email)
    .bind(new.password_hash)
    .fetch_one(&mut *tx)
    .await?;
    if let Admission::Invited(token) = admission {
        invitations::accept_in(&mut tx, token, &user).await?;
    }
    tx.commit().await?;
    Ok(user)
}

pub async fn credentials(pool: &PgPool, email: &str) -> Result<Option<Credentials>> {
    Ok(
        sqlx::query_as("SELECT id, password_hash FROM users WHERE email = $1")
            .bind(email)
            .fetch_optional(pool)
            .await?,
    )
}

/// Changes the password and signs the user out everywhere except `keep`.
pub async fn set_password(
    pool: &PgPool,
    user_id: Uuid,
    password_hash: &str,
    keep: Option<&TokenHash>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(user_id)
        .bind(password_hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash IS DISTINCT FROM $2")
        .bind(user_id)
        .bind(keep.map(|token| token.as_slice()))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

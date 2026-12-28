use sqlx::PgPool;
use suzzai_core::secret::{Token, TokenHash};
use uuid::Uuid;

use crate::{Result, users::User};

/// Starts a session that lasts 14 days after its last use, and 90 at most.
pub async fn create(pool: &PgPool, user_id: Uuid) -> Result<Token> {
    sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    let token = Token::random();
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at)
         VALUES ($1, $2, now() + interval '14 days')",
    )
    .bind(token.hash().as_slice())
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(token)
}

pub async fn find_user(pool: &PgPool, token: &TokenHash) -> Result<Option<User>> {
    let user = sqlx::query_as(
        "SELECT u.id, u.name, u.email FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.expires_at > now()",
    )
    .bind(token.as_slice())
    .fetch_optional(pool)
    .await?;
    if user.is_some() {
        // Extends at most once a day, so most requests don't write.
        sqlx::query(
            "UPDATE sessions
             SET expires_at = least(now() + interval '14 days', created_at + interval '90 days')
             WHERE token_hash = $1 AND expires_at < now() + interval '13 days'
               AND expires_at < created_at + interval '90 days'",
        )
        .bind(token.as_slice())
        .execute(pool)
        .await?;
    }
    Ok(user)
}

pub async fn delete(pool: &PgPool, token: &TokenHash) -> Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(token.as_slice())
        .execute(pool)
        .await?;
    Ok(())
}

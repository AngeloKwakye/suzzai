use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use suzzai_core::{
    Role,
    secret::{Token, TokenHash},
};
use uuid::Uuid;

use crate::{Error, Membership, Result, audit, organizations, users::User};

#[derive(Serialize, sqlx::FromRow)]
pub struct Invitation {
    pub id: Uuid,
    pub email: String,
    #[sqlx(try_from = "String")]
    pub role: Role,
    pub expires_at: DateTime<Utc>,
}

/// What the holder of an invitation link may see.
#[derive(Serialize, sqlx::FromRow)]
pub struct Offer {
    pub organization: String,
    pub slug: String,
    pub email: String,
    #[sqlx(try_from = "String")]
    pub role: Role,
}

/// Invites someone for 7 days, replacing any earlier invitation for them.
/// Fails with [`Error::Duplicate`] if they are already a member.
pub async fn create(pool: &PgPool, org: &Membership, email: &str, role: Role) -> Result<Token> {
    if !org.role.can_assign(role) {
        return Err(Error::Forbidden);
    }
    let mut tx = pool.begin().await?;
    let is_member: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM organization_members m JOIN users u ON u.id = m.user_id
                        WHERE m.organization_id = $1 AND u.email = $2)",
    )
    .bind(org.organization_id)
    .bind(email)
    .fetch_one(&mut *tx)
    .await?;
    if is_member {
        return Err(Error::Duplicate);
    }
    // An admin must not be able to replace an invitation for an owner.
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT role FROM invitations
         WHERE organization_id = $1 AND email = $2 AND expires_at > now() FOR UPDATE",
    )
    .bind(org.organization_id)
    .bind(email)
    .fetch_optional(&mut *tx)
    .await?;
    if existing.is_some_and(|r| !Role::try_from(r).is_ok_and(|r| org.role.can_assign(r))) {
        return Err(Error::Forbidden);
    }
    let token = Token::random();
    let id = sqlx::query_scalar(
        "INSERT INTO invitations (organization_id, email, role, token_hash, expires_at)
         VALUES ($1, $2, $3, $4, now() + interval '7 days')
         ON CONFLICT (organization_id, email) DO UPDATE SET
             role = excluded.role, token_hash = excluded.token_hash,
             created_at = now(), expires_at = excluded.expires_at
         RETURNING id",
    )
    .bind(org.organization_id)
    .bind(email)
    .bind(role.as_str())
    .bind(token.hash().as_slice())
    .fetch_one(&mut *tx)
    .await?;
    let metadata = json!({ "email": email, "role": role });
    audit::record(
        &mut tx,
        org.organization_id,
        org.user_id,
        "invitation.created",
        id,
        metadata,
    )
    .await?;
    tx.commit().await?;
    Ok(token)
}

pub async fn list(pool: &PgPool, org: &Membership) -> Result<Vec<Invitation>> {
    Ok(sqlx::query_as(
        "SELECT id, email, role, expires_at FROM invitations
         WHERE organization_id = $1 AND expires_at > now() ORDER BY email",
    )
    .bind(org.organization_id)
    .fetch_all(pool)
    .await?)
}

pub async fn revoke(pool: &PgPool, org: &Membership, id: Uuid) -> Result<()> {
    let mut tx = pool.begin().await?;
    let (email, role): (String, String) = sqlx::query_as(
        "DELETE FROM invitations WHERE organization_id = $1 AND id = $2 RETURNING email, role",
    )
    .bind(org.organization_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if !Role::try_from(role).is_ok_and(|role| org.role.can_assign(role)) {
        return Err(Error::Forbidden);
    }
    audit::record(
        &mut tx,
        org.organization_id,
        org.user_id,
        "invitation.revoked",
        id,
        json!({ "email": email }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn find(pool: &PgPool, token: &TokenHash) -> Result<Offer> {
    Ok(sqlx::query_as(
        "SELECT o.name AS organization, o.slug, i.email, i.role
         FROM invitations i JOIN organizations o ON o.id = i.organization_id
         WHERE i.token_hash = $1 AND i.expires_at > now()",
    )
    .bind(token.as_slice())
    .fetch_one(pool)
    .await?)
}

/// Joins the organization. Fails with [`Error::Forbidden`] if the invitation
/// was for a different email address.
pub async fn accept(pool: &PgPool, token: &TokenHash, user: &User) -> Result<()> {
    let mut tx = pool.begin().await?;
    accept_in(&mut tx, token, user).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn accept_in(
    conn: &mut PgConnection,
    token: &TokenHash,
    user: &User,
) -> Result<()> {
    // Deleting makes the link work only once.
    let (id, organization_id, email, role): (Uuid, Uuid, String, String) = sqlx::query_as(
        "DELETE FROM invitations WHERE token_hash = $1 AND expires_at > now()
         RETURNING id, organization_id, email, role",
    )
    .bind(token.as_slice())
    .fetch_one(&mut *conn)
    .await?;
    if email != user.email {
        return Err(Error::Forbidden);
    }
    let role = Role::try_from(role).map_err(|_| Error::Forbidden)?;
    organizations::add_member(conn, organization_id, user.id, role).await?;
    audit::record(
        conn,
        organization_id,
        user.id,
        "invitation.accepted",
        id,
        json!({ "role": role }),
    )
    .await
}

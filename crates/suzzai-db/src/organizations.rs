use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use suzzai_core::{Role, input, secret::Token};
use uuid::Uuid;

use crate::{Error, Result, audit};

/// Proof that a user belongs to an organization, and their role in it.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Membership {
    #[serde(skip)]
    pub(crate) organization_id: Uuid,
    #[serde(skip)]
    pub(crate) user_id: Uuid,
    pub name: String,
    pub slug: String,
    #[sqlx(try_from = "String")]
    pub role: Role,
}

impl Membership {
    pub fn organization_id(&self) -> Uuid {
        self.organization_id
    }
}

const MEMBERSHIP: &str = "SELECT o.id AS organization_id, m.user_id, o.name, o.slug, m.role
     FROM organization_members m JOIN organizations o ON o.id = m.organization_id
     WHERE m.user_id = $1 AND ($2::text IS NULL OR o.slug = $2)
     ORDER BY lower(o.name), o.id";

pub async fn list(pool: &PgPool, user_id: Uuid) -> Result<Vec<Membership>> {
    Ok(sqlx::query_as(MEMBERSHIP)
        .bind(user_id)
        .bind(None::<&str>)
        .fetch_all(pool)
        .await?)
}

/// Fails with [`Error::NotFound`] both when the organization doesn't exist and
/// when the user isn't in it, so outsiders can't tell the difference.
pub async fn membership(pool: &PgPool, user_id: Uuid, slug: &str) -> Result<Membership> {
    Ok(sqlx::query_as(MEMBERSHIP)
        .bind(user_id)
        .bind(Some(slug))
        .fetch_one(pool)
        .await?)
}

/// Creates an organization with the user as its owner, and returns its slug.
pub async fn create(pool: &PgPool, user_id: Uuid, name: &str) -> Result<String> {
    let mut tx = pool.begin().await?;
    let base = input::slug(name);
    let mut slug = base.clone();
    let id: Uuid = loop {
        let created = sqlx::query_scalar(
            "INSERT INTO organizations (name, slug) VALUES ($1, $2)
             ON CONFLICT (slug) DO NOTHING RETURNING id",
        )
        .bind(name)
        .bind(&slug)
        .fetch_optional(&mut *tx)
        .await?;
        match created {
            Some(id) => break id,
            None => slug = format!("{base}-{}", &Token::random().reveal()[..6]),
        }
    };
    add_member(&mut tx, id, user_id, Role::Owner).await?;
    audit::record(&mut tx, id, user_id, "organization.created", id, json!({})).await?;
    tx.commit().await?;
    Ok(slug)
}

pub(crate) async fn add_member(
    conn: &mut PgConnection,
    organization_id: Uuid,
    user_id: Uuid,
    role: Role,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO organization_members (organization_id, user_id, role) VALUES ($1, $2, $3)",
    )
    .bind(organization_id)
    .bind(user_id)
    .bind(role.as_str())
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Member {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    #[sqlx(try_from = "String")]
    pub role: Role,
    pub joined_at: DateTime<Utc>,
}

pub async fn members(pool: &PgPool, org: &Membership) -> Result<Vec<Member>> {
    Ok(sqlx::query_as(
        "SELECT u.id, u.name, u.email, m.role, m.created_at AS joined_at
         FROM organization_members m JOIN users u ON u.id = m.user_id
         WHERE m.organization_id = $1 ORDER BY lower(u.name), u.id",
    )
    .bind(org.organization_id)
    .fetch_all(pool)
    .await?)
}

pub async fn set_role(pool: &PgPool, org: &Membership, user_id: Uuid, role: Role) -> Result<()> {
    let mut tx = pool.begin().await?;
    let roles = lock_roles(&mut tx, org).await?;
    let (actor, current) = (roles.of(org.user_id)?, roles.of(user_id)?);
    if !actor.can_assign(current) || !actor.can_assign(role) {
        return Err(Error::Forbidden);
    }
    if role != Role::Owner {
        roles.keeps_an_owner_without(user_id)?;
    }
    sqlx::query(
        "UPDATE organization_members SET role = $3 WHERE organization_id = $1 AND user_id = $2",
    )
    .bind(org.organization_id)
    .bind(user_id)
    .bind(role.as_str())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        org.organization_id,
        org.user_id,
        "member.role_changed",
        user_id,
        json!({ "from": current, "to": role }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Removes a member. Anyone may remove themselves.
pub async fn remove_member(pool: &PgPool, org: &Membership, user_id: Uuid) -> Result<()> {
    let mut tx = pool.begin().await?;
    let roles = lock_roles(&mut tx, org).await?;
    let current = roles.of(user_id)?;
    if user_id != org.user_id && !roles.of(org.user_id)?.can_assign(current) {
        return Err(Error::Forbidden);
    }
    roles.keeps_an_owner_without(user_id)?;
    sqlx::query("DELETE FROM organization_members WHERE organization_id = $1 AND user_id = $2")
        .bind(org.organization_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        org.organization_id,
        org.user_id,
        "member.removed",
        user_id,
        json!({ "role": current }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

struct Roles(Vec<(Uuid, Role)>);

/// Reads everyone's role and blocks other changes until the transaction ends.
/// Without this, two owners could demote each other at the same moment.
async fn lock_roles(conn: &mut PgConnection, org: &Membership) -> Result<Roles> {
    sqlx::query("SELECT 1 FROM organizations WHERE id = $1 FOR UPDATE")
        .bind(org.organization_id)
        .execute(&mut *conn)
        .await?;
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT user_id, role FROM organization_members WHERE organization_id = $1")
            .bind(org.organization_id)
            .fetch_all(conn)
            .await?;
    rows.into_iter()
        .map(|(id, role)| Ok((id, Role::try_from(role).map_err(decode_error)?)))
        .collect::<Result<_>>()
        .map(Roles)
}

fn decode_error(message: String) -> Error {
    Error::Database(sqlx::Error::Decode(message.into()))
}

impl Roles {
    fn of(&self, user_id: Uuid) -> Result<Role> {
        self.0
            .iter()
            .find(|(id, _)| *id == user_id)
            .map(|(_, role)| *role)
            .ok_or(Error::NotFound)
    }

    fn keeps_an_owner_without(&self, user_id: Uuid) -> Result<()> {
        let owner_remains = self
            .0
            .iter()
            .any(|(id, role)| *id != user_id && *role == Role::Owner);
        if owner_remains || self.of(user_id)? != Role::Owner {
            Ok(())
        } else {
            Err(Error::LastOwner)
        }
    }
}

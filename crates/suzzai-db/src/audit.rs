use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::Result;

/// Records a security-relevant action. Call it in the same transaction as the
/// change, so that neither can exist without the other.
pub(crate) async fn record(
    conn: &mut PgConnection,
    organization_id: Uuid,
    actor_id: Uuid,
    action: &str,
    target_id: Uuid,
    metadata: Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO audit_logs (organization_id, actor_id, action, target_id, metadata)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(organization_id)
    .bind(actor_id)
    .bind(action)
    .bind(target_id)
    .bind(metadata)
    .execute(conn)
    .await?;
    Ok(())
}

//! Sends notifications.

use suzzai_core::{report::Message, vault::Vault};
use suzzai_db::{
    PgPool,
    notifications::{self, Task},
};
use suzzai_providers::notify::{Address, Error, Notifier};
use uuid::Uuid;

/// An error means that the job should be tried again.
pub async fn run(
    db: &PgPool,
    notifier: &Notifier,
    vault: Option<Vault>,
    public_url: &str,
    id: Uuid,
) -> Result<(), String> {
    let Some(task) = notifications::begin(db, id).await.map_err(text)? else {
        return Ok(());
    };
    match deliver(notifier, vault, public_url, id, &task).await {
        Ok(()) => notifications::sent(db, id).await.map_err(text),
        Err(error) if error.retry => {
            let postponed = notifications::postpone(db, id, &error.message).await;
            postponed.map_err(text)?;
            Err(error.message)
        }
        Err(error) => {
            tracing::warn!(notification = %id, reason = error.message, "a notification failed");
            let failed = notifications::fail(db, id, Some(&error.message)).await;
            failed.map_err(text)
        }
    }
}

async fn deliver(
    notifier: &Notifier,
    vault: Option<Vault>,
    public_url: &str,
    id: Uuid,
    task: &Task,
) -> Result<(), Error> {
    let address = match (&task.email, &task.encrypted_webhook) {
        (Some(email), _) => Address::Email(email.clone()),
        (None, sealed) => {
            let webhook = sealed.as_ref().zip(vault);
            let webhook =
                webhook.and_then(|(sealed, vault)| vault.open(task.organization_id, sealed));
            Address::Slack(webhook.ok_or_else(|| {
                Error {
                    message: "The saved webhook can't be read, because SUZZAI_ENCRYPTION_KEY has \
                          changed or is missing. Enter the webhook again."
                        .to_owned(),
                    retry: false,
                }
            })?)
        }
    };
    let base = format!(
        "{}/orgs/{}",
        public_url.trim_end_matches('/'),
        task.organization_slug
    );
    let message = match &task.incident {
        Some((id, incident)) => {
            Message::about(task.kind, incident, format!("{base}/incidents/{id}"))
        }
        None => Message::test(format!("{base}/notifications")),
    };
    notifier.send(&address, id, &message).await
}

fn text(error: suzzai_db::Error) -> String {
    error.to_string()
}

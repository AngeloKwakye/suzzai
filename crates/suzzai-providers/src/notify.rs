//! Delivers notifications.

mod email;
mod slack;

use std::time::Duration;

pub use email::Mailer;
use suzzai_core::{redact, report::Message};
use uuid::Uuid;

/// Must be shorter than the time a worker may hold a job.
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REASON_CHARS: usize = 300;

pub enum Address {
    /// The address of an incoming webhook, which is a secret.
    Slack(String),
    Email(String),
}

#[derive(Debug, PartialEq)]
pub struct Error {
    /// Can be shown to people. Contains no credentials.
    pub message: String,
    /// Whether it may work later.
    pub retry: bool,
}

impl Error {
    fn new(message: &str, reason: &str, retry: bool) -> Self {
        let reason: String = redact::text(reason.trim())
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_REASON_CHARS)
            .collect();
        let message = if reason.is_empty() {
            format!("{message}.")
        } else {
            format!("{message}: {reason}")
        };
        Self { message, retry }
    }
}

/// Sends messages to people. Cheap to clone.
#[derive(Clone)]
pub struct Notifier {
    http: reqwest::Client,
    mailer: Option<Mailer>,
    /// Replaces Slack's address in tests.
    slack: Option<String>,
}

impl Notifier {
    pub fn new(mailer: Option<Mailer>) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            http,
            mailer,
            slack: None,
        })
    }

    /// Sends Slack messages to another server, for tests.
    #[must_use]
    pub fn with_slack_at(mut self, origin: &str) -> Self {
        self.slack = Some(origin.to_owned());
        self
    }

    /// Makes one attempt. `id` stays the same when a notification is repeated,
    /// so that mail programs can recognize a duplicate.
    pub async fn send(&self, to: &Address, id: Uuid, message: &Message) -> Result<(), Error> {
        match to {
            Address::Slack(webhook) => {
                slack::send(&self.http, self.slack.as_deref(), webhook, message).await
            }
            Address::Email(address) => match &self.mailer {
                Some(mailer) => mailer.send(address, id, message).await,
                None => Err(Error::new(
                    "This server can't send email. Set SUZZAI_SMTP_URL and SUZZAI_MAIL_FROM",
                    "",
                    false,
                )),
            },
        }
    }
}

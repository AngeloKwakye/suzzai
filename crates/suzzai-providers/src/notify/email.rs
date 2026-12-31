//! Email through an SMTP server.

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{Mailbox, header::ContentType},
};
use reqwest::Url;
use suzzai_core::report::Message;
use uuid::Uuid;

use super::{Error, TIMEOUT};

/// The mail server that suzzai sends through. Cheap to clone.
#[derive(Clone)]
pub struct Mailer {
    smtp: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl Mailer {
    /// The error doesn't repeat the URL, because it can contain a password.
    pub fn new(url: &str, from: &str) -> Result<Self, &'static str> {
        const URL: &str = "SUZZAI_SMTP_URL is not valid. Examples: \
                           smtps://user:password@mail.example.com, \
                           smtp://user:password@mail.example.com?tls=required";
        let from = from
            .parse()
            .map_err(|_| "SUZZAI_MAIL_FROM is not a valid email address")?;
        let parsed: Url = url.parse().map_err(|_| URL)?;
        let encrypted = parsed.scheme() == "smtps"
            || parsed
                .query_pairs()
                .any(|(k, v)| k == "tls" && v == "required");
        if parsed.password().is_some() && !encrypted {
            return Err(
                "SUZZAI_SMTP_URL would send its password without encryption. \
                        Use smtps://, or add ?tls=required",
            );
        }
        let smtp = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
            .map_err(|_| URL)?
            .timeout(Some(TIMEOUT))
            .build();
        Ok(Self { smtp, from })
    }

    pub(super) async fn send(&self, to: &str, id: Uuid, message: &Message) -> Result<(), Error> {
        let to = to
            .parse()
            .map_err(|_| Error::new("The email address is not valid", "", false))?;
        let email = lettre::Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(None, to))
            .subject(&message.headline)
            .message_id(Some(format!("<{id}@{}>", self.from.email.domain())))
            // Plain text can't hide where a link goes, or load anything.
            .header(ContentType::TEXT_PLAIN)
            .body(text(message))
            .map_err(|_| Error::new("The email could not be written", "", false))?;
        let sent = tokio::time::timeout(2 * TIMEOUT, self.smtp.send(email)).await;
        match sent {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => {
                let message = if error.status().is_some() {
                    "The mail server rejected the message"
                } else {
                    "The mail server could not be reached"
                };
                let retry = !error.is_permanent();
                Err(Error::new(message, &error.to_string(), retry))
            }
            Err(_) => Err(Error::new("The mail server took too long", "", true)),
        }
    }
}

fn text(message: &Message) -> String {
    let mut parts = vec![message.headline.clone()];
    if !message.facts.is_empty() {
        let facts = message.facts.iter();
        let facts: Vec<_> = facts
            .map(|(name, value)| format!("{name}: {value}"))
            .collect();
        parts.push(facts.join("\n"));
    }
    for (heading, body) in &message.sections {
        parts.push(match *heading {
            "" => body.clone(),
            heading => format!("{heading}\n{body}"),
        });
    }
    parts.push(format!("{}: {}", message.link.label, message.link.url));
    parts.join("\n\n") + "\n"
}

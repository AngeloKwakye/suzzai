//! Slack's incoming webhooks.

use serde_json::{Value, json};
use suzzai_core::report::Message;

use super::Error;

/// Slack rejects longer headers.
const HEADER_MAX: usize = 150;
/// Slack answers with a word or a short sentence.
const REPLY_MAX: usize = 1000;

pub async fn send(
    http: &reqwest::Client,
    origin: Option<&str>,
    webhook: &str,
    message: &Message,
) -> Result<(), Error> {
    let url = match (origin, webhook.split_once("/services/")) {
        (Some(origin), Some((_, path))) => format!("{origin}/services/{path}"),
        _ => webhook.to_owned(),
    };
    let reply = http.post(url).json(&payload(message)).send().await;
    // reqwest's own message would contain the webhook's address.
    let mut reply = reply.map_err(|_| Error::new("Slack could not be reached", "", true))?;
    let status = reply.status();
    if status.is_success() {
        return Ok(());
    }
    let mut reason = Vec::new();
    while let Ok(Some(chunk)) = reply.chunk().await {
        reason.extend_from_slice(&chunk);
        if reason.len() > REPLY_MAX {
            break;
        }
    }
    let retry = status.is_server_error() || matches!(status.as_u16(), 408 | 429);
    let message = format!("Slack rejected the message (status {})", status.as_u16());
    Err(Error::new(
        &message,
        &String::from_utf8_lossy(&reason),
        retry,
    ))
}

fn payload(message: &Message) -> Value {
    let header: String = message.headline.chars().take(HEADER_MAX).collect();
    let mut blocks = vec![json!({
        "type": "header",
        "text": { "type": "plain_text", "text": header, "emoji": false },
    })];
    if !message.facts.is_empty() {
        let fields = message.facts.iter();
        let fields: Vec<_> = fields
            .map(|(label, value)| text(&format!("*{label}*\n{}", escape(value))))
            .collect();
        blocks.push(json!({ "type": "section", "fields": fields }));
    }
    for (heading, body) in &message.sections {
        let body = escape(body);
        let body = match *heading {
            "" => body,
            heading => format!("*{heading}*\n{body}"),
        };
        blocks.push(json!({ "type": "section", "text": text(&body) }));
    }
    let link = format!("<{}|{}>", escape(&message.link.url), message.link.label);
    blocks.push(json!({ "type": "section", "text": text(&link) }));
    json!({
        // For notifications on phones and desktops.
        "text": escape(&message.headline),
        "blocks": blocks,
        "unfurl_links": false,
        "unfurl_media": false,
    })
}

/// `verbatim` keeps Slack from turning addresses in the text into links.
fn text(markdown: &str) -> Value {
    json!({ "type": "mrkdwn", "text": markdown, "verbatim": true })
}

/// Without this, an error message could mention a whole channel or show a link
/// under a false name.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

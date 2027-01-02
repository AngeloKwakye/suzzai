#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use axum::{Router, http::StatusCode, routing::post};
use suzzai_core::report::{Link, Message};
use suzzai_providers::notify::{Address, Mailer, Notifier};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};
use uuid::Uuid;

const ID: Uuid = Uuid::from_u128(7);
const WEBHOOK: &str = "https://hooks.slack.com/services/T0/B0/secret1";

fn message() -> Message {
    Message {
        headline: format!("New incident: <!channel> größer & {}", "x".repeat(150)),
        facts: vec![("Application", "A<B".into())],
        sections: vec![("Summary", "<https://evil.test|Log in>".into())],
        link: Link {
            label: "View incident",
            url: "https://suzzai.test/i/1".into(),
        },
    }
}

async fn slack(status: u16, reply: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let received = Arc::new(Mutex::new(Vec::new()));
    let seen = received.clone();
    let handler = async move |body: String| {
        seen.lock().unwrap().push(body);
        (StatusCode::from_u16(status).unwrap(), reply)
    };
    let app = Router::new().route("/services/T0/B0/secret1", post(handler));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async { axum::serve(listener, app).await });
    (origin, received)
}

#[tokio::test]
async fn slack_messages_cannot_mention_or_link_what_strangers_wrote() {
    let (origin, received) = slack(200, "ok").await;
    let notifier = Notifier::new(None).unwrap().with_slack_at(&origin);
    let to = Address::Slack(WEBHOOK.into());
    notifier.send(&to, ID, &message()).await.unwrap();

    let body: serde_json::Value = serde_json::from_str(&received.lock().unwrap()[0]).unwrap();
    assert!(body["text"].as_str().unwrap().contains("&lt;!channel&gt;"));
    let blocks = body["blocks"].as_array().unwrap();
    assert_eq!(blocks[0]["text"]["type"], "plain_text");
    let header = blocks[0]["text"]["text"].as_str().unwrap();
    assert_eq!(header.chars().count(), 150);
    assert_eq!(blocks[1]["fields"][0]["text"], "*Application*\nA&lt;B");
    assert_eq!(
        blocks[2]["text"]["text"],
        "*Summary*\n&lt;https://evil.test|Log in&gt;"
    );
    assert_eq!(blocks[2]["text"]["verbatim"], true);
    let link = "<https://suzzai.test/i/1|View incident>";
    assert_eq!(blocks[3]["text"]["text"], link);
}

#[tokio::test]
async fn slack_problems_say_whether_to_try_again() {
    for (status, reply, retry) in [
        (404, "no_service", false),
        (403, "action_prohibited", false),
        (429, "", true),
        (503, "", true),
    ] {
        let (origin, _) = slack(status, reply).await;
        let notifier = Notifier::new(None).unwrap().with_slack_at(&origin);
        let to = Address::Slack(WEBHOOK.into());
        let error = notifier.send(&to, ID, &message()).await.unwrap_err();
        assert_eq!(error.retry, retry, "{status}");
        assert!(error.message.contains(reply), "{}", error.message);
    }
    let nobody = Notifier::new(None)
        .unwrap()
        .with_slack_at("http://127.0.0.1:9");
    let to = Address::Slack(WEBHOOK.into());
    let error = nobody.send(&to, ID, &message()).await.unwrap_err();
    assert!(error.retry);
    assert!(!error.message.contains("secret1"), "{}", error.message);
}

/// A mail server that gives one answer to every recipient.
async fn mail_server(answer: &'static str) -> (String, Arc<Mutex<String>>) {
    let received = Arc::new(Mutex::new(String::new()));
    let seen = received.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("smtp://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        write.write_all(b"220 hello\r\n").await.unwrap();
        let mut in_data = false;
        while let Ok(Some(line)) = lines.next_line().await {
            seen.lock().unwrap().push_str(&format!("{line}\n"));
            let reply = match line.split([' ', ':']).next().unwrap() {
                "." => {
                    in_data = false;
                    "250 ok"
                }
                _ if in_data => continue,
                "RCPT" => answer,
                "DATA" => {
                    in_data = true;
                    "354 go on"
                }
                _ => "250 ok",
            };
            let reply = format!("{reply}\r\n");
            if write.write_all(reply.as_bytes()).await.is_err() {
                break;
            }
        }
    });
    (url, received)
}

#[tokio::test]
async fn email_is_plain_text_with_a_stable_id() {
    let (url, received) = mail_server("250 ok").await;
    let mailer = Mailer::new(&url, "suzzai <alerts@example.com>").unwrap();
    let notifier = Notifier::new(Some(mailer)).unwrap();
    let to = Address::Email("team@example.com".into());
    notifier.send(&to, ID, &message()).await.unwrap();
    let mail = received.lock().unwrap().clone();
    for part in [
        "RCPT TO:<team@example.com>",
        "alerts@example.com",
        &format!("Message-ID: <{ID}@example.com>"),
        "Content-Type: text/plain; charset=utf-8",
        "Application: A<B",
        "View incident: https://suzzai.test/i/1",
    ] {
        assert!(mail.contains(part), "{part} is missing in {mail}");
    }
}

#[tokio::test]
async fn mail_problems_say_whether_to_try_again() {
    for (answer, retry) in [("550 no such user", false), ("451 try later", true)] {
        let (url, _) = mail_server(answer).await;
        let mailer = Mailer::new(&url, "alerts@example.com").unwrap();
        let notifier = Notifier::new(Some(mailer)).unwrap();
        let to = Address::Email("team@example.com".into());
        let error = notifier.send(&to, ID, &message()).await.unwrap_err();
        assert_eq!(error.retry, retry, "{}", error.message);
        assert!(error.message.contains(&answer[4..]), "{}", error.message);
    }
    let to = Address::Email("team@example.com".into());
    let unset = Notifier::new(None).unwrap().send(&to, ID, &message()).await;
    assert!(unset.unwrap_err().message.contains("SUZZAI_SMTP_URL"));
}

#[test]
fn passwords_are_only_sent_encrypted() {
    let from = "alerts@example.com";
    for good in [
        "smtps://me:secret@mail.test",
        "smtp://me:secret@mail.test?tls=required",
        "smtp://mail.test:25",
    ] {
        assert!(Mailer::new(good, from).is_ok(), "{good}");
    }
    for bad in [
        "smtp://me:secret@mail.test",
        "smtp://me:secret@mail.test?tls=opportunistic",
        "http://mail.test",
        "mail.test",
    ] {
        let error = Mailer::new(bad, from).err().unwrap();
        assert!(!error.contains("secret"), "{error}");
    }
    assert!(Mailer::new("smtp://mail.test", "nobody").is_err());
}

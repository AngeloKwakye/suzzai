//! Checks what is sent to AI providers, and how their responses are read. The
//! providers are played by a local server, so no real model is involved.

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode, Uri},
};
use serde_json::{Value, json};
use suzzai_providers::{
    Network,
    ai::{Answer, Client, Connection, Error, Provider, Question, Retry, Usage},
};

struct Received {
    path: String,
    headers: HeaderMap,
    body: Value,
}

/// Asks a provider that gives this response, and returns what it was sent.
async fn ask(
    provider: Provider,
    model: &str,
    status: u16,
    response: Value,
) -> (Result<Answer, Error>, Received) {
    let received = Arc::new(Mutex::new(None));
    let seen = received.clone();
    let app = Router::new().fallback(
        async move |uri: Uri, headers: HeaderMap, Json(body): Json<Value>| {
            let path = uri.path().to_owned();
            *seen.lock().unwrap() = Some(Received {
                path,
                headers,
                body,
            });
            (StatusCode::from_u16(status).unwrap(), Json(response))
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut base_url = format!("http://{}", listener.local_addr().unwrap());
    if provider != Provider::Anthropic {
        base_url += "/v1";
    }
    let server = tokio::spawn(async { axum::serve(listener, app).await });
    let to = Connection {
        provider,
        base_url: Some(base_url),
        model: model.to_owned(),
        api_key: Some("test-key".to_owned()),
    };
    let client = Client::new(Network::Any).unwrap();
    let answer = client.ask(&to, &question(&json!({"type": "object"}))).await;
    server.abort();
    let received = received.lock().unwrap().take().unwrap();
    (answer, received)
}

fn question(schema: &Value) -> Question<'_> {
    Question {
        system: "Be brief.",
        input: "Why?",
        schema,
    }
}

fn message(stop_reason: &str) -> Value {
    json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": [
            {"type": "thinking", "thinking": "", "signature": "x"},
            {"type": "text", "text": "{\"a\":1}"},
        ],
        "stop_reason": stop_reason, "stop_sequence": null,
        "usage": {"input_tokens": 10, "cache_read_input_tokens": 5, "output_tokens": 20},
    })
}

fn completion(finish_reason: &str, message: Value) -> Value {
    json!({
        "model": "gpt-x-2026",
        "choices": [{"index": 0, "message": message, "finish_reason": finish_reason}],
        "usage": {"prompt_tokens": 15, "completion_tokens": 20},
    })
}

const USAGE: Usage = Usage {
    input_tokens: 15,
    output_tokens: 20,
};

#[tokio::test]
async fn claude_is_asked_for_structured_output() {
    let model = "claude-opus-5-6";
    let (answer, received) = ask(Provider::Anthropic, model, 200, message("end_turn")).await;
    let answer = answer.unwrap();
    assert_eq!((answer.text.as_str(), answer.usage), ("{\"a\":1}", USAGE));
    assert_eq!(answer.model, model);

    assert_eq!(received.path, "/v1/messages");
    assert_eq!(received.headers["authorization"], "Bearer test-key");
    assert_eq!(received.body["system"], "Be brief.");
    assert_eq!(received.body["model"], model);
    assert_eq!(
        received.body["output_config"]["format"],
        json!({"type": "json_schema", "schema": {"type": "object"}})
    );
    assert_eq!(received.body["fallbacks"], "default");
    let beta = received.headers["anthropic-beta"].to_str().unwrap();
    assert!(beta.contains("server-side-fallback"));

    let haiku = "claude-haiku-5-5";
    let (_, received) = ask(Provider::Anthropic, haiku, 200, message("end_turn")).await;
    assert_eq!(received.body.get("fallbacks"), None);
}

#[tokio::test]
async fn openai_servers_are_asked_for_structured_output() {
    let reply = completion("stop", json!({"content": "{\"a\":1}"}));
    let (answer, received) = ask(Provider::OpenAiCompatible, "gpt-x", 200, reply).await;
    let answer = answer.unwrap();
    assert_eq!((answer.text.as_str(), answer.usage), ("{\"a\":1}", USAGE));
    assert_eq!(answer.model, "gpt-x-2026");

    assert_eq!(received.path, "/v1/chat/completions");
    assert_eq!(received.headers["authorization"], "Bearer test-key");
    assert_eq!(received.body["messages"][0]["role"], "system");
    assert_eq!(received.body["messages"][1]["content"], "Why?");
    let format = &received.body["response_format"]["json_schema"];
    assert_eq!(format["schema"], json!({"type": "object"}));
}

#[tokio::test]
async fn unusable_answers_are_errors_that_still_count_their_tokens() {
    for (stop_reason, retry) in [
        ("refusal", Retry::Never),
        ("max_tokens", Retry::Once),
        ("schema_enforcement_failed", Retry::Once),
    ] {
        let reply = message(stop_reason);
        let (answer, _) = ask(Provider::Anthropic, "claude-opus-5-6", 200, reply).await;
        let error = answer.unwrap_err();
        assert_eq!((error.retry, error.usage), (retry, USAGE), "{stop_reason}");
    }
    for (reply, retry) in [
        (completion("content_filter", json!({})), Retry::Never),
        (completion("stop", json!({"refusal": "No."})), Retry::Never),
        (completion("length", json!({"content": "{"})), Retry::Once),
    ] {
        let (answer, _) = ask(Provider::OpenAi, "gpt-x", 200, reply).await;
        let error = answer.unwrap_err();
        assert_eq!((error.retry, error.usage), (retry, USAGE));
    }
}

#[tokio::test]
async fn failures_are_explained_without_leaking_keys() {
    let reason = "Wrong key sk-abcdefghijklmnopqrstuvwxyz";
    let anthropic = json!({
        "type": "error", "error": {"type": "authentication_error", "message": reason},
    });
    let openai = json!({"error": {"message": reason, "type": "invalid_request_error"}});
    for (provider, body) in [(Provider::Anthropic, anthropic), (Provider::OpenAi, openai)] {
        for (status, retry) in [
            (400, Retry::Never),
            (401, Retry::Never),
            (404, Retry::Never),
            (429, Retry::Later),
            (500, Retry::Later),
            (529, Retry::Later),
        ] {
            let (answer, _) = ask(provider, "m", status, body.clone()).await;
            let error = answer.unwrap_err();
            assert_eq!(error.retry, retry, "{provider:?} {status}");
            assert!(error.message.contains("Wrong key [redacted]"), "{error:?}");
        }
    }
}

#[tokio::test]
async fn blocked_and_dead_addresses_fail() {
    let schema = json!({});
    let ask = async |network, base_url: &str| {
        let to = Connection {
            provider: Provider::OpenAiCompatible,
            base_url: Some(base_url.to_owned()),
            model: "m".to_owned(),
            api_key: None,
        };
        let client = Client::new(network).unwrap();
        client.ask(&to, &question(&schema)).await.unwrap_err()
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let literal = ask(Network::PublicOnly, &format!("http://127.0.0.1:{port}")).await;
    assert_eq!(literal.retry, Retry::Never);
    ask(Network::PublicOnly, &format!("http://localhost:{port}")).await;
    // Neither attempt got as far as connecting.
    let wait = std::time::Duration::from_millis(100);
    assert!(tokio::time::timeout(wait, listener.accept()).await.is_err());

    drop(listener);
    let dead = ask(Network::Any, &format!("http://127.0.0.1:{port}")).await;
    assert_eq!(dead.retry, Retry::Later);
}

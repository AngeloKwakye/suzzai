//! OpenAI's chat completions API, which many other servers offer too.

use reqwest::{Response, Url};
use serde::Deserialize;
use serde_json::json;

use super::{
    Answer, Connection, Error, MAX_OUTPUT_TOKENS, MAX_RESPONSE_BYTES, Question, Retry, Usage,
};
use crate::Network;

const BASE_URL: &str = "https://api.openai.com/v1";

#[derive(Deserialize)]
struct Completion {
    model: Option<String>,
    choices: Vec<Choice>,
    usage: Option<Tokens>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<String>,
    refusal: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Tokens {
    prompt_tokens: i64,
    completion_tokens: i64,
}

#[derive(Deserialize)]
struct Failure {
    error: Reason,
}

#[derive(Deserialize)]
struct Reason {
    message: String,
}

pub async fn ask(
    http: &reqwest::Client,
    network: Network,
    to: &Connection,
    question: &Question<'_>,
) -> Result<Answer, Error> {
    let base_url = to.base_url.as_deref().unwrap_or(BASE_URL);
    let url: Url = format!("{base_url}/chat/completions")
        .parse()
        .map_err(|_| Error::new("The provider's address is not valid.", Retry::Never))?;
    if !network.allows_url(&url) {
        let message = "This server doesn't allow this address for AI providers.";
        return Err(Error::new(message, Retry::Never));
    }
    let mut request = http.post(url).json(&json!({
        "model": to.model,
        "messages": [
            { "role": "system", "content": question.system },
            { "role": "user", "content": question.input },
        ],
        "max_completion_tokens": MAX_OUTPUT_TOKENS,
        "response_format": {
            "type": "json_schema",
            "json_schema": { "name": "answer", "strict": true, "schema": question.schema },
        },
    }));
    if let Some(key) = &to.api_key {
        request = request.bearer_auth(key);
    }
    let response = request.send().await?;
    let status = response.status();
    let body = read(response).await?;
    if !status.is_success() {
        let failure = serde_json::from_slice::<Failure>(&body).ok();
        let reason = failure.as_ref().map(|f| f.error.message.as_str());
        return Err(Error::from_status(status.as_u16(), reason));
    }

    let reply: Completion = serde_json::from_slice(&body).map_err(|_| Error::unreadable())?;
    let tokens = reply.usage.unwrap_or_default();
    let usage = Usage {
        input_tokens: tokens.prompt_tokens,
        output_tokens: tokens.completion_tokens,
    };
    let choice = reply.choices.into_iter().next();
    let Choice {
        message,
        finish_reason,
    } = choice.ok_or_else(Error::unreadable)?;
    match finish_reason.as_deref() {
        Some("content_filter") => Err(Error::refused(usage)),
        _ if message.refusal.is_some() => Err(Error::refused(usage)),
        Some("length") => Err(Error::cut_short(usage)),
        _ => Ok(Answer {
            text: message.content.unwrap_or_default(),
            model: reply.model.unwrap_or_else(|| to.model.clone()),
            usage,
        }),
    }
}

async fn read(mut response: Response) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(Error::unreadable());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::timeout()
        } else {
            Self::unreachable()
        }
    }
}

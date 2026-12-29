//! Asks AI models questions that have structured answers.

mod claude;
mod openai;

use std::time::Duration;

use serde_json::Value;
use suzzai_core::redact;

use crate::Network;

/// Must be shorter than the time a worker may hold a job.
const TIMEOUT: Duration = Duration::from_secs(4 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Includes the model's thinking.
const MAX_OUTPUT_TOKENS: i64 = 16_000;
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_REASON_CHARS: usize = 300;

/// Who provides a model.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Anthropic,
    #[serde(rename = "openai")]
    OpenAi,
    /// Any server with OpenAI's chat completions API, such as Ollama.
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::OpenAiCompatible => "openai_compatible",
        }
    }
}

impl TryFrom<String> for Provider {
    type Error = String;

    fn try_from(value: String) -> Result<Self, String> {
        [Self::Anthropic, Self::OpenAi, Self::OpenAiCompatible]
            .into_iter()
            .find(|provider| provider.as_str() == value)
            .ok_or_else(|| format!("unknown AI provider {value:?}"))
    }
}

/// How to reach a model.
pub struct Connection {
    pub provider: Provider,
    /// Replaces the provider's usual address.
    pub base_url: Option<String>,
    pub model: String,
    pub api_key: Option<String>,
}

pub struct Question<'a> {
    pub system: &'a str,
    pub input: &'a str,
    /// The JSON schema of the answer.
    pub schema: &'a Value,
}

#[derive(Debug)]
pub struct Answer {
    /// JSON that should match the schema, but may not.
    pub text: String,
    /// The model that answered, which can differ from the one asked.
    pub model: String,
    pub usage: Usage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Debug)]
pub struct Error {
    /// Can be shown to people. Contains no credentials.
    pub message: String,
    pub retry: Retry,
    /// Failed answers can cost money too.
    pub usage: Usage,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Retry {
    /// It would fail in the same way.
    Never,
    /// The model may do better next time, but every attempt costs money.
    Once,
    /// The provider is busy or can't be reached.
    Later,
}

impl Error {
    fn new(message: impl Into<String>, retry: Retry) -> Self {
        Self {
            message: message.into(),
            retry,
            usage: Usage::default(),
        }
    }

    fn unreachable() -> Self {
        Self::new("The AI provider could not be reached.", Retry::Later)
    }

    fn timeout() -> Self {
        Self::new("The AI provider took too long to answer.", Retry::Later)
    }

    fn unreadable() -> Self {
        let message = "The AI provider sent a response that suzzai doesn't understand.";
        Self::new(message, Retry::Once)
    }

    /// The model stopped before it was done.
    fn unfinished(message: &str, retry: Retry, usage: Usage) -> Self {
        Self {
            usage,
            ..Self::new(message, retry)
        }
    }

    fn cut_short(usage: Usage) -> Self {
        Self::unfinished("The model's answer was too long.", Retry::Once, usage)
    }

    fn refused(usage: Usage) -> Self {
        let message = "The model declined to analyze this incident.";
        Self::unfinished(message, Retry::Never, usage)
    }

    fn from_status(status: u16, reason: Option<&str>) -> Self {
        let (message, retry) = match status {
            401 | 403 => ("The AI provider rejected the API key", Retry::Never),
            404 => ("The AI provider doesn't know this model", Retry::Never),
            429 => ("The AI provider's usage limit is reached", Retry::Later),
            408 | 409 | 500.. => ("The AI provider has a problem", Retry::Later),
            _ => ("The AI provider rejected the request", Retry::Never),
        };
        let reason: String = redact::text(reason.unwrap_or_default().trim())
            .replace('\0', "")
            .chars()
            .take(MAX_REASON_CHARS)
            .collect();
        let message = if reason.is_empty() {
            format!("{message} (status {status}).")
        } else {
            format!("{message} (status {status}): {reason}")
        };
        Self::new(message, retry)
    }
}

/// Connects to AI providers. Cheap to clone.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    network: Network,
}

impl Client {
    pub fn new(network: Network) -> Result<Self, reqwest::Error> {
        let mut http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            // A redirect could lead to an address that isn't allowed.
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(network);
        if network == Network::PublicOnly {
            // A proxy would resolve names itself.
            http = http.no_proxy();
        }
        Ok(Self {
            http: http.build()?,
            network,
        })
    }

    /// Sends one request, without retrying.
    pub async fn ask(&self, to: &Connection, question: &Question<'_>) -> Result<Answer, Error> {
        match to.provider {
            Provider::Anthropic => claude::ask(to, question).await,
            Provider::OpenAi | Provider::OpenAiCompatible => {
                openai::ask(&self.http, self.network, to, question).await
            }
        }
    }
}

//! Anthropic's Claude models, through its official SDK.

use anthropic::{
    CallError, Client,
    types::beta::messages::{
        BetaFallbacksParam, BetaJsonOutputFormat, BetaMessageParam, BetaOutputConfig,
        BetaStopReason, MessageCreateParams,
    },
};

use super::{
    Answer, CONNECT_TIMEOUT, Connection, Error, MAX_OUTPUT_TOKENS, MAX_RESPONSE_BYTES, Question,
    Retry, TIMEOUT, Usage,
};

const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

pub async fn ask(to: &Connection, question: &Question<'_>) -> Result<Answer, Error> {
    let mut client = Client::builder()
        .api_key(to.api_key.as_deref().unwrap_or_default())
        .timeout(TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .max_response_bytes(MAX_RESPONSE_BYTES)
        .max_redirects(0)
        // The job queue retries, so that a worker never holds a job too long.
        .max_retries(0);
    if let Some(base_url) = &to.base_url {
        client = client.base_url(base_url);
    }
    let client = client
        .build()
        .map_err(|_| Error::new("The API key contains invalid characters.", Retry::Never))?;

    // Thinking and effort keep each model's defaults, because not every model
    // accepts the same values.
    let format = BetaJsonOutputFormat::new(question.schema.clone());
    let mut params = MessageCreateParams::new(
        to.model.as_str(),
        [BetaMessageParam::user(question.input)],
        MAX_OUTPUT_TOKENS,
    )
    .system(question.system)
    .output_config(BetaOutputConfig::new().format(format));
    if can_fall_back(&to.model) {
        params = params
            .add_beta(FALLBACK_BETA)
            .fallbacks(BetaFallbacksParam::Default);
    }

    let message = client.beta().messages().create(params).await?;
    let count = |tokens: Option<i64>| tokens.unwrap_or_default();
    let usage = Usage {
        input_tokens: message.usage.input_tokens
            + count(message.usage.cache_creation_input_tokens)
            + count(message.usage.cache_read_input_tokens),
        output_tokens: message.usage.output_tokens,
    };
    match message.stop_reason {
        Some(BetaStopReason::EndTurn) => Ok(Answer {
            text: message.text(),
            model: message.model.to_string(),
            usage,
        }),
        Some(BetaStopReason::Refusal) => Err(Error::refused(usage)),
        Some(BetaStopReason::MaxTokens) => Err(Error::cut_short(usage)),
        _ => Err(Error::unfinished(
            "The model did not finish its answer.",
            Retry::Once,
            usage,
        )),
    }
}

/// These models sometimes decline harmless questions, for example about
/// security errors. Anthropic can then ask another model in the same request.
fn can_fall_back(model: &str) -> bool {
    [
        "claude-opus-5",
        "claude-fable-5",
        "claude-sonnet-5-5",
        "claude-sonnet-5-6",
    ]
    .iter()
    .any(|prefix| model.starts_with(prefix))
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        match error {
            CallError::Api(error) => Self::from_status(error.status().as_u16(), error.message()),
            CallError::Timeout(_) => Self::timeout(),
            CallError::Connection(_) => Self::unreachable(),
            _ => Self::unreadable(),
        }
    }
}

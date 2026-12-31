//! Carries out AI investigations.

use suzzai_core::vault::Vault;
use suzzai_db::{
    PgPool,
    investigations::{self, Next, Task, Tokens},
};
use suzzai_providers::ai::{self, Connection, Question, Retry, Usage};
use uuid::Uuid;

/// While the provider is busy. With the queue's waits, this takes a minute.
const MAX_ATTEMPTS: i32 = 6;

struct Failure {
    message: String,
    retry: Retry,
    usage: Usage,
}

impl Failure {
    fn permanent(message: &str) -> Self {
        Self {
            message: message.to_owned(),
            retry: Retry::Never,
            usage: Usage::default(),
        }
    }
}

/// An error means that the job should be tried again.
pub async fn run(
    db: &PgPool,
    client: &ai::Client,
    vault: Option<Vault>,
    id: Uuid,
    attempts: i32,
) -> Result<(), String> {
    let task = match investigations::begin(db, id).await.map_err(text)? {
        Next::Ask(task) => task,
        Next::Impossible(reason) => {
            let nothing = Tokens::default();
            return investigations::fail(db, id, reason, nothing)
                .await
                .map_err(text);
        }
        Next::Nothing => return Ok(()),
    };
    let failure = match ask(client, vault, &task).await {
        Ok((analysis, answer)) => {
            let used = tokens(answer.usage);
            return investigations::complete(db, id, &analysis, &answer.model, used)
                .await
                .map_err(text);
        }
        Err(failure) => failure,
    };
    let used = tokens(failure.usage);
    let again = match failure.retry {
        Retry::Never => false,
        Retry::Once => attempts < 2,
        Retry::Later => attempts < MAX_ATTEMPTS,
    };
    if again {
        let postponed = investigations::postpone(db, id, &failure.message, used).await;
        postponed.map_err(text)?;
        Err(failure.message)
    } else {
        tracing::warn!(investigation = %id, reason = failure.message, "an investigation failed");
        investigations::fail(db, id, &failure.message, used)
            .await
            .map_err(text)
    }
}

async fn ask(
    client: &ai::Client,
    vault: Option<Vault>,
    task: &Task,
) -> Result<(suzzai_core::investigation::Analysis, ai::Answer), Failure> {
    let api_key = match &task.encrypted_key {
        None => None,
        Some(sealed) => Some(
            vault
                .and_then(|vault| vault.open(task.organization_id, sealed))
                .ok_or_else(|| {
                    Failure::permanent(
                        "The saved API key can't be read, because SUZZAI_ENCRYPTION_KEY has \
                         changed or is missing. Enter the API key again.",
                    )
                })?,
        ),
    };
    let to = Connection {
        provider: task
            .provider
            .clone()
            .try_into()
            .map_err(|error: String| Failure::permanent(&error))?,
        base_url: task.base_url.clone(),
        model: task.model.clone(),
        api_key,
    };
    let prompt = task.context.prompt();
    let question = Question {
        system: prompt.system,
        input: &prompt.input,
        schema: &prompt.schema,
    };
    let answer = client.ask(&to, &question).await.map_err(|error| Failure {
        message: error.message,
        retry: error.retry,
        usage: error.usage,
    })?;
    match task.context.check(&answer.text) {
        Ok(analysis) => Ok((analysis, answer)),
        Err(problem) => Err(Failure {
            message: format!("The model's answer can't be used: {problem}."),
            retry: Retry::Once,
            usage: answer.usage,
        }),
    }
}

fn tokens(usage: Usage) -> Tokens {
    Tokens {
        input: usage.input_tokens,
        output: usage.output_tokens,
    }
}

fn text(error: suzzai_db::Error) -> String {
    error.to_string()
}

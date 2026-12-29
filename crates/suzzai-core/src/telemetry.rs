//! The event contract, `packages/contracts/schemas/telemetry-event-v1.json`.

mod fingerprint;

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::redact;

const SCHEMA_VERSION: &str = "1.0";
const LABEL_MAX: usize = 200;
const TEXT_MAX: usize = 8192;
const STACK_TRACE_MAX: usize = 65536;
const METHOD_MAX: usize = 20;
const PATH_MAX: usize = 2048;
const TAGS_MAX: usize = 32;
const TAG_NAME_MAX: usize = 64;
const TAG_VALUE_MAX: usize = 256;

/// A valid event without known secrets. Can only be made by [`Event::parse`].
#[derive(Debug, Serialize, Deserialize)]
pub struct Event {
    schema_version: String,
    pub event_id: Uuid,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub severity: Severity,
    pub occurred_at: DateTime<Utc>,
    sdk: Sdk,
    service: Service,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    exception: Option<Exception>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<HttpRequest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    job: Option<Job>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<User>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    tags: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Exception,
    Log,
    JobFailure,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exception => "exception",
            Self::Log => "log",
            Self::JobFailure => "job_failure",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Debug,
    Info,
    Warning,
    Error,
    Critical,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Sdk {
    name: String,
    version: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Service {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    framework: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Exception {
    #[serde(rename = "type")]
    kind: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    stack_trace: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct HttpRequest {
    method: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Job {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    queue: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attempts: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
struct User {
    id: String,
}

impl Event {
    /// Checks an event and removes secrets from it. The error says what is
    /// wrong without repeating the event's content.
    pub fn parse(value: Value) -> Result<Self, String> {
        let mut event: Self =
            serde_json::from_value(value).map_err(|_| "does not match the event schema")?;
        event.check()?;
        event.clean();
        Ok(event)
    }

    /// One line that describes the event in a list.
    pub fn title(&self) -> String {
        let title = match (&self.exception, &self.message) {
            (Some(e), _) => format!("{}: {}", e.kind, e.message),
            (None, Some(message)) => message.clone(),
            (None, None) => self.kind.as_str().to_owned(),
        };
        title
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(LABEL_MAX)
            .collect()
    }

    /// The parts that help to find a cause, without what identifies a person
    /// or a single request.
    pub fn for_analysis(&self) -> Value {
        serde_json::json!({
            "type": self.kind,
            "severity": self.severity,
            "service": self.service,
            "message": self.message,
            "exception": self.exception,
            "request": self.request.as_ref().map(|request| {
                serde_json::json!({ "method": request.method, "path": request.path })
            }),
            "job": self.job,
            "tags": self.tags,
        })
    }

    fn check(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err("unsupported schema_version".to_owned());
        }
        let missing = match self.kind {
            Kind::Exception if self.exception.is_none() => Some("exception"),
            Kind::Log if self.message.is_none() => Some("message"),
            Kind::JobFailure if self.exception.is_none() => Some("exception"),
            Kind::JobFailure if self.job.is_none() => Some("job"),
            _ => None,
        };
        if let Some(field) = missing {
            return Err(format!("{field} is required for this type of event"));
        }

        let service = &self.service;
        label("sdk.name", Some(&self.sdk.name))?;
        label("sdk.version", Some(&self.sdk.version))?;
        label("service.name", Some(&service.name))?;
        label("service.version", service.version.as_ref())?;
        label("service.runtime", service.runtime.as_ref())?;
        label("service.framework", service.framework.as_ref())?;
        if let Some(message) = &self.message {
            length("message", message, 1, TEXT_MAX)?;
        }
        if let Some(exception) = &self.exception {
            label("exception.type", Some(&exception.kind))?;
            length("exception.message", &exception.message, 0, TEXT_MAX)?;
            let trace = exception.stack_trace.as_deref().unwrap_or_default();
            length("exception.stack_trace", trace, 0, STACK_TRACE_MAX)?;
        }
        if let Some(request) = &self.request {
            length("request.method", &request.method, 1, METHOD_MAX)?;
            length("request.path", &request.path, 1, PATH_MAX)?;
            label("request.request_id", request.request_id.as_ref())?;
        }
        if let Some(job) = &self.job {
            label("job.name", Some(&job.name))?;
            label("job.queue", job.queue.as_ref())?;
            if job.attempts.is_some_and(|attempts| attempts > 1_000_000) {
                return Err("job.attempts is too large".to_owned());
            }
        }
        label("user.id", self.user.as_ref().map(|user| &user.id))?;
        if self.tags.len() > TAGS_MAX {
            return Err(format!("tags has more than {TAGS_MAX} entries"));
        }
        for (name, value) in &self.tags {
            length("a tag name", name, 1, TAG_NAME_MAX)?;
            length("a tag value", value, 0, TAG_VALUE_MAX)?;
        }
        Ok(())
    }

    fn clean(&mut self) {
        let service = &mut self.service;
        for field in [Some(&mut self.sdk.name), Some(&mut self.sdk.version)]
            .into_iter()
            .chain([Some(&mut service.name), service.version.as_mut()])
            .chain([service.runtime.as_mut(), service.framework.as_mut()])
            .chain([self.message.as_mut()])
            .chain(self.exception.iter_mut().flat_map(|e| {
                [
                    Some(&mut e.kind),
                    Some(&mut e.message),
                    e.stack_trace.as_mut(),
                ]
            }))
            .chain(self.request.iter_mut().flat_map(|r| {
                // Query strings often hold secrets and personal data.
                if let Some(end) = r.path.find(['?', '#']) {
                    r.path.truncate(end);
                }
                [
                    Some(&mut r.method),
                    Some(&mut r.path),
                    r.request_id.as_mut(),
                ]
            }))
            .chain(
                self.job
                    .iter_mut()
                    .flat_map(|j| [Some(&mut j.name), j.queue.as_mut()]),
            )
            .chain(self.user.iter_mut().map(|u| Some(&mut u.id)))
            .flatten()
        {
            *field = redact::text(&without_nul(field));
        }
        self.tags = std::mem::take(&mut self.tags)
            .into_iter()
            .map(|(name, value)| {
                let value = redact::named(&name, &without_nul(&value));
                (redact::text(&without_nul(&name)), value)
            })
            .collect();
    }
}

/// PostgreSQL can't store NUL characters.
fn without_nul(text: &str) -> String {
    text.replace('\0', "")
}

fn label(field: &str, value: Option<&String>) -> Result<(), String> {
    value.map_or(Ok(()), |value| length(field, value, 1, LABEL_MAX))
}

fn length(field: &str, value: &str, min: usize, max: usize) -> Result<(), String> {
    match value.chars().count() {
        n if n < min => Err(format!("{field} is empty")),
        n if n > max => Err(format!("{field} is longer than {max} characters")),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use serde_json::json;

    use super::*;

    fn contracts(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/contracts")
            .join(path)
    }

    fn read(path: PathBuf) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn agrees_with_the_published_schema() {
        let schema = read(contracts("schemas/telemetry-event-v1.json"));
        let schema = jsonschema::options()
            .should_validate_formats(true)
            .build(&schema)
            .unwrap();
        for (folder, valid) in [("examples/valid", true), ("examples/invalid", false)] {
            let mut count = 0;
            for file in fs::read_dir(contracts(folder)).unwrap() {
                let path = file.unwrap().path();
                let example = read(path.clone());
                assert_eq!(schema.is_valid(&example), valid, "schema: {path:?}");
                assert_eq!(Event::parse(example).is_ok(), valid, "server: {path:?}");
                count += 1;
            }
            assert!(count >= 4, "{folder} has {count} examples");
        }
    }

    #[test]
    fn removes_secrets_unknown_fields_and_characters_it_cannot_store() {
        let mut input = read(contracts("examples/valid/exception.json"));
        input["exception"]["message"] = json!("bad\u{0} postgres://a:hunter2@db/x");
        input["exception"]["stack_trace"] = json!("password=hunter2");
        input["request"]["path"] = json!("/reset?email=ada@example.com");
        input["tags"] = json!({"db_password": "hunter2", "region": "eu"});
        input["cookies"] = json!("hunter2");
        let stored = serde_json::to_value(Event::parse(input).unwrap()).unwrap();
        assert!(!stored.to_string().contains("hunter2"), "{stored}");
        assert_eq!(
            stored["exception"]["message"],
            "bad postgres://a:[redacted]@db/x"
        );
        assert_eq!(stored["request"]["path"], "/reset");
        assert_eq!(
            stored["tags"],
            json!({"db_password": "[redacted]", "region": "eu"})
        );
        assert_eq!(stored.get("cookies"), None);
    }

    #[test]
    fn errors_do_not_repeat_the_event() {
        let mut input = read(contracts("examples/valid/exception.json"));
        input["severity"] = json!("hunter2");
        assert!(!Event::parse(input).unwrap_err().contains("hunter2"));
    }
}

//! Decides which events have the same cause.

use std::sync::LazyLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use super::{Event, Kind, Severity};

/// Change this together with the rules, so that old and new results can't be
/// mixed up. Events then start new issues.
const VERSION: &str = "1";

const MESSAGE_MAX: usize = 300;

/// Parts of a message that differ each time, applied in this order.
const VARIABLE_PARTS: [&str; 6] = [
    r"[A-Za-z][A-Za-z0-9+.-]*://\S+",
    r"[^\s@<>()]+@[^\s@<>()]+\.[A-Za-z]{2,}",
    r#""[^"]*"|`[^`]*`"#,
    // An apostrophe inside a word, as in "can't", doesn't start a quotation.
    r"\B'[^']*'\B",
    // UUIDs and hashes made of letters only are too rare to look for.
    r"\b[A-Za-z0-9_-]*[0-9][A-Za-z0-9_-]*\b",
    r"\?(?:[\s,.:/]*\?)+",
];

#[allow(clippy::expect_used)] // The patterns are constants, covered by tests.
static VARIABLE: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    VARIABLE_PARTS
        .iter()
        .map(|pattern| Regex::new(pattern).expect("valid pattern"))
        .collect()
});

/// `at function (place)` or `at place`.
#[allow(clippy::expect_used)]
static FRAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*at (?:async )?(?:(.+?) \((.+)\)|(\S.*))$").expect("valid pattern")
});

/// Places that belong to a library or the language itself.
const NOT_THE_APPLICATION: [&str; 6] = [
    "node_modules/",
    "vendor/",
    "node:",
    "internal",
    "<anonymous>",
    "native",
];

impl Event {
    /// Equal for events with the same cause. `None` for messages that don't
    /// report a problem.
    pub fn fingerprint(&self) -> Option<[u8; 32]> {
        let mut parts = vec![VERSION.to_owned(), self.service.name.clone()];
        match (&self.exception, &self.message) {
            (Some(exception), _) => {
                let trace = exception.stack_trace.as_deref().unwrap_or_default();
                parts.push("exception".to_owned());
                parts.push(exception.kind.clone());
                parts.push(without_variable_parts(&exception.message));
                parts.extend(application_frame(trace));
            }
            (None, Some(message)) if self.is_problem() => {
                parts.push("log".to_owned());
                parts.push(without_variable_parts(message));
            }
            _ => return None,
        }
        // A separator keeps ["ab", "c"] and ["a", "bc"] apart.
        Some(Sha256::digest(parts.join("\0")).into())
    }

    fn is_problem(&self) -> bool {
        self.kind != Kind::Log || !matches!(self.severity, Severity::Debug | Severity::Info)
    }
}

fn without_variable_parts(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let mut line: String = line.chars().take(MESSAGE_MAX).collect();
    for pattern in VARIABLE.iter() {
        line = pattern.replace_all(&line, "?").into_owned();
    }
    line
}

/// The function and file of the first line in a stack trace that belongs to
/// the application. Line numbers and folders are left out, because they change
/// between releases and servers.
fn application_frame(trace: &str) -> Option<String> {
    trace
        .lines()
        .take_while(|line| !line.starts_with("Caused by: "))
        .filter_map(|line| FRAME.captures(line))
        .find_map(|frame| {
            let place = frame.get(2).or(frame.get(3))?.as_str().replace('\\', "/");
            if NOT_THE_APPLICATION.iter().any(|name| place.contains(name)) {
                return None;
            }
            let function = frame.get(1).map_or("", |function| function.as_str());
            let place = place
                .trim_end_matches(')')
                .trim_end_matches(|c: char| c.is_ascii_digit() || c == ':');
            let start = place.rmatch_indices('/').nth(1).map_or(0, |(i, _)| i + 1);
            Some(without_variable_parts(&format!(
                "{function} {}",
                &place[start..]
            )))
        })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn example() -> Value {
        let example = include_str!("../../../../packages/contracts/examples/valid/exception.json");
        serde_json::from_str(example).unwrap()
    }

    fn with(message: &str, trace: &str) -> Option<[u8; 32]> {
        let mut event = example();
        event["exception"]["message"] = json!(message);
        event["exception"]["stack_trace"] = json!(trace);
        Event::parse(event).unwrap().fingerprint()
    }

    #[test]
    fn details_that_vary_do_not_matter() {
        for (a, b) in [
            ("User 17 not found", "User 9001 not found"),
            (
                "No order 0197a3c2-5b1e-7c3a-9d2f-1a2b3c4d5e6f",
                "No order 11111111-5b1e-7c3a-9d2f-1a2b3c4d5e6f",
            ),
            ("Can't reach 'eu-west'", "Can't reach 'us-east'"),
            ("No file \"a.txt\"", "No file \"b c.txt\""),
            (
                "GET https://a.test/x/1 failed",
                "GET http://b.test?y failed",
            ),
            ("No mail to ada@example.com", "No mail to bob@example.org"),
            (
                "Late since 2026-01-01T10:00:00Z",
                "Late since 2025-12-31T09:59:01Z",
            ),
            ("ids 1, 2 are gone", "ids 1, 2, 3, 4 are gone"),
            ("Broken\nline 1", "Broken\nsomething else"),
        ] {
            assert_eq!(with(a, ""), with(b, ""), "{a} / {b}");
        }
    }

    #[test]
    fn different_problems_stay_apart() {
        let base = with("User not found", "x\n    at find (/app/src/users.js:1:2)");
        for other in [
            with("Order not found", "x\n    at find (/app/src/users.js:1:2)"),
            with("User not found", "x\n    at find (/app/src/orders.js:1:2)"),
            with("User not found", "x\n    at load (/app/src/users.js:1:2)"),
            with("User not found", ""),
        ] {
            assert_ne!(base, other);
        }
        assert_ne!(
            with("can't read a, won't stop", ""),
            with("can't read b, won't stop", "")
        );
    }

    #[test]
    fn other_types_and_services_stay_apart_but_retried_jobs_do_not() {
        let base = Event::parse(example()).unwrap().fingerprint();
        for path in ["/exception/type", "/service/name"] {
            let mut other = example();
            *other.pointer_mut(path).unwrap() = json!("Other");
            assert_ne!(Event::parse(other).unwrap().fingerprint(), base, "{path}");
        }
        // The last attempt of a job arrives as a failed job.
        let mut failed = example();
        failed["type"] = json!("job_failure");
        failed["job"] = json!({"name": "Charge", "attempts": 3});
        assert_eq!(Event::parse(failed).unwrap().fingerprint(), base);
    }

    #[test]
    fn finds_the_applications_own_code() {
        for (trace, expected) in [
            (
                "Error: x\n    at Layer.handle (/srv/node_modules/router/layer.js:1:2)\n    at \
                 node:internal/x:1:2\n    at async charge (file:///srv/r/8/src/payments.js:42:17)",
                Some("charge src/payments.js"),
            ),
            (
                "Error: x\n    at /app/src/payments.js:42:17",
                Some(" src/payments.js"),
            ),
            (
                "E: x\n    at vendor/laravel/x.php:3\n    at DB->select (app/Models/User.php:17)",
                Some("DB->select Models/User.php"),
            ),
            (
                "E: x\n    at app/Jobs/SendReceipt.php:17",
                Some(" Jobs/SendReceipt.php"),
            ),
            ("E: x\n    at C:\\shop\\src\\a.js:1:2", Some(" src/a.js")),
            (
                "Error: x\n    at node_modules/a.js:1\nCaused by: E\n    at b (/app/b.js:1:1)",
                None,
            ),
            ("no frames", None),
        ] {
            assert_eq!(application_frame(trace).as_deref(), expected, "{trace}");
        }
    }

    #[test]
    fn only_messages_about_problems_are_grouped() {
        for (severity, grouped) in [("debug", false), ("info", false), ("warning", true)] {
            let mut event = example();
            event.as_object_mut().unwrap().remove("exception");
            event["type"] = json!("log");
            event["message"] = json!("The bank is slow");
            event["severity"] = json!(severity);
            let event = Event::parse(event).unwrap();
            assert_eq!(event.fingerprint().is_some(), grouped, "{severity}");
        }
    }
}

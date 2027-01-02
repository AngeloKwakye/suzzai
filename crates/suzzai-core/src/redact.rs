//! Removes secrets from telemetry text.
//!
//! The SDKs do this first, and the server repeats it in case an SDK is old or
//! misconfigured. `packages/contracts/redaction-cases.json` keeps every
//! implementation in step, so change them together.

use std::sync::LazyLock;

use regex::{Captures, Regex};

const REDACTED: &str = "[redacted]";

/// Applied in this order.
const PATTERNS: [(&str, &str); 7] = [
    (
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
        REDACTED,
    ),
    // Headers that are secret up to the end of the line.
    (
        r#"(?i)((?:set-)?cookie["']?\s*[:=]\s*|authorization["']?\s*[:=]\s*)[^\r\n]+"#,
        "${1}[redacted]",
    ),
    // Passwords in URLs.
    (
        r"([A-Za-z][A-Za-z0-9+.-]*://[^\s:/@]*):[^\s/]+@",
        "${1}:[redacted]@",
    ),
    (r"(?i)(bearer\s+)[A-Za-z0-9._~+/=-]{8,}", "${1}[redacted]"),
    // JSON web tokens.
    (
        r"eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*",
        REDACTED,
    ),
    // Keys with a well-known prefix.
    (
        r"szi_[0-9a-f]{20,}|sk-[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|xox[abprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|[srp]k_(?:live|test)_[A-Za-z0-9]{10,}",
        REDACTED,
    ),
    // Values assigned to a name that sounds secret. The value can't start with
    // a colon, so `PasswordController::store` is left alone.
    (
        r#"(?i)((?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|session[_-]?id|credential|cvv|cvc)[A-Za-z0-9_-]*["']?\s*(?:=>|=|:)\s*)("[^"]*"|'[^']*'|[^\s,;&"'}\]):=>\[][^\s,;&"'}\])]*)"#,
        "${1}[redacted]",
    ),
];

const SECRET_NAMES: [&str; 14] = [
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "apikey",
    "accesskey",
    "privatekey",
    "authorization",
    "cookie",
    "sessionid",
    "credential",
    "cvv",
    "cvc",
];

struct Rules {
    patterns: Vec<(Regex, &'static str)>,
    card: Regex,
}

#[allow(clippy::expect_used)] // The patterns are constants, covered by tests.
static RULES: LazyLock<Rules> = LazyLock::new(|| Rules {
    patterns: PATTERNS
        .iter()
        .map(|(pattern, replacement)| (Regex::new(pattern).expect("valid pattern"), *replacement))
        .collect(),
    card: Regex::new(r"[0-9](?:[ -]?[0-9]){12,18}").expect("valid pattern"),
});

/// Removes email addresses. suzzai stores them, because they can explain an
/// error, but doesn't pass them on to other services.
pub fn emails(input: &str) -> String {
    // Addresses end in letters, unlike package versions such as express@5.1.0.
    // In URLs, the @ can be encoded.
    #[allow(clippy::expect_used)]
    static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[A-Za-z0-9._%+-]+(?:@|%40)(?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,}")
            .expect("valid pattern")
    });
    EMAIL.replace_all(input, "[email]").into_owned()
}

pub fn text(input: &str) -> String {
    let mut output = input.to_owned();
    for (pattern, replacement) in &RULES.patterns {
        output = pattern.replace_all(&output, *replacement).into_owned();
    }
    RULES
        .card
        .replace_all(&output, |found: &Captures<'_>| {
            let number = &found[0];
            if passes_luhn(number) {
                REDACTED.to_owned()
            } else {
                number.to_owned()
            }
        })
        .into_owned()
}

/// Redacts a value whose name may already give it away.
pub fn named(name: &str, value: &str) -> String {
    if is_secret_name(name) {
        REDACTED.to_owned()
    } else {
        text(value)
    }
}

fn is_secret_name(name: &str) -> bool {
    let name: String = name
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '_' | '-'))
        .collect();
    SECRET_NAMES.iter().any(|secret| name.contains(secret))
}

/// The checksum that every payment card number satisfies.
fn passes_luhn(number: &str) -> bool {
    let sum: u32 = number
        .chars()
        .rev()
        .filter_map(|c| c.to_digit(10))
        .enumerate()
        .map(|(i, digit)| match (i % 2, digit) {
            (0, d) => d,
            (_, d) if d > 4 => d * 2 - 9,
            (_, d) => d * 2,
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn email_addresses_are_recognized() {
        let cases = [
            ("for a.b+c@mail.example.co.uk.", "for [email]."),
            ("/users/ada%40example.com/edit", "/users/[email]/edit"),
            (
                "/.pnpm/express@5.1.0/index.js",
                "/.pnpm/express@5.1.0/index.js",
            ),
            ("/@scope/pkg@1.0.0/a.js", "/@scope/pkg@1.0.0/a.js"),
        ];
        for (text, expected) in cases {
            assert_eq!(emails(text), expected);
        }
    }

    #[test]
    fn matches_the_shared_cases() {
        let cases = include_str!("../../../packages/contracts/redaction-cases.json");
        let cases: Value = serde_json::from_str(cases).unwrap();
        for case in cases["text"].as_array().unwrap() {
            let redacted = text(case["input"].as_str().unwrap());
            assert_eq!(redacted, case["expected"], "{}", case["name"]);
            assert_eq!(text(&redacted), redacted, "twice: {}", case["name"]);
        }
        for (list, expected) in [("secret", true), ("safe", false)] {
            for name in cases["names"][list].as_array().unwrap() {
                assert_eq!(is_secret_name(name.as_str().unwrap()), expected, "{name}");
            }
        }
    }
}

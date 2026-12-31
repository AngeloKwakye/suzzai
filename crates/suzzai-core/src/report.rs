//! What a notification says, whichever channel carries it.

use crate::{
    incident::Severity,
    investigation::{Analysis, Risk},
    redact,
};

const LINE_MAX: usize = 200;
const TEXT_MAX: usize = 1000;
const ACTIONS_MAX: usize = 3;

/// Why a notification is sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Test,
    Opened,
    Reopened,
    Investigated,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Opened => "opened",
            Self::Reopened => "reopened",
            Self::Investigated => "investigated",
        }
    }
}

impl TryFrom<String> for Kind {
    type Error = String;

    fn try_from(value: String) -> Result<Self, String> {
        [Self::Test, Self::Opened, Self::Reopened, Self::Investigated]
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .ok_or_else(|| format!("unknown notification {value:?}"))
    }
}

/// An incident as a notification describes it.
pub struct Incident {
    pub title: String,
    pub severity: Severity,
    pub application: String,
    pub environment: String,
    pub occurrences: i64,
    pub assignee: Option<String>,
    /// The latest finished investigation.
    pub analysis: Option<Analysis>,
}

/// Plain text that channels lay out in their own way. It contains no secrets,
/// but strangers may have written parts of it, so channels must escape it.
#[derive(Debug, PartialEq)]
pub struct Message {
    /// One line.
    pub headline: String,
    pub facts: Vec<(&'static str, String)>,
    pub sections: Vec<(&'static str, String)>,
    pub link: Link,
}

#[derive(Debug, PartialEq)]
pub struct Link {
    pub label: &'static str,
    pub url: String,
}

impl Message {
    pub fn test(url: String) -> Self {
        let text = "This destination works. suzzai will report incidents here.";
        Self {
            headline: "Test from suzzai".to_owned(),
            facts: Vec::new(),
            sections: vec![("", text.to_owned())],
            link: Link {
                label: "Notification settings",
                url,
            },
        }
    }

    pub fn about(kind: Kind, incident: &Incident, url: String) -> Self {
        let what = match kind {
            Kind::Reopened => "Reopened",
            Kind::Investigated => "Investigated",
            Kind::Opened | Kind::Test => "New incident",
        };
        let mut facts = vec![
            ("Application", line(&incident.application)),
            ("Environment", line(&incident.environment)),
            ("Severity", incident.severity.as_str().to_owned()),
            ("Seen", times(incident.occurrences)),
        ];
        if let Some(assignee) = &incident.assignee {
            facts.push(("Assigned to", line(assignee)));
        }
        let analysis = incident.analysis.as_ref();
        let sections = analysis.filter(|_| kind == Kind::Investigated).map(explain);
        Self {
            headline: format!("{what}: {}", line(&incident.title)),
            facts,
            sections: sections.unwrap_or_default(),
            link: Link {
                label: "View incident",
                url,
            },
        }
    }
}

fn explain(analysis: &Analysis) -> Vec<(&'static str, String)> {
    let cause = &analysis.probable_cause;
    let steps: Vec<_> = analysis
        .recommended_actions
        .iter()
        .take(ACTIONS_MAX)
        .enumerate()
        .map(|(i, action)| {
            let risk = match action.risk {
                Risk::Low => "low",
                Risk::Medium => "medium",
                Risk::High => "high",
            };
            format!("{}. {} ({risk} risk)", i + 1, line(&action.description))
        })
        .collect();
    let mut sections = vec![
        ("Summary", clean(&analysis.summary, TEXT_MAX)),
        ("Probable cause", clean(&cause.description, TEXT_MAX)),
    ];
    if !steps.is_empty() {
        sections.push(("What you can do", steps.join("\n")));
    }
    sections.push(("", "Written by AI, so check it before you act.".to_owned()));
    sections
}

fn times(count: i64) -> String {
    match count {
        1 => "once".to_owned(),
        _ => format!("{count} times"),
    }
}

/// Fits on one line, so that it can be a subject.
fn line(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    clean(&words.join(" "), LINE_MAX)
}

/// Notifications leave suzzai, so personal data is removed too.
fn clean(text: &str, max: usize) -> String {
    let text = redact::emails(&redact::text(text));
    let text: String = text
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    if text.chars().count() <= max {
        return text;
    }
    let short: String = text.chars().take(max - 1).collect();
    format!("{short}…")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn incident() -> Incident {
        let analysis = json!({
            "summary": "Payments fail for ada@example.com.",
            "severity": "high",
            "probable_cause": {"description": "token=abc123 has expired", "confidence": 0.5},
            "evidence": [],
            "affected_components": [],
            "recommended_actions": vec![json!({"description": "Renew it", "risk": "low"}); 5],
            "limitations": [],
        });
        Incident {
            title: format!(
                "Error: password=hunter2\nfor bob@example.com {}",
                "x".repeat(300)
            ),
            severity: Severity::High,
            application: "Shop".into(),
            environment: "production".into(),
            occurrences: 1,
            assignee: None,
            analysis: Some(serde_json::from_value(analysis).unwrap()),
        }
    }

    #[test]
    fn reports_are_short_and_hold_no_secrets() {
        let message = Message::about(Kind::Investigated, &incident(), "https://s.test".into());
        assert!(message.headline.starts_with("Investigated: Error: "));
        assert!(message.headline.ends_with('…'));
        assert!(!message.headline.contains('\n'));
        let all = format!("{message:?}");
        for private in ["hunter2", "abc123", "@example.com"] {
            assert!(!all.contains(private), "{private}");
        }
        assert_eq!(message.facts[3], ("Seen", "once".into()));
        let steps = &message.sections[2].1;
        assert_eq!(steps.lines().count(), 3);
        assert!(steps.starts_with("1. Renew it (low risk)"));
    }

    #[test]
    fn a_new_incident_is_reported_without_an_explanation() {
        let message = Message::about(Kind::Opened, &incident(), String::new());
        assert!(message.headline.starts_with("New incident: "));
        assert!(message.sections.is_empty());
    }
}

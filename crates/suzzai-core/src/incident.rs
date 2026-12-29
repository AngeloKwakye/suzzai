//! What an incident can be, and when it opens.

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use crate::telemetry;

/// An enum that is stored as text and sent as JSON under the same names.
macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$doc:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $($(#[$doc])* #[serde(rename = $text)] $variant),+ }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(value: String) -> Result<Self, String> {
                match value.as_str() {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(format!("unknown {} {value:?}", stringify!($name))),
                }
            }
        }
    };
}

text_enum!(Severity {
    Critical = "critical",
    High = "high",
    Medium = "medium",
    Low = "low",
    Informational = "informational",
});

impl Severity {
    /// How severe an incident is when this event opens it. `None` means that
    /// the event is not serious enough to open one.
    pub fn of_event(severity: telemetry::Severity) -> Option<Self> {
        match severity {
            telemetry::Severity::Critical => Some(Self::Critical),
            telemetry::Severity::Error => Some(Self::High),
            _ => None,
        }
    }
}

text_enum!(Status {
    Open = "open",
    /// A person is working on it. The AI's progress is tracked separately.
    Investigating = "investigating",
    /// Someone knows about it.
    Acknowledged = "acknowledged",
    Resolved = "resolved",
    /// Stays closed, no matter how often the problem repeats.
    Ignored = "ignored",
});

impl Status {
    /// The statuses that a person may choose next.
    pub fn next(self) -> &'static [Self] {
        use Status::{Acknowledged, Ignored, Investigating, Open, Resolved};
        match self {
            Open => &[Acknowledged, Investigating, Resolved, Ignored],
            Acknowledged => &[Investigating, Resolved, Ignored],
            Investigating => &[Acknowledged, Resolved, Ignored],
            Resolved | Ignored => &[Open],
        }
    }
}

/// What a serious event means for the issue's latest incident.
#[derive(Debug, PartialEq)]
pub enum Recurrence {
    /// The incident already covers it, or it happened before the resolution.
    Covered,
    Reopen,
    OpenAnother,
}

impl Recurrence {
    /// `resolved_at` is `None` while the incident is not resolved.
    pub fn decide(
        resolved_at: Option<DateTime<Utc>>,
        received_at: DateTime<Utc>,
        reopen_window: TimeDelta,
    ) -> Self {
        match resolved_at.map(|resolved_at| received_at - resolved_at) {
            None => Self::Covered,
            Some(since) if since <= TimeDelta::zero() => Self::Covered,
            Some(since) if since <= reopen_window => Self::Reopen,
            Some(_) => Self::OpenAnother,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_only_change_in_allowed_ways() {
        for status in Status::ALL {
            assert!(!status.next().contains(status));
            let closed = matches!(status, Status::Resolved | Status::Ignored);
            assert_eq!(status.next().contains(&Status::Open), closed);
            assert_eq!(status.next().contains(&Status::Resolved), !closed);
            assert_eq!(Status::try_from(status.as_str().to_owned()), Ok(*status));
        }
    }

    #[test]
    fn a_problem_that_returns_reopens_its_incident_for_a_while() {
        let resolved = DateTime::from_timestamp(1_000_000, 0).unwrap();
        let days = TimeDelta::days;
        let decide = |after| Recurrence::decide(Some(resolved), resolved + after, days(7));
        assert_eq!(decide(TimeDelta::seconds(-1)), Recurrence::Covered);
        assert_eq!(decide(TimeDelta::seconds(1)), Recurrence::Reopen);
        assert_eq!(decide(days(7)), Recurrence::Reopen);
        assert_eq!(decide(days(8)), Recurrence::OpenAnother);
        let unresolved = Recurrence::decide(None, resolved, days(7));
        assert_eq!(unresolved, Recurrence::Covered);
    }
}

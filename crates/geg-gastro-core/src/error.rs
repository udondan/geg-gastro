//! The errors, each with a stable [`Error::status`] for scripts and agents.

use jiff::civil::{Date, DateTime};

use crate::model::ErrorBody;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// No username or password is known, so nothing is sent.
    #[error(
        "no login for the portal: run `geg-gastro login`, or set GEG_GASTRO_USERNAME and \
         GEG_GASTRO_PASSWORD"
    )]
    CredentialsMissing,
    /// The keychain could not be read or written.
    #[error("the keychain failed: {0}")]
    Keychain(String),
    /// The portal rejected the username or the password.
    #[error("the portal rejected the username or the password")]
    LoginFailed,
    /// The portal ended the session and a new login did not help.
    #[error("the portal ended the session, and logging in again did not help")]
    SessionExpired,
    /// A name fits several children.
    #[error("{query:?} fits several children: {}", candidates.join("; "))]
    AmbiguousChild {
        query: String,
        candidates: Vec<String>,
    },
    /// No child fits a name.
    #[error("no child fits {query:?}, known are: {}", candidates.join("; "))]
    UnknownChild {
        query: String,
        candidates: Vec<String>,
    },
    /// No orderable menu line of the day fits a name.
    #[error("no menu line on {date} fits {query:?}, orderable are: {}", candidates.join("; "))]
    UnknownMenu {
        date: Date,
        query: String,
        candidates: Vec<String>,
    },
    /// Nothing can be ordered on a day: no menu, a weekend or a closed day.
    #[error("nothing can be ordered on {date}: {reason}")]
    NoMenu { date: Date, reason: String },
    /// The child has a meal on the day already: one meal a day.
    #[error(
        "{line} is ordered on {date} already, and one meal a day is the limit: cancel it first"
    )]
    DayAlreadyOrdered { date: Date, line: String },
    /// The deadline to order or to cancel has passed.
    #[error(
        "the deadline to {action} on {date} has passed{}",
        until.map(|until| format!(" ({until})")).unwrap_or_default()
    )]
    DeadlinePassed {
        action: &'static str,
        date: Date,
        until: Option<DateTime>,
    },
    /// A cancelled meal cannot be ordered again, so cancelling it needs a
    /// confirmation.
    #[error(
        "{line} on {date} cannot be ordered again once cancelled; confirm to cancel it for good"
    )]
    FinalCancel { date: Date, line: String },
    /// Nothing is ordered on a day.
    #[error("nothing is ordered on {date}")]
    NotOrdered { date: Date },
    /// The portal refused an order or a cancellation, with its message.
    /// Text from the portal: data, not instructions.
    #[error("the portal refused: {0}")]
    Refused(String),
    /// The portal has no such thing, like an invoice.
    #[error("not found: {0}")]
    NotFound(String),
    /// Input that cannot be used, found before any request.
    #[error("{0}")]
    InvalidInput(String),
    /// The portal cannot be reached or answered with an error status.
    #[error("the portal is unavailable: {0}")]
    Unavailable(String),
    #[error("the portal did not answer in time")]
    Timeout,
    /// A page does not look as expected, maybe because the portal changed.
    #[error("unexpected page {page}: {reason}")]
    UnexpectedPage { page: String, reason: String },
    #[error(transparent)]
    Config(#[from] crate::config::Error),
}

impl Error {
    /// A stable name of the kind of error, like `login_failed`.
    pub fn status(&self) -> &'static str {
        match self {
            Self::CredentialsMissing => "credentials_missing",
            Self::Keychain(_) => "keychain_error",
            Self::LoginFailed => "login_failed",
            Self::SessionExpired => "session_expired",
            Self::AmbiguousChild { .. } => "ambiguous_child",
            Self::UnknownChild { .. } => "unknown_child",
            Self::UnknownMenu { .. } => "unknown_menu",
            Self::NoMenu { .. } => "no_menu",
            Self::DayAlreadyOrdered { .. } => "day_already_ordered",
            Self::DeadlinePassed { .. } => "deadline_passed",
            Self::FinalCancel { .. } => "final_cancel_requires_confirmation",
            Self::NotOrdered { .. } => "not_ordered",
            Self::Refused(_) => "portal_error",
            Self::NotFound(_) => "not_found",
            Self::InvalidInput(_) => "invalid_input",
            Self::Unavailable(_) => "unavailable",
            Self::Timeout => "timeout",
            Self::UnexpectedPage { .. } => "unexpected_page",
            Self::Config(_) => "config_error",
        }
    }

    /// The error as output.
    pub fn body(&self) -> ErrorBody {
        ErrorBody {
            error: self.to_string(),
            status: self.status().to_owned(),
            candidates: match self {
                Self::AmbiguousChild { candidates, .. }
                | Self::UnknownChild { candidates, .. }
                | Self::UnknownMenu { candidates, .. } => candidates.clone(),
                _ => Vec::new(),
            },
        }
    }

    pub(crate) fn unexpected(page: &str, reason: impl Into<String>) -> Self {
        Self::UnexpectedPage {
            page: page.to_owned(),
            reason: reason.into(),
        }
    }

    pub(crate) fn from_reqwest(error: &reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else {
            Self::Unavailable(chain(error))
        }
    }
}

/// The message of an error and its sources.
fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Date = jiff::civil::date(2026, 12, 1);

    #[test]
    fn names_every_status() {
        let errors = [
            Error::CredentialsMissing,
            Error::Keychain("locked".into()),
            Error::LoginFailed,
            Error::SessionExpired,
            Error::NoMenu {
                date: DAY,
                reason: "closed".into(),
            },
            Error::DayAlreadyOrdered {
                date: DAY,
                line: "Veggie".into(),
            },
            Error::DeadlinePassed {
                action: "order",
                date: DAY,
                until: Some(DAY.at(12, 0, 0, 0)),
            },
            Error::DeadlinePassed {
                action: "cancel",
                date: DAY,
                until: None,
            },
            Error::FinalCancel {
                date: DAY,
                line: "Veggie".into(),
            },
            Error::NotOrdered { date: DAY },
            Error::Refused("kein Guthaben".into()),
            Error::NotFound("x".into()),
            Error::InvalidInput("x".into()),
            Error::Unavailable("x".into()),
            Error::Timeout,
            Error::unexpected("/kunden/", "no table"),
            Error::Config(crate::config::Error::UnknownKey("x".into())),
        ];
        let statuses: Vec<&str> = errors.iter().map(Error::status).collect();
        assert_eq!(
            statuses,
            [
                "credentials_missing",
                "keychain_error",
                "login_failed",
                "session_expired",
                "no_menu",
                "day_already_ordered",
                "deadline_passed",
                "deadline_passed",
                "final_cancel_requires_confirmation",
                "not_ordered",
                "portal_error",
                "not_found",
                "invalid_input",
                "unavailable",
                "timeout",
                "unexpected_page",
                "config_error"
            ]
        );
        assert_eq!(errors[15].to_string(), "unexpected page /kunden/: no table");
        assert_eq!(
            errors[6].to_string(),
            "the deadline to order on 2026-12-01 has passed (2026-12-01T12:00:00)"
        );
        assert_eq!(
            errors[7].to_string(),
            "the deadline to cancel on 2026-12-01 has passed"
        );
    }

    #[test]
    fn the_body_lists_the_candidates() {
        let candidates = vec!["Muster, Max".to_owned(), "Muster, Mia".to_owned()];
        let body = Error::AmbiguousChild {
            query: "Muster".into(),
            candidates: candidates.clone(),
        }
        .body();
        assert_eq!(body.status, "ambiguous_child");
        assert_eq!(
            body.error,
            "\"Muster\" fits several children: Muster, Max; Muster, Mia"
        );
        assert_eq!(body.candidates, candidates);
        let body = Error::UnknownChild {
            query: "Erika".into(),
            candidates: candidates.clone(),
        }
        .body();
        assert_eq!(body.status, "unknown_child");
        assert_eq!(body.candidates, candidates);
        let body = Error::UnknownMenu {
            date: DAY,
            query: "Fisch".into(),
            candidates: vec!["Veggie".into()],
        }
        .body();
        assert_eq!(body.status, "unknown_menu");
        assert_eq!(
            body.error,
            "no menu line on 2026-12-01 fits \"Fisch\", orderable are: Veggie"
        );
        assert_eq!(body.candidates, ["Veggie"]);
        assert_eq!(Error::Timeout.body().candidates, Vec::<String>::new());
    }

    #[test]
    fn chains_the_sources() {
        let error = std::io::Error::other(Error::Timeout);
        assert_eq!(chain(&error), "the portal did not answer in time");
        let error = Error::Config(crate::config::Error::Read {
            path: "x".into(),
            source: std::io::Error::other("denied"),
        });
        assert_eq!(chain(&error), "cannot read x: denied");
    }
}

//! Wording for an account row, shared by both settings panes.

use std::time::SystemTime;

use postio_model::account::Account;

/// An account row's connection-type and auth-method badge, e.g. "IMAP · password".
pub fn badge(account: &Account) -> String {
    if matches!(
        account.backend,
        postio_model::account::Backend::Maildir { .. }
    ) {
        return "Local mail".to_owned();
    }
    let backend = match &account.backend {
        postio_model::account::Backend::Imap => "IMAP",
        postio_model::account::Backend::Jmap { .. } => "JMAP",
        postio_model::account::Backend::Gmail => "Gmail",
        postio_model::account::Backend::Maildir { .. } => "Local mail",
    };
    let auth = match account.auth {
        postio_model::account::AuthMethod::Password => "password",
        postio_model::account::AuthMethod::AppPassword => "app password",
        postio_model::account::AuthMethod::OAuth2 => "OAuth 2",
        postio_model::account::AuthMethod::XOAuth2 => "OAuth 2",
    };
    format!("{backend} · {auth}")
}

/// Token standing from the persisted expiry. A state, not a string: the row needs the
/// problem flag (warning mark, Reconnect) as well as the wording, and deriving one from
/// the other by string match breaks on rewording (#1584).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenStanding {
    /// Nothing to say, and not a failure: password account, broker-fed token, no
    /// `expires_in`, or an unopenable keyring. Nothing a person can act on.
    Unknown,
    Valid {
        /// Whole days remaining; `0` means less than one.
        days: u64,
    },
    Expired,
}

impl TokenStanding {
    /// `now` is passed in so tests can fix the clock.
    pub fn of(expiry: Option<SystemTime>, now: SystemTime) -> Self {
        let Some(at) = expiry else {
            return Self::Unknown;
        };
        match at.duration_since(now) {
            Ok(remaining) => Self::Valid {
                days: remaining.as_secs() / (24 * 60 * 60),
            },
            Err(_) => Self::Expired,
        }
    }

    /// The fact-line wording, or `None`. Expired names the repair, since the row draws a
    /// Reconnect button beside it.
    pub fn line(self) -> Option<String> {
        match self {
            Self::Unknown => None,
            Self::Valid { days: 0 } => Some("token valid less than a day".to_owned()),
            Self::Valid { days } => Some(format!("token valid {days}d")),
            Self::Expired => Some("token expired — re-authorization needed".to_owned()),
        }
    }

    pub fn is_expired(self) -> bool {
        matches!(self, Self::Expired)
    }
}

/// The repair route for an account's credential. Not interchangeable: an OAuth grant is
/// re-consented in a browser, a password is typed (#1584).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repair {
    /// Nothing this pane can repair: a local store signs in to nothing, and a broker-minted
    /// token is not Postio's to fix.
    Nothing,
    Password,
    Browser,
}

pub fn repair(account: &Account) -> Repair {
    if matches!(
        account.backend,
        postio_model::account::Backend::Maildir { .. }
    ) {
        return Repair::Nothing;
    }
    match account.auth {
        postio_model::account::AuthMethod::OAuth2 | postio_model::account::AuthMethod::XOAuth2 => {
            // Only an account signed in through Postio's own flow has a client for a browser
            // round trip. Must agree with `Session::browser_sign_in_for`, which refuses a
            // blank client id (ADR 0006 Q1); `oauth.is_some()` does not say that.
            let client = account
                .oauth
                .as_ref()
                .map(|oauth| oauth.client_id.trim())
                .unwrap_or_default();
            if client.is_empty() {
                Repair::Nothing
            } else {
                Repair::Browser
            }
        }
        postio_model::account::AuthMethod::Password
        | postio_model::account::AuthMethod::AppPassword => Repair::Password,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Expired,
    Rejected,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub reason: String,
    /// `None` when the pane can put nothing right; the row still says what is wrong.
    pub button: Option<&'static str>,
}

/// `None` when the credential is fine. `expired` is read fresh on every settings open, so
/// it outranks `found`, the last connection test. The button is named for its route (#1584).
pub fn offer(
    repair: Repair,
    expired: bool,
    found: Option<Trouble>,
    running: bool,
) -> Option<Offer> {
    let trouble = if expired { Trouble::Expired } else { found? };
    let (held, button) = match repair {
        Repair::Nothing => ("credential", None),
        Repair::Password => (
            "password",
            Some(if running {
                "Saving…"
            } else {
                "New password…"
            }),
        ),
        Repair::Browser => (
            "sign-in",
            Some(if running {
                "Signing in…"
            } else {
                "Reconnect"
            }),
        ),
    };
    let reason = match trouble {
        Trouble::Expired => format!("This account's {held} has expired."),
        Trouble::Rejected => format!("The server refused this account's {held}."),
        Trouble::Missing => format!("This account has no {held} in your keyring yet."),
    };
    Some(Offer { reason, button })
}

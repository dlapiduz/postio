//! The reading pane's header as rendered strings, so every frontend shows the same sender (ADR
//! 0019).
//! Layout stays with each toolkit.
use postio_core::{CommandId, Keymap};
use postio_model::DraftState;
use postio_model::address::EmailAddress;

pub const NO_SUBJECT: &str = "(no subject)";

/// The reader's code words, shared with the row's contextual action.
pub const COPY_CODE: &str = "Copy code";
pub const CODE_LABEL: &str = "Code";

/// Strings, not addresses: two frontends given the same address drew different senders (#1150).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageHeader {
    pub subject: String,
    pub from: String,
    /// The full list; `to_line` shortens what is drawn.
    pub to: Option<String>,
    pub to_short: Option<String>,
    pub cc: Option<String>,
    pub cc_count: usize,
    pub date: String,
}

impl MessageHeader {
    pub fn of(
        from: &[EmailAddress],
        to: &[EmailAddress],
        cc: &[EmailAddress],
        subject: Option<&str>,
        date: jiff::Timestamp,
        now: jiff::ZonedDateTime,
    ) -> Self {
        Self {
            subject: subject_text(subject),
            from: address_list(from),
            to: (!to.is_empty()).then(|| address_list(to)),
            to_short: (!to.is_empty()).then(|| recipient_line(to)),
            cc: (!cc.is_empty()).then(|| address_list(cc)),
            cc_count: cc.len(),
            date: absolute_date(date, now),
        }
    }

    /// Shortened and without a label: the view draws one shared label column, so an inline "To: "
    /// doubles it (#1437).
    pub fn to_line(&self) -> Option<String> {
        self.to_short.clone()
    }

    pub fn cc_toggle_label(&self) -> Option<String> {
        (self.cc_count > 0).then(|| format!("Cc ({})", self.cc_count))
    }
}

/// Matches `conversation::participants`' limit; the two lines sit one above the other.
pub const RECIPIENTS_SHOWN: usize = 3;

/// The first few, then a count: "and 197 others" shows a broadcast, an ellipsis reads as a bug.
/// A list that fits is returned untouched.
pub fn recipient_line(addresses: &[EmailAddress]) -> String {
    if addresses.len() <= RECIPIENTS_SHOWN {
        return address_list(addresses);
    }
    format!(
        "{} {}",
        address_list(&addresses[..RECIPIENTS_SHOWN]),
        others(addresses.len() - RECIPIENTS_SHOWN)
    )
}

pub fn others(hidden: usize) -> String {
    format!(
        "and {hidden} {}",
        if hidden == 1 { "other" } else { "others" }
    )
}

pub fn address_line(address: &EmailAddress) -> String {
    match address
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(name) => format!("{name} <{}>", address.address),
        None => address.address.clone(),
    }
}

pub fn address_list(addresses: &[EmailAddress]) -> String {
    addresses
        .iter()
        .map(address_line)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Looked up by normalised address, never by name, which a forger controls.
pub fn with_user_names(
    addresses: &[EmailAddress],
    names: &std::collections::HashMap<String, String>,
) -> Vec<EmailAddress> {
    addresses
        .iter()
        .map(|address| match names.get(&address.address.to_lowercase()) {
            Some(name) => EmailAddress::new(Some(name.as_str()), address.address.as_str()),
            None => address.clone(),
        })
        .collect()
}

/// `Some` when the user's names changed what the header shows, so the sender as carried stays one
/// look away.
pub fn as_sent(shown: &[EmailAddress], raw: &[EmailAddress]) -> Option<String> {
    let raw_line = address_list(raw);
    (address_list(shown) != raw_line).then(|| format!("As sent: {raw_line}"))
}

pub fn subject_text(subject: Option<&str>) -> String {
    subject
        .map(str::trim)
        .filter(|subject| !subject.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| NO_SUBJECT.to_string())
}

pub fn absolute_date(at: jiff::Timestamp, now: jiff::ZonedDateTime) -> String {
    let local = at.to_zoned_datetime(now.time_zone().clone());
    format!(
        "{} at {}",
        local.strftime("%a, %-d %b %Y"),
        crate::times::time(local.time())
    )
}

/// A verb the reader offers under the message; which verbs, in what order, is shared so frontends
/// agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderAction {
    Reply,
    ReplyAll,
    Forward,
    Archive,
    RetrySend,
    CancelSend,
}

impl ReaderAction {
    pub const ALL: [ReaderAction; 4] = [
        ReaderAction::Reply,
        ReaderAction::ReplyAll,
        ReaderAction::Forward,
        ReaderAction::Archive,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            ReaderAction::Reply => "Reply",
            ReaderAction::ReplyAll => "Reply all",
            ReaderAction::Forward => "Forward",
            ReaderAction::Archive => "Archive",
            ReaderAction::RetrySend => "Send again",
            ReaderAction::CancelSend => "Cancel send",
        }
    }

    /// Always a registry command, so undo and the draft resolver see it.
    pub const fn command(self) -> CommandId {
        match self {
            ReaderAction::Reply => CommandId::Reply,
            ReaderAction::ReplyAll => CommandId::ReplyAll,
            ReaderAction::Forward => CommandId::Forward,
            ReaderAction::Archive => CommandId::Archive,
            ReaderAction::RetrySend => CommandId::RetrySend,
            ReaderAction::CancelSend => CommandId::CancelSend,
        }
    }

    /// Archive acts on the whole thread; the other verbs act on the latest message.
    pub const fn scope(self) -> ActionScope {
        match self {
            ReaderAction::Reply | ReaderAction::ReplyAll | ReaderAction::Forward => {
                ActionScope::LatestMessage
            }
            ReaderAction::Archive => ActionScope::WholeConversation,
            ReaderAction::RetrySend | ReaderAction::CancelSend => ActionScope::LatestMessage,
        }
    }

    /// Tooltip and accessible name: says which message the verb acts on. One message gets the bare
    /// verb.
    pub fn describe(self, messages: usize) -> String {
        let title = self.title();
        if messages <= 1 {
            return title.to_owned();
        }
        match self.scope() {
            // "Forward to the latest message" would read as addressing a recipient.
            ActionScope::LatestMessage => match self {
                ReaderAction::Forward => format!("{title} the latest message"),
                _ => format!("{title} to the latest message"),
            },
            ActionScope::WholeConversation if messages == 2 => {
                format!("{title} both messages")
            }
            ActionScope::WholeConversation => format!("{title} all {messages} messages"),
        }
    }

    pub const fn primary(self) -> bool {
        matches!(self, ReaderAction::Reply | ReaderAction::RetrySend)
    }

    /// Never for outgoing mail: `list_identifier` falls back to the sender's domain, which is the
    /// user's own (#1525).
    pub fn unsubscribable(state: Option<DraftState>) -> bool {
        matches!(state, None | Some(DraftState::Sent))
    }
}

/// The bar is fixed: it does not retarget as the reader scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionScope {
    LatestMessage,
    WholeConversation,
}

/// Keys come from the keymap, not the registry defaults; a verb whose key was taken shows no hint.
pub fn actions(keymap: &Keymap) -> Vec<(ReaderAction, Option<String>)> {
    ReaderAction::ALL
        .iter()
        .map(|action| {
            (
                *action,
                keymap.binding(action.command()).map(str::to_string),
            )
        })
        .collect()
}

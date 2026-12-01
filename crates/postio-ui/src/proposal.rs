//! The words of a cleanup proposal's review (ADR 0010): every line is computed by Postio from what
//! the proposal's query matches now, never text an agent wrote.

use postio_core::{CommandId, Keymap};
use postio_model::proposal::{ProposalRefusal, ProposalReview};

use crate::hints::{self, Hint};

pub const TITLE: &str = "Cleanup proposal";

pub const SUBTITLE: &str =
    "An agent proposed deleting this mail \u{b7} Postio counted what it matches now";

pub const NOTHING_WAITING: &str = "No cleanup proposals waiting";

pub const NOTHING_WAITING_WHY: &str =
    "An agent you let propose cleanups puts them here for you to accept or dismiss";

pub const DISMISSED: &str = "Cleanup proposal dismissed; nothing was deleted";

pub const NOTHING_MATCHES: &str = "Nothing matches now, so there is nothing to delete";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderLine {
    pub address: String,
    pub count: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleLine {
    pub from: String,
    pub subject: String,
    pub when: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewButton {
    pub command: CommandId,
    pub label: String,
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReviewView {
    pub title: String,
    pub subtitle: &'static str,
    pub count: String,
    pub moved: Option<String>,
    pub range: Option<String>,
    pub senders: Vec<SenderLine>,
    pub samples: Vec<SampleLine>,
    pub warnings: Vec<String>,
    /// A line in place of the review: nothing waiting, or why it could not be read.
    pub empty: Option<(String, String)>,
    pub buttons: Vec<ReviewButton>,
    pub footer: Vec<Hint>,
}

pub fn waiting(count: usize) -> String {
    if count == 1 {
        "1 cleanup proposal".to_owned()
    } else {
        format!("{count} cleanup proposals")
    }
}

fn messages(count: u64) -> String {
    if count == 1 {
        "1 message".to_owned()
    } else {
        format!("{count} messages")
    }
}

fn title(at: usize, of: usize) -> String {
    if of > 1 {
        format!("{TITLE} {} of {of}", at + 1)
    } else {
        TITLE.to_owned()
    }
}

fn day(at: jiff::Timestamp, zone: &jiff::tz::TimeZone) -> String {
    at.to_zoned_datetime(zone.clone())
        .strftime("%-d %b %Y")
        .to_string()
}

fn range(
    range: Option<(jiff::Timestamp, jiff::Timestamp)>,
    zone: &jiff::tz::TimeZone,
) -> Option<String> {
    let (first, last) = range?;
    let (first, last) = (day(first, zone), day(last, zone));
    Some(if first == last {
        first
    } else {
        format!("{first} \u{2013} {last}")
    })
}

pub fn warnings(review: &ProposalReview) -> Vec<String> {
    let mut said = Vec::new();
    match review.flagged {
        0 => {}
        1 => said.push("1 is flagged".to_owned()),
        many => said.push(format!("{many} are flagged")),
    }
    match review.replied {
        0 => {}
        many => said.push(format!("You replied to {many}")),
    }
    match review.attachments {
        0 => {}
        1 => said.push("1 has an attachment".to_owned()),
        many => said.push(format!("{many} have attachments")),
    }
    said
}

fn buttons(keymap: &Keymap, accept: Option<u64>) -> Vec<ReviewButton> {
    let mut said = Vec::new();
    if let Some(count) = accept {
        said.push(ReviewButton {
            command: CommandId::AcceptProposal,
            label: format!("Delete {count}"),
            key: hints::key(keymap, CommandId::AcceptProposal),
        });
    }
    said.push(ReviewButton {
        command: CommandId::DismissProposal,
        label: "Dismiss".to_owned(),
        key: hints::key(keymap, CommandId::DismissProposal),
    });
    said.push(ReviewButton {
        command: CommandId::Back,
        label: "Decide later".to_owned(),
        key: hints::key(keymap, CommandId::Back),
    });
    said
}

fn footer(keymap: &Keymap, accept: bool, of: usize) -> Vec<Hint> {
    let mut said = Vec::new();
    if accept {
        said.extend(hints::hint(keymap, CommandId::AcceptProposal, "delete"));
    }
    said.extend(hints::hint(keymap, CommandId::DismissProposal, "dismiss"));
    if of > 1 {
        said.extend(hints::pair(
            keymap,
            CommandId::NextProposal,
            CommandId::PreviousProposal,
            "next",
        ));
    }
    said.extend(hints::hint(keymap, CommandId::Back, "later"));
    said
}

/// `at` counts from 0 among the `of` waiting.
pub fn review(
    review: &ProposalReview,
    at: usize,
    of: usize,
    keymap: &Keymap,
    now: &jiff::ZonedDateTime,
) -> ReviewView {
    let zone = now.time_zone();
    let accept = (review.count > 0).then_some(review.count);
    ReviewView {
        title: title(at, of),
        subtitle: SUBTITLE,
        count: if review.count == 0 {
            NOTHING_MATCHES.to_owned()
        } else {
            format!("Delete {}", messages(review.count))
        },
        moved: (review.count != review.proposal.proposed).then(|| {
            format!(
                "Proposed as {}; {} now",
                review.proposal.proposed,
                if review.count == 1 {
                    "1 matches".to_owned()
                } else {
                    format!("{} match", review.count)
                }
            )
        }),
        range: range(review.range, zone),
        senders: review
            .senders
            .iter()
            .map(|(address, count)| SenderLine {
                address: address.clone(),
                count: count.to_string(),
            })
            .collect(),
        samples: review
            .samples
            .iter()
            .map(|sample| SampleLine {
                from: sample
                    .from
                    .as_ref()
                    .map(|from| {
                        from.name
                            .clone()
                            .filter(|name| !name.trim().is_empty())
                            .unwrap_or_else(|| from.address.clone())
                    })
                    .unwrap_or_default(),
                subject: sample.subject.clone().unwrap_or_default(),
                when: crate::row::timestamp(sample.received_at, now.clone()),
            })
            .collect(),
        warnings: warnings(review),
        empty: None,
        buttons: buttons(keymap, accept),
        footer: footer(keymap, accept.is_some(), of),
    }
}

pub fn nothing_waiting(keymap: &Keymap) -> ReviewView {
    ReviewView {
        title: TITLE.to_owned(),
        subtitle: SUBTITLE,
        empty: Some((NOTHING_WAITING.to_owned(), NOTHING_WAITING_WHY.to_owned())),
        footer: hints::hint(keymap, CommandId::Back, "close")
            .into_iter()
            .collect(),
        ..ReviewView::default()
    }
}

/// Why a review could not be read or an accept did not run, for the person.
pub fn refused(refusal: &ProposalRefusal) -> String {
    match refusal {
        ProposalRefusal::Full => "Ten cleanup proposals are already waiting".to_owned(),
        ProposalRefusal::NotShared => {
            "Postio no longer shares this mail with agents, so the proposal cannot be reviewed"
                .to_owned()
        }
        ProposalRefusal::Gone => "This proposal was already decided".to_owned(),
        ProposalRefusal::Moved { now } => format!(
            "Nothing deleted: it matches {} now. Check the new count, then accept again",
            messages(*now)
        ),
        ProposalRefusal::Store(error) => error.clone(),
    }
}

pub fn unreadable(at: usize, of: usize, refusal: &ProposalRefusal, keymap: &Keymap) -> ReviewView {
    ReviewView {
        title: title(at, of),
        subtitle: SUBTITLE,
        empty: Some((
            "This proposal cannot be reviewed".to_owned(),
            refused(refusal),
        )),
        buttons: buttons(keymap, None),
        footer: footer(keymap, false, of),
        ..ReviewView::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postio_model::proposal::{Proposal, ProposalSample, ProposalState};
    use postio_model::{AccountId, EmailAddress, MessageId, ProposalId};

    fn at(text: &str) -> jiff::Timestamp {
        text.parse().unwrap()
    }

    fn now() -> jiff::ZonedDateTime {
        at("2026-11-12T15:00:00Z").to_zoned_datetime(jiff::tz::TimeZone::UTC)
    }

    fn keymap() -> Keymap {
        Keymap::resolve_on(
            &postio_config::KeyBindings::default(),
            postio_config::paths::Platform::Freedesktop,
        )
    }

    fn proposed(proposed: u64, count: u64) -> ProposalReview {
        ProposalReview {
            proposal: Proposal {
                id: ProposalId::new(1),
                account: AccountId::new(1),
                query: "from:news@example.com".to_owned(),
                proposed,
                created_at: at("2026-11-12T09:00:00Z"),
                state: ProposalState::Waiting,
            },
            count,
            range: Some((at("2025-03-03T10:00:00Z"), at("2026-11-12T08:00:00Z"))),
            senders: vec![
                ("news@example.com".to_owned(), 40),
                ("deals@example.com".to_owned(), 2),
            ],
            samples: vec![ProposalSample {
                message: MessageId::new(7),
                from: Some(EmailAddress::new(Some("Weekly News"), "news@example.com")),
                subject: Some("This week's offers".to_owned()),
                received_at: at("2026-11-12T08:00:00Z"),
            }],
            flagged: 1,
            replied: 2,
            attachments: 0,
        }
    }

    #[test]
    fn the_review_says_what_postio_counted() {
        let view = review(&proposed(42, 42), 0, 1, &keymap(), &now());
        assert_eq!(view.title, "Cleanup proposal");
        assert_eq!(view.count, "Delete 42 messages");
        assert_eq!(view.moved, None);
        assert_eq!(
            view.range.as_deref(),
            Some("3 Mar 2025 \u{2013} 12 Nov 2026")
        );
        assert_eq!(
            view.senders[0],
            SenderLine {
                address: "news@example.com".to_owned(),
                count: "40".to_owned()
            }
        );
        assert_eq!(view.samples[0].subject, "This week's offers");
        assert_eq!(view.samples[0].when, "08:00");
        assert_eq!(view.warnings, ["1 is flagged", "You replied to 2"]);
        assert_eq!(
            view.buttons
                .iter()
                .map(|button| (button.label.as_str(), button.key.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("Delete 42", Some("#")),
                ("Dismiss", Some("-")),
                ("Decide later", Some("Escape"))
            ]
        );
    }

    #[test]
    fn a_count_that_moved_says_both() {
        let view = review(&proposed(40, 42), 1, 3, &keymap(), &now());
        assert_eq!(view.title, "Cleanup proposal 2 of 3");
        assert_eq!(view.moved.as_deref(), Some("Proposed as 40; 42 match now"));
        assert!(view.footer.iter().any(|hint| hint.label == "next"));
    }

    #[test]
    fn nothing_matching_offers_no_delete() {
        let view = review(&proposed(5, 0), 0, 1, &keymap(), &now());
        assert_eq!(view.count, NOTHING_MATCHES);
        assert!(
            view.buttons
                .iter()
                .all(|button| button.command != CommandId::AcceptProposal)
        );
    }

    #[test]
    fn the_strip_counts_what_waits() {
        assert_eq!(waiting(1), "1 cleanup proposal");
        assert_eq!(waiting(3), "3 cleanup proposals");
    }

    #[test]
    fn a_stale_accept_says_the_new_count() {
        assert_eq!(
            refused(&ProposalRefusal::Moved { now: 1 }),
            "Nothing deleted: it matches 1 message now. Check the new count, then accept again"
        );
    }
}

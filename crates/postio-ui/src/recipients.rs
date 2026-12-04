//! Recipient completion: when it is offered, which suggestions, their order, and what accepting one
//! does to the field.

use std::cmp::Ordering;

use postio_model::address::current_entry;
use postio_model::contact_group::RecipientCandidate;
use postio_model::{Contact, ContactSource, EmailAddress};

/// One character matches most of an address book; four is where a prefix identifies somebody
/// (#424).
pub const MIN_COMPLETION_PREFIX: usize = 4;

/// A group shows its name and size, since accepting it inserts several addresses.
pub fn candidate_label(candidate: &RecipientCandidate) -> String {
    match candidate {
        RecipientCandidate::Contact(address) => address.to_string(),
        RecipientCandidate::Group { name, members } => {
            format!("{name} ({} people)", members.len())
        }
    }
}

/// A group inserts every member as its own address, as if typed; there is no group reference.
pub fn accepted(text: &str, candidate: &RecipientCandidate) -> String {
    let inserted: String = match candidate {
        RecipientCandidate::Contact(address) => format!("{address}, "),
        RecipientCandidate::Group { members, .. } => members
            .iter()
            .map(|address| format!("{address}, "))
            .collect(),
    };
    let (start, _) = current_entry(text);
    let mut replaced = text.to_owned();
    replaced.replace_range(start.., &inserted);
    replaced
}

pub fn prefix(text: &str) -> Option<&str> {
    let (_, token) = current_entry(text);
    (token.chars().count() >= MIN_COMPLETION_PREFIX).then_some(token)
}

/// A person and how many times the user has written to any of their addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correspondent {
    pub contact: Contact,
    /// Summed from `correspondents.sent_count`; zero until read.
    pub sent_count: u32,
}

impl From<Contact> for Correspondent {
    fn from(contact: Contact) -> Self {
        Self {
            contact,
            sent_count: 0,
        }
    }
}

/// At most `limit` candidates for `prefix`: groups whose name begins with it first, then people
/// by letters written, address-book band, recency and frequency.
/// A person is offered once per address under their one name; a group with no members is never
/// offered.
pub fn suggest(
    groups: &[(String, Vec<EmailAddress>)],
    correspondents: &[Correspondent],
    prefix: &str,
    limit: usize,
) -> Vec<RecipientCandidate> {
    suggest_ranked(groups, correspondents, prefix, limit, false)
}

/// As `suggest`, and with `by_kind` a robot, list or newsletter ranks below every person unless the
/// user has written to it.
pub fn suggest_ranked(
    groups: &[(String, Vec<EmailAddress>)],
    correspondents: &[Correspondent],
    prefix: &str,
    limit: usize,
    by_kind: bool,
) -> Vec<RecipientCandidate> {
    let prefix = prefix.trim().to_lowercase();
    let mut candidates: Vec<RecipientCandidate> = groups
        .iter()
        .filter(|(name, members)| !members.is_empty() && name.to_lowercase().starts_with(&prefix))
        .map(|(name, members)| RecipientCandidate::Group {
            name: name.clone(),
            members: members.clone(),
        })
        .take(limit)
        .collect();
    let mut matching: Vec<&Correspondent> = correspondents
        .iter()
        .filter(|row| completes(&row.contact, &prefix))
        .collect();
    // Stable: rows the rule cannot tell apart keep the directory's order.
    matching.sort_by(|a, b| rank(a, b, by_kind));
    candidates.extend(
        matching
            .into_iter()
            .flat_map(|row| offered_addresses(&row.contact))
            .map(RecipientCandidate::Contact),
    );
    candidates.truncate(limit);
    candidates
}

/// Order: more letters written, then a contact the user made or imported over one only seen in
/// mail, then the more lately seen (never seen last), then the more often seen. Until letters are
/// counted every count is zero and this is the store's order.
fn rank(a: &Correspondent, b: &Correspondent, by_kind: bool) -> Ordering {
    let band = |row: &Correspondent| row.contact.source == ContactSource::Mail;
    let demoted = |row: &Correspondent| {
        by_kind
            && row.sent_count == 0
            && !matches!(
                row.contact.kind,
                postio_model::ContactKind::Person | postio_model::ContactKind::Company
            )
    };
    demoted(a)
        .cmp(&demoted(b))
        .then_with(|| b.sent_count.cmp(&a.sent_count))
        .then_with(|| band(a).cmp(&band(b)))
        .then_with(|| b.contact.last_seen_at.cmp(&a.contact.last_seen_at))
        .then_with(|| b.contact.times_seen.cmp(&a.contact.times_seen))
}

fn completes(person: &Contact, prefix: &str) -> bool {
    prefix.is_empty()
        || person
            .addresses
            .iter()
            .any(|owned| owned.address.address.to_lowercase().starts_with(prefix))
        || [person.name.as_deref(), person.seen_name.as_deref()]
            .into_iter()
            .flatten()
            .any(|name| begins_a_word(&name.to_lowercase(), prefix))
}

fn begins_a_word(text: &str, prefix: &str) -> bool {
    text.starts_with(prefix)
        || text
            .match_indices(' ')
            .any(|(at, _)| text[at + 1..].starts_with(prefix))
}

fn offered_addresses(person: &Contact) -> Vec<EmailAddress> {
    let name = person_name(person);
    person
        .addresses
        .iter()
        .map(|owned| EmailAddress::new(name.clone(), owned.address.address.clone()))
        .collect()
}

pub fn preferred_address(person: &Contact) -> Option<EmailAddress> {
    person
        .preferred_address()
        .map(|owned| EmailAddress::new(person_name(person), owned.address.address.clone()))
}

fn person_name(person: &Contact) -> Option<String> {
    [person.name.as_deref(), person.seen_name.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .map(str::to_owned)
}

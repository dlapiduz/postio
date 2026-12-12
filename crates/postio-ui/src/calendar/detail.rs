use jiff::civil::Date;
use postio_core::{CommandId, Keymap};
use postio_model::EmailAddress;
use postio_model::calendar::{EventDetail, EventRole, Participation};

use super::card;
use super::grid::{Occurrence, Reply, When};
use crate::hints::{self, Hint};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Organiser,
    Guest { organiser: String },
    Invited,
    ReadOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verb {
    pub command: CommandId,
    pub label: String,
    pub key: Option<String>,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRow {
    pub initials: String,
    pub name: String,
    pub note: String,
    pub answer: String,
    pub tentative: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhereRow {
    pub call: bool,
    pub text: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailPanel {
    pub event: String,
    pub colour: String,
    pub calendar_line: String,
    pub title: String,
    pub when: String,
    pub countdown: Option<String>,
    pub role: Role,
    pub verbs: Vec<Verb>,
    pub people_heading: Option<String>,
    pub people: Vec<PersonRow>,
    pub where_rows: Vec<WhereRow>,
    pub notes: String,
    pub related_heading: Option<String>,
    pub related: Vec<RelatedRow>,
    pub empty: Option<String>,
    pub banner: Option<String>,
    pub private_note: Option<PrivateNote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateNote {
    pub heading: String,
    pub text: String,
    pub said: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedRow {
    pub message: postio_model::ids::MessageId,
    pub subject: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlap {
    pub event: String,
    pub title: String,
    pub time: String,
    pub colour: String,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitationPopover {
    pub event: String,
    pub colour: String,
    pub calendar_line: String,
    pub title: String,
    pub when: String,
    pub overlaps_heading: Option<String>,
    pub overlaps: Vec<Overlap>,
    pub people_heading: Option<String>,
    pub people: Vec<PersonRow>,
    pub verbs: Vec<Verb>,
    pub move_key: Option<Hint>,
    pub mail: Option<RelatedRow>,
    pub keys: Vec<Hint>,
}

#[derive(Debug, Clone, Copy)]
pub struct About<'a> {
    pub event: &'a Occurrence,
    pub detail: &'a EventDetail,
    pub account: Option<&'a str>,
    pub me: &'a [String],
    pub now: jiff::Timestamp,
    pub today: Date,
    pub zone: &'a jiff::tz::TimeZone,
}

pub fn role(detail: &EventDetail) -> Role {
    if detail.entry.my_partstat.as_deref() == Some("NEEDS-ACTION") {
        return Role::Invited;
    }
    match &detail.role {
        EventRole::Guest { organiser } => Role::Guest {
            organiser: name_of(organiser),
        },
        EventRole::Organiser { .. } => Role::Organiser,
        EventRole::Alone if !detail.writable => Role::ReadOnly,
        EventRole::Alone => Role::Organiser,
    }
}

pub fn panel(about: &About<'_>, keymap: &Keymap) -> DetailPanel {
    let detail = about.detail;
    let role = role(detail);
    let people = people(detail, about.me);
    let empty = (people.is_empty() && detail.entry.location.trim().is_empty())
        .then(|| "No guests and no place set".to_owned());
    DetailPanel {
        event: about.event.id.clone(),
        colour: about.event.colour.clone(),
        calendar_line: calendar_line(about, &role),
        title: about.event.title.clone(),
        when: day_and_time(about.event, about.today),
        countdown: countdown_within_a_day(detail, about.now),
        verbs: panel_verbs(&role, detail, keymap),
        people_heading: (!people.is_empty()).then(|| format!("People \u{b7} {}", people.len())),
        people,
        where_rows: where_rows(detail),
        notes: detail.notes.trim().to_owned(),
        related_heading: (!detail.related.is_empty()).then(|| "Related mail".to_owned()),
        related: related_rows(about),
        empty,
        banner: match &detail.role {
            EventRole::Guest { organiser } if role != Role::Invited => {
                Some(super::guest_banner(organiser))
            }
            _ => None,
        },
        private_note: detail
            .private_note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .map(|note| PrivateNote {
                heading: "Only you see this".to_owned(),
                text: note.to_owned(),
                said: "Private note, kept in Postio and never sent".to_owned(),
            }),
        role,
    }
}

pub fn invitation(about: &About<'_>, events: &[Occurrence], keymap: &Keymap) -> InvitationPopover {
    let detail = about.detail;
    let role = role(detail);
    let overlaps = overlaps(about.event, events);
    let people = people(detail, about.me);
    let going = going(detail);
    let mut when = day_and_time(about.event, about.today);
    let place = super::place_of(&detail.entry.location);
    if !place.is_empty() {
        when.push_str(&format!(" \u{b7} {place}"));
    }
    if let Some(organiser) = &detail.organiser {
        when.push_str(&format!(" \u{b7} from {}", name_of(organiser)));
    }
    let movable = overlaps.iter().any(|overlap| overlap.mine);
    let mut keys = answer_keys(keymap);
    if movable {
        keys.extend(hints::hint(
            keymap,
            CommandId::MoveEvent,
            "move the conflict",
        ));
    }
    keys.extend(hints::hint(keymap, CommandId::Back, "close"));
    InvitationPopover {
        event: about.event.id.clone(),
        colour: about.event.colour.clone(),
        calendar_line: calendar_line(about, &role),
        title: about.event.title.clone(),
        when,
        overlaps_heading: match overlaps.len() {
            0 => None,
            1 => Some("Overlaps 1 event".to_owned()),
            n => Some(format!("Overlaps {n} events")),
        },
        overlaps,
        people_heading: (!people.is_empty())
            .then(|| format!("{} invited \u{b7} {going} going", people.len())),
        people,
        verbs: answer_verbs(keymap, &role),
        move_key: movable
            .then(|| hints::hint(keymap, CommandId::MoveEvent, "move it"))
            .flatten(),
        mail: detail.invitation.and_then(|message| {
            related_rows(about)
                .into_iter()
                .find(|row| row.message == message)
        }),
        keys,
    }
}

fn related_rows(about: &About<'_>) -> Vec<RelatedRow> {
    about
        .detail
        .related
        .iter()
        .map(|mail| {
            let at = mail.at.to_zoned_datetime(about.zone.clone());
            let when = format!(
                "{}, {}",
                day_said(at.date(), about.today),
                crate::times::time(at.time())
            );
            RelatedRow {
                message: mail.message,
                subject: mail.subject.clone(),
                detail: if mail.from.is_empty() {
                    when
                } else {
                    format!("{} \u{b7} {when}", mail.from)
                },
            }
        })
        .collect()
}

fn calendar_line(about: &About<'_>, role: &Role) -> String {
    let mut line = about.detail.entry.calendar_name.clone();
    if let Some(account) = about.account {
        line.push_str(&format!(" \u{b7} {account}"));
    }
    match role {
        Role::Invited => line.push_str(" \u{b7} invitation, not answered"),
        Role::Guest { .. } => line.push_str(" \u{b7} you\u{2019}re a guest"),
        Role::ReadOnly => line.push_str(" \u{b7} read-only"),
        Role::Organiser => {}
    }
    line
}

fn day_and_time(event: &Occurrence, today: Date) -> String {
    let (first, time) = match &event.when {
        When::Timed { start, .. } => (start.date, card::time_range(event)),
        When::AllDay { first, .. } => (*first, "all day".to_owned()),
    };
    format!("{}, {time}", day_said(first, today))
}

fn day_said(first: Date, today: Date) -> String {
    match (first - today).get_days() {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        -1 => "Yesterday".to_owned(),
        _ if first.year() == today.year() => first.strftime("%a %-d %b").to_string(),
        _ => first.strftime("%a %-d %b %Y").to_string(),
    }
}

fn countdown_within_a_day(detail: &EventDetail, now: jiff::Timestamp) -> Option<String> {
    let entry = &detail.entry;
    if entry.all_day || entry.end <= now {
        return None;
    }
    let minutes = |span: jiff::SignedDuration| u32::try_from(span.as_mins()).unwrap_or(0);
    if entry.start <= now {
        return Some(format!(
            "ends in {}",
            super::load::duration(minutes(entry.end.duration_since(now)).max(1))
        ));
    }
    let until = minutes(entry.start.duration_since(now)).max(1);
    (until < 24 * 60).then(|| format!("starts in {}", super::load::duration(until)))
}

fn panel_verbs(role: &Role, detail: &EventDetail, keymap: &Keymap) -> Vec<Verb> {
    let verb = |command, label: &str, primary| Verb {
        command,
        label: label.to_owned(),
        key: hints::key(keymap, command),
        primary,
    };
    let has_people = detail.organiser.is_some() || !detail.attendees.is_empty();
    let join = detail
        .call
        .is_some()
        .then(|| verb(CommandId::JoinCall, "Join", true));
    let mut verbs: Vec<Verb> = join.into_iter().collect();
    verbs.extend(match role {
        Role::Invited => answer_verbs(keymap, role),
        Role::Guest { organiser } => {
            let first = organiser.split_whitespace().next().unwrap_or(organiser);
            let mut verbs = vec![verb(
                CommandId::EmailAttendees,
                &format!("Email {first}"),
                false,
            )];
            verbs.push(verb(CommandId::ProposeTime, "Propose a time", false));
            verbs.push(verb(CommandId::EditEvent, "Private note", false));
            verbs.push(match detail.entry.my_partstat.as_deref() {
                Some("DECLINED") => verb(CommandId::AcceptInvite, "Accept", false),
                _ => verb(CommandId::DeclineInvite, "Decline", false),
            });
            verbs
        }
        Role::Organiser => vec![verb(CommandId::EditEvent, "Edit", false)],
        Role::ReadOnly => Vec::new(),
    });
    if matches!(role, Role::Guest { .. }) {
        return verbs;
    }
    if has_people {
        verbs.push(verb(CommandId::EmailAttendees, "Email attendees", false));
    }
    verbs
}

fn answer_verbs(keymap: &Keymap, role: &Role) -> Vec<Verb> {
    let invited = *role == Role::Invited;
    [
        (CommandId::AcceptInvite, "Accept", invited),
        (CommandId::TentativeInvite, "Maybe", false),
        (CommandId::DeclineInvite, "Decline", false),
    ]
    .into_iter()
    .map(|(command, label, primary)| Verb {
        command,
        label: label.to_owned(),
        key: hints::key(keymap, command),
        primary,
    })
    .collect()
}

fn answer_keys(keymap: &Keymap) -> Vec<Hint> {
    [
        (CommandId::AcceptInvite, "accept"),
        (CommandId::TentativeInvite, "maybe"),
        (CommandId::DeclineInvite, "decline"),
    ]
    .into_iter()
    .filter_map(|(command, label)| hints::hint(keymap, command, label))
    .collect()
}

fn name_of(address: &EmailAddress) -> String {
    address
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| address.address.clone())
}

fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '@' || c == '.')
        .filter(|word| !word.is_empty())
        .collect();
    let letters: String = match words.as_slice() {
        [] => String::new(),
        [one] => one.chars().take(2).collect(),
        [first, .., last] if !name.contains('@') => {
            first.chars().take(1).chain(last.chars().take(1)).collect()
        }
        [first, ..] => first.chars().take(2).collect(),
    };
    letters.to_uppercase()
}

fn answer_word(answer: Participation) -> (&'static str, bool) {
    match answer {
        Participation::Accepted => ("accepted", false),
        Participation::Tentative => ("maybe", true),
        Participation::Declined => ("declined", false),
        Participation::NeedsAction => ("no reply", false),
        Participation::Delegated => ("delegated", false),
    }
}

fn people(detail: &EventDetail, me: &[String]) -> Vec<PersonRow> {
    let is_me = |address: &EmailAddress| {
        me.iter()
            .any(|mine| mine.eq_ignore_ascii_case(&address.address))
    };
    let row = |address: &EmailAddress, note: &str, answer: Option<Participation>| {
        let name = if is_me(address) {
            "You".to_owned()
        } else {
            name_of(address)
        };
        let (answer, tentative) = answer.map_or(("", false), answer_word);
        PersonRow {
            initials: initials(&name_of(address)),
            name,
            note: note.to_owned(),
            answer: answer.to_owned(),
            tentative,
        }
    };
    let mut rows = Vec::new();
    if let Some(organiser) = &detail.organiser {
        let answer = detail
            .attendees
            .iter()
            .find(|(attendee, _)| attendee.same_address(organiser))
            .map(|(_, answer)| *answer);
        rows.push(row(organiser, "organiser", answer));
    }
    for (attendee, answer) in &detail.attendees {
        if detail
            .organiser
            .as_ref()
            .is_some_and(|organiser| organiser.same_address(attendee))
        {
            continue;
        }
        rows.push(row(attendee, "", Some(*answer)));
    }
    rows
}

fn going(detail: &EventDetail) -> usize {
    let organiser_listed = detail.organiser.as_ref().is_some_and(|organiser| {
        detail
            .attendees
            .iter()
            .any(|(attendee, _)| attendee.same_address(organiser))
    });
    let accepted = detail
        .attendees
        .iter()
        .filter(|(_, answer)| *answer == Participation::Accepted)
        .count();
    accepted + usize::from(detail.organiser.is_some() && !organiser_listed)
}

fn where_rows(detail: &EventDetail) -> Vec<WhereRow> {
    let location = detail.entry.location.trim();
    let link = detail.call.clone();
    let mut rows = Vec::new();
    if let Some(link) = &link {
        rows.push(WhereRow {
            call: true,
            text: link
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .to_owned(),
            note: "Video call".to_owned(),
        });
    }
    let place: Vec<&str> = location
        .split('\u{b7}')
        .map(str::trim)
        .filter(|part| !part.is_empty() && link.as_deref().is_none_or(|link| !link.contains(part)))
        .collect();
    if !place.is_empty() {
        rows.push(WhereRow {
            call: false,
            text: place.join(" \u{b7} "),
            note: String::new(),
        });
    }
    rows
}

fn overlaps(event: &Occurrence, events: &[Occurrence]) -> Vec<Overlap> {
    let When::Timed { start, end } = &event.when else {
        return Vec::new();
    };
    events
        .iter()
        .filter(|other| other.id != event.id)
        .filter_map(|other| match &other.when {
            When::Timed {
                start: other_start,
                end: other_end,
            } if other_start < end && start < other_end => Some(Overlap {
                event: other.id.clone(),
                title: other.title.clone(),
                time: format!("{} \u{b7} {}", card::time_range(other), other.calendar_name),
                colour: other.colour.clone(),
                mine: other.reply == Reply::None,
            }),
            _ => None,
        })
        .collect()
}

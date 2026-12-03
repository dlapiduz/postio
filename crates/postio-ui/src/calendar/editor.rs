use postio_core::{CommandId, Keymap};
use postio_model::calendar::EditScope;

use crate::hints::{Hint, hint};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorField {
    Title,
    Starts,
    Ends,
    Location,
    People,
    Notes,
}

impl EditorField {
    pub const ALL: [EditorField; 6] = [
        EditorField::Title,
        EditorField::Starts,
        EditorField::Ends,
        EditorField::Location,
        EditorField::People,
        EditorField::Notes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EditorField::Title => "Title",
            EditorField::Starts => "Starts",
            EditorField::Ends => "Ends",
            EditorField::Location => "Where",
            EditorField::People => "People",
            EditorField::Notes => "Notes",
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            EditorField::Title => "What is it?",
            EditorField::Starts => "thu 3pm or 24 nov 09:30",
            EditorField::Ends => "1h, 90m, until 4",
            EditorField::Location => "A room or an address",
            EditorField::People => "Names or addresses, separated by commas",
            EditorField::Notes => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorView {
    pub heading: String,
    pub fields: Vec<(EditorField, String)>,
    pub when: Result<String, String>,
    pub scope: Option<EditScope>,
    pub scope_sentences: Vec<(EditScope, String)>,
    pub guests: Option<GuestSwitch>,
    pub suggestions: Vec<String>,
    pub error: Option<String>,
    pub keys: Vec<Hint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestSwitch {
    pub said: String,
    pub on: bool,
}

pub fn guests_sentence(guests: usize, deleting: bool) -> String {
    let (who, told, verb) = match (guests, deleting) {
        (1, false) => ("the guest".to_owned(), "gets an update by email", "move"),
        (1, true) => ("the guest".to_owned(), "is told it is cancelled", "delete"),
        (n, false) => (format!("the {n} guests"), "get an update by email", "move"),
        (n, true) => (
            format!("the {n} guests"),
            "are told it is cancelled",
            "delete",
        ),
    };
    format!("You organise this event, so {who} {told}. Turn off to {verb} it without telling them.")
}

pub fn scope_label(scope: EditScope) -> &'static str {
    match scope {
        EditScope::This => "This event",
        EditScope::ThisAndFollowing => "This and following",
        EditScope::All => "All events",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeChange {
    Moves {
        day: jiff::civil::Date,
        from: jiff::civil::Time,
        to: jiff::civil::Time,
    },
    Goes {
        day: jiff::civil::Date,
    },
    Changes {
        day: jiff::civil::Date,
    },
}

pub fn scope_sentence(change: &ScopeChange, scope: EditScope) -> String {
    let day = |day: &jiff::civil::Date| day.strftime("%A %-d %B").to_string();
    let clock = |at: &jiff::civil::Time| crate::times::time(*at);
    match (change, scope) {
        (ScopeChange::Moves { day: on, from, to }, EditScope::This) => format!(
            "{} moves to {}. The others stay at {}.",
            day(on),
            clock(to),
            clock(from)
        ),
        (ScopeChange::Moves { day: on, from, to }, EditScope::ThisAndFollowing) => format!(
            "{} and the ones after move to {}. Earlier ones stay at {}.",
            day(on),
            clock(to),
            clock(from)
        ),
        (ScopeChange::Moves { to, .. }, EditScope::All) => {
            format!("Every one moves to {}.", clock(to))
        }
        (ScopeChange::Goes { day: on }, EditScope::This) => {
            format!("Only {} is deleted. The others stay.", day(on))
        }
        (ScopeChange::Goes { day: on }, EditScope::ThisAndFollowing) => format!(
            "{} and the ones after are deleted. Earlier ones stay.",
            day(on)
        ),
        (ScopeChange::Goes { .. }, EditScope::All) => "Every one is deleted.".to_owned(),
        (ScopeChange::Changes { day: on }, EditScope::This) => {
            format!("Only {} changes. The others stay as they are.", day(on))
        }
        (ScopeChange::Changes { day: on }, EditScope::ThisAndFollowing) => format!(
            "{} and the ones after change. Earlier ones stay as they are.",
            day(on)
        ),
        (ScopeChange::Changes { .. }, EditScope::All) => "Every one changes.".to_owned(),
    }
}

pub fn heading(editing: bool) -> &'static str {
    if editing { "Edit event" } else { "New event" }
}

pub fn free_said(suggestions: &[String]) -> String {
    format!("Free: {}", suggestions.join(" \u{b7} "))
}

pub fn start_text(at: jiff::Timestamp, zone: &jiff::tz::TimeZone) -> String {
    let at = at.to_zoned_datetime(zone.clone());
    format!(
        "{} {}",
        at.strftime("%-d %b"),
        crate::times::time(at.time())
    )
}

pub fn length_text(length: jiff::SignedDuration) -> String {
    let minutes = length.as_mins().max(0);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h{minutes:02}"),
    }
}

pub fn when_line(
    start: jiff::Timestamp,
    end: jiff::Timestamp,
    zone: &jiff::tz::TimeZone,
) -> String {
    let (start, end) = (
        start.to_zoned_datetime(zone.clone()),
        end.to_zoned_datetime(zone.clone()),
    );
    if start.date() == end.date() {
        format!(
            "{} \u{2013} {}",
            crate::times::day_time(start.datetime()),
            crate::times::time(end.time())
        )
    } else {
        format!(
            "{} \u{2013} {}",
            crate::times::day_time(start.datetime()),
            crate::times::day_time(end.datetime())
        )
    }
}

pub fn unread_start(typed: &str) -> String {
    format!("Postio cannot read \u{201c}{typed}\u{201d} as a start")
}

pub fn unread_end(typed: &str) -> String {
    format!("Postio cannot read \u{201c}{typed}\u{201d} as an end after the start")
}

pub const NO_TITLE: &str = "Give the event a title";

pub const NO_MOVE_TIME: &str = "Type when to move it to";

pub fn where_now(
    start: jiff::Timestamp,
    end: jiff::Timestamp,
    zone: &jiff::tz::TimeZone,
) -> String {
    format!("Now {}", when_line(start, end, zone))
}

pub fn verb_keys(keymap: &Keymap, confirm: CommandId, verb: &str) -> Vec<Hint> {
    hint(keymap, confirm, verb)
        .into_iter()
        .chain(hint(keymap, CommandId::Back, "cancel"))
        .collect()
}

pub fn keys(keymap: &Keymap, inviting: bool) -> Vec<Hint> {
    let mut keys: Vec<Hint> = hint(keymap, CommandId::SaveEvent, "save")
        .into_iter()
        .collect();
    if inviting {
        keys.extend(hint(keymap, CommandId::SaveAndSendEvent, "save and invite"));
    }
    keys.extend(hint(keymap, CommandId::Back, "cancel"));
    keys
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn a_start_written_out_reads_back_as_itself() {
        let at = jiff::civil::datetime(2026, 11, 24, 15, 30, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        let text = start_text(at, &jiff::tz::TimeZone::UTC);
        assert_eq!(text, "24 Nov 15:30");
        let now = jiff::civil::datetime(2026, 11, 23, 9, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        let now = now.to_zoned_datetime(jiff::tz::TimeZone::UTC);
        assert_eq!(
            postio_search::date::parse_when(&text, now).map(|when| when.timestamp()),
            Some(at)
        );
    }

    #[test]
    fn the_guests_switch_says_who_is_told_and_how() {
        assert_eq!(
            guests_sentence(6, false),
            "You organise this event, so the 6 guests get an update by email. \
             Turn off to move it without telling them."
        );
        assert_eq!(
            guests_sentence(1, true),
            "You organise this event, so the guest is told it is cancelled. \
             Turn off to delete it without telling them."
        );
    }

    #[test]
    fn a_length_is_written_the_way_it_is_typed() {
        assert_eq!(length_text(jiff::SignedDuration::from_mins(45)), "45m");
        assert_eq!(length_text(jiff::SignedDuration::from_mins(60)), "1h");
        assert_eq!(length_text(jiff::SignedDuration::from_mins(90)), "1h30");
        assert_eq!(length_text(jiff::SignedDuration::from_mins(125)), "2h05");
    }

    #[test]
    fn the_when_line_names_the_day_once_unless_it_runs_over() {
        let start = jiff::civil::datetime(2026, 11, 24, 15, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        assert_eq!(
            when_line(
                start,
                start + jiff::SignedDuration::from_mins(90),
                &jiff::tz::TimeZone::UTC
            ),
            "Tue 24 Nov, 15:00 \u{2013} 16:30"
        );
        assert_eq!(
            when_line(
                start,
                start + jiff::SignedDuration::from_hours(10),
                &jiff::tz::TimeZone::UTC
            ),
            "Tue 24 Nov, 15:00 \u{2013} Wed 25 Nov, 01:00"
        );
    }
}

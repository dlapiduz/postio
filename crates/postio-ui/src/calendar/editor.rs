use jiff::civil::Weekday;
use postio_core::{CommandId, Keymap};
use postio_model::calendar::{EditScope, Frequency, Repeat};
use postio_model::ids::CalendarId;

use super::quick_add::Choice;

use crate::hints::{Hint, hint};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorField {
    Title,
    Starts,
    Ends,
    Repeat,
    Location,
    Calendar,
    People,
    Remind,
    Notes,
}

impl EditorField {
    pub const ALL: [EditorField; 9] = [
        EditorField::Title,
        EditorField::Starts,
        EditorField::Ends,
        EditorField::Repeat,
        EditorField::Location,
        EditorField::Calendar,
        EditorField::People,
        EditorField::Remind,
        EditorField::Notes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EditorField::Title => "Title",
            EditorField::Starts => "Starts",
            EditorField::Ends => "Ends",
            EditorField::Repeat => "Repeats",
            EditorField::Location => "Where",
            EditorField::Calendar => "Calendar",
            EditorField::People => "People",
            EditorField::Remind => "Remind",
            EditorField::Notes => "Notes",
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            EditorField::Title => "What is it?",
            EditorField::Starts => "thu 3pm, or a day alone for all day",
            EditorField::Ends => "1h, 90m, until 4, 3 days",
            EditorField::Repeat => "never, weekly, weekdays, every 2 weeks until 5 dec",
            EditorField::Location => "A room or an address",
            EditorField::Calendar => "The calendar it is kept on",
            EditorField::People => "Names or addresses, separated by commas",
            EditorField::Remind => "10m, 1 hour, 1 day, or none",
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
    /// One per sentence where the question is a step of its own that answers to keys.
    pub scope_keys: Vec<Hint>,
    pub guests: Option<GuestSwitch>,
    pub suggestions: Vec<String>,
    pub error: Option<String>,
    pub keys: Vec<Hint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestSwitch {
    pub said: String,
    pub on: bool,
    /// The calendar's server emails the guests whatever Postio writes, so the switch cannot turn.
    pub fixed: bool,
}

/// What the switch says where it cannot be honoured: a server that schedules tells every guest of
/// a change, and of a cancellation if a guest is taken out of its care (RFC 6638 3.2.1.2).
pub fn server_tells_sentence(guests: usize, deleting: bool) -> String {
    let who = match guests {
        1 => "the guest".to_owned(),
        n => format!("the {n} guests"),
    };
    if deleting {
        format!(
            "You organise this event on a calendar whose server tells {who} it is cancelled \
             itself. Postio cannot delete it without telling them."
        )
    } else {
        format!(
            "You organise this event on a calendar whose server emails {who} an update itself. \
             Postio cannot change it without telling them."
        )
    }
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

pub const SCOPES: [(EditScope, CommandId); 3] = [
    (EditScope::This, CommandId::ScopeThis),
    (EditScope::ThisAndFollowing, CommandId::ScopeFollowing),
    (EditScope::All, CommandId::ScopeAll),
];

pub fn scope_keys(keymap: &Keymap) -> Vec<Hint> {
    SCOPES
        .iter()
        .filter_map(|(_, command)| {
            hint(keymap, *command, postio_core::registry::get(*command).title)
        })
        .collect()
}

/// The heading of the step that asks which occurrences, named for what is being done to them.
pub fn asking_heading(doing: &str) -> String {
    format!("{doing} a repeating event")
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

pub fn day_text(day: jiff::civil::Date) -> String {
    day.strftime("%-d %b").to_string()
}

pub fn days_text(days: i64) -> String {
    if days == 1 {
        "1 day".to_owned()
    } else {
        format!("{days} days")
    }
}

/// `last` is the last day the event covers, not the day after it.
pub fn days_line(first: jiff::civil::Date, last: jiff::civil::Date) -> String {
    let day = |day: jiff::civil::Date| day.strftime("%a %-d %b").to_string();
    if first == last {
        format!("{} \u{b7} All day", day(first))
    } else {
        format!("{} \u{2013} {} \u{b7} All day", day(first), day(last))
    }
}

/// What the when line adds for an event kept in a zone that is not the person's.
pub fn zone_said(start: jiff::Timestamp, zone: &str) -> Option<String> {
    let there = jiff::tz::TimeZone::get(zone).ok()?;
    Some(format!(
        "{} {zone} time",
        crate::times::time(start.to_zoned_datetime(there).time())
    ))
}

pub fn reminders_text(minutes: &[i64]) -> String {
    minutes
        .iter()
        .map(|minutes| super::reminder_words(*minutes))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn read_reminders(typed: &str) -> Result<Vec<i64>, String> {
    let lower = typed.to_lowercase();
    let mut minutes = Vec::new();
    for part in lower.split(',').flat_map(|part| part.split(" and ")) {
        let part = part.trim();
        let amount = ["before", "early", "ahead"]
            .iter()
            .find_map(|word| part.strip_suffix(word))
            .unwrap_or(part)
            .trim();
        match amount {
            "" | "none" | "no" | "never" => {}
            "at the start" | "at start" | "on time" | "0" => minutes.push(0),
            amount => minutes.push(
                postio_search::date::parse_length(amount)
                    .map(|length| length.as_mins())
                    .ok_or_else(|| {
                        format!("Postio cannot read \u{201c}{part}\u{201d} as a reminder")
                    })?,
            ),
        }
    }
    Ok(minutes)
}

fn weekday(word: &str) -> Option<Weekday> {
    let known = [
        ("mon", Weekday::Monday),
        ("tue", Weekday::Tuesday),
        ("wed", Weekday::Wednesday),
        ("thu", Weekday::Thursday),
        ("fri", Weekday::Friday),
        ("sat", Weekday::Saturday),
        ("sun", Weekday::Sunday),
    ];
    let name = word.strip_suffix('s').unwrap_or(word);
    known.into_iter().find_map(|(short, day)| {
        let long = super::weekday_name(&day).to_lowercase();
        (name == short || name == long).then_some(day)
    })
}

/// Reads what [`super::repeat_words`] writes, and the looser things people type for it.
pub fn read_repeat(typed: &str, now: jiff::ZonedDateTime) -> Result<Option<Repeat>, String> {
    let unread = || {
        format!(
            "Postio cannot read \u{201c}{}\u{201d} as a repeat",
            typed.trim()
        )
    };
    let lower = typed.trim().to_lowercase();
    if matches!(lower.as_str(), "" | "never" | "no" | "none" | "once") {
        return Ok(None);
    }
    let (head, until) = match lower.split_once(" until ") {
        Some((head, day)) => (
            head,
            Some(postio_search::date::parse_day(day, now).ok_or_else(unread)?),
        ),
        None => (lower.as_str(), None),
    };
    let mut words: Vec<&str> = head
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !matches!(*word, "" | "and" | "on" | "for"))
        .collect();
    let count = match words.as_slice() {
        [.., count, "times" | "time"] => {
            let count = count.parse::<u32>().map_err(|_| unread())?;
            words.truncate(words.len() - 2);
            Some(count)
        }
        _ => None,
    };
    let every = |frequency, interval, weekdays| Repeat {
        frequency,
        interval,
        weekdays,
        until,
        count: count.filter(|_| until.is_none()),
    };
    let unit = |word: &str| match word.strip_suffix('s').unwrap_or(word) {
        "day" => Some(Frequency::Daily),
        "week" => Some(Frequency::Weekly),
        "month" => Some(Frequency::Monthly),
        "year" => Some(Frequency::Yearly),
        _ => None,
    };
    let working = || super::WEEKDAYS.to_vec();
    Ok(Some(match words.as_slice() {
        ["daily"] => every(Frequency::Daily, 1, Vec::new()),
        ["weekly"] => every(Frequency::Weekly, 1, Vec::new()),
        ["monthly"] => every(Frequency::Monthly, 1, Vec::new()),
        ["yearly" | "annually"] => every(Frequency::Yearly, 1, Vec::new()),
        ["weekdays"] | ["every", "weekday"] => every(Frequency::Weekly, 1, working()),
        ["fortnightly" | "biweekly"] | ["every", "other", "week"] => {
            every(Frequency::Weekly, 2, Vec::new())
        }
        ["every", one] if unit(one).is_some() => {
            every(unit(one).ok_or_else(unread)?, 1, Vec::new())
        }
        ["every", interval, units] if unit(units).is_some() => every(
            unit(units).ok_or_else(unread)?,
            interval
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(unread)?,
            Vec::new(),
        ),
        ["every" | "weekly", days @ ..] | days if !days.is_empty() => {
            let mut days: Vec<Weekday> = days
                .iter()
                .map(|word| weekday(word))
                .collect::<Option<_>>()
                .ok_or_else(unread)?;
            days.sort_by_key(|day| day.to_monday_zero_offset());
            days.dedup();
            every(Frequency::Weekly, 1, days)
        }
        _ => return Err(unread()),
    }))
}

/// The calendar a typed name means: its whole name, or the only one starting that way.
pub fn read_calendar(typed: &str, choices: &[Choice]) -> Result<CalendarId, String> {
    let wanted = typed.trim().to_lowercase();
    let named = |choice: &&Choice| choice.name.to_lowercase() == wanted;
    let starting = |choice: &&Choice| choice.name.to_lowercase().starts_with(&wanted);
    let found = choices.iter().find(named).or_else(|| {
        let mut starting = choices.iter().filter(starting);
        starting.next().filter(|_| starting.next().is_none())
    });
    found
        .filter(|_| !wanted.is_empty())
        .map(|choice| choice.id)
        .ok_or_else(|| {
            let names: Vec<&str> = choices.iter().map(|choice| choice.name.as_str()).collect();
            format!(
                "Postio cannot tell which calendar \u{201c}{}\u{201d} is. Yours: {}",
                typed.trim(),
                names.join(", ")
            )
        })
}

pub fn unread_start(typed: &str) -> String {
    format!("Postio cannot read \u{201c}{typed}\u{201d} as a start")
}

pub fn unread_end(typed: &str) -> String {
    format!("Postio cannot read \u{201c}{typed}\u{201d} as an end after the start")
}

pub const NO_TITLE: &str = "Give the event a title";

pub const NOTE_HEADING: &str = "Private note";

pub const NOTE_SAID: &str = "Only you see this. It is kept in Postio and never sent.";

pub const ONE_KEEPS_ITS_RULE: &str = "One occurrence cannot change how the series repeats: choose the ones after it too, or every one";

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

    fn monday() -> jiff::ZonedDateTime {
        jiff::civil::datetime(2026, 11, 23, 9, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
    }

    fn every(frequency: Frequency, interval: u32, weekdays: &[Weekday]) -> Repeat {
        Repeat {
            frequency,
            interval,
            weekdays: weekdays.to_vec(),
            until: None,
            count: None,
        }
    }

    #[test]
    fn a_repeat_written_out_reads_back_as_itself() {
        use Weekday::{Friday, Monday, Thursday, Tuesday, Wednesday};
        for repeat in [
            every(Frequency::Daily, 1, &[]),
            every(Frequency::Weekly, 1, &[]),
            every(Frequency::Weekly, 2, &[]),
            every(
                Frequency::Weekly,
                1,
                &[Monday, Tuesday, Wednesday, Thursday, Friday],
            ),
            every(Frequency::Weekly, 1, &[Monday, Wednesday]),
            every(Frequency::Weekly, 1, &[Tuesday]),
            Repeat {
                until: Some(jiff::civil::date(2026, 12, 5)),
                ..every(Frequency::Monthly, 1, &[])
            },
            Repeat {
                count: Some(10),
                ..every(Frequency::Yearly, 3, &[])
            },
        ] {
            let written = crate::calendar::repeat_words(&repeat);
            assert_eq!(
                read_repeat(&written, monday()),
                Ok(Some(repeat)),
                "{written}"
            );
        }
    }

    #[test]
    fn a_repeat_is_read_as_people_type_it_and_refused_in_its_own_words() {
        use Weekday::{Thursday, Tuesday};
        for (typed, repeat) in [
            ("", None),
            ("never", None),
            ("weekly", Some(every(Frequency::Weekly, 1, &[]))),
            ("every other week", Some(every(Frequency::Weekly, 2, &[]))),
            (
                "weekdays",
                Some(every(Frequency::Weekly, 1, &crate::calendar::WEEKDAYS)),
            ),
            (
                "thu, tue",
                Some(every(Frequency::Weekly, 1, &[Tuesday, Thursday])),
            ),
            ("every 3 months", Some(every(Frequency::Monthly, 3, &[]))),
            (
                "daily for 5 times",
                Some(Repeat {
                    count: Some(5),
                    ..every(Frequency::Daily, 1, &[])
                }),
            ),
        ] {
            assert_eq!(read_repeat(typed, monday()), Ok(repeat), "{typed}");
        }
        assert_eq!(
            read_repeat("now and then", monday()),
            Err("Postio cannot read \u{201c}now and then\u{201d} as a repeat".to_owned())
        );
    }

    #[test]
    fn reminders_written_out_read_back_and_none_is_none() {
        let written = reminders_text(&[0, 10, 60, 2880]);
        assert_eq!(
            written,
            "At the start, 10 minutes before, 1 hour before, 2 days before"
        );
        assert_eq!(read_reminders(&written), Ok(vec![0, 10, 60, 2880]));
        assert_eq!(read_reminders("10m, 1h and 1 day"), Ok(vec![10, 60, 1440]));
        assert_eq!(read_reminders("none"), Ok(Vec::new()));
        assert_eq!(read_reminders(""), Ok(Vec::new()));
        assert_eq!(
            read_reminders("10m, soon"),
            Err("Postio cannot read \u{201c}soon\u{201d} as a reminder".to_owned())
        );
    }

    #[test]
    fn a_calendar_is_its_whole_name_or_the_only_one_starting_that_way() {
        let choice = |id, name: &str| Choice {
            id: CalendarId::new(id),
            name: name.to_owned(),
            address: None,
        };
        let choices = [choice(1, "Home"), choice(2, "Work"), choice(3, "Workouts")];
        for (typed, id) in [("home", 1), ("Work", 2), ("worko", 3), (" ho ", 1)] {
            assert_eq!(
                read_calendar(typed, &choices),
                Ok(CalendarId::new(id)),
                "{typed}"
            );
        }
        for typed in ["w", "garden", ""] {
            assert_eq!(
                read_calendar(typed, &choices),
                Err(format!(
                    "Postio cannot tell which calendar \u{201c}{typed}\u{201d} is. Yours: Home, Work, Workouts"
                )),
                "{typed}"
            );
        }
    }

    #[test]
    fn whole_days_are_written_as_days_and_a_far_zone_says_its_own_clock() {
        let day = |d| jiff::civil::date(2026, 11, d);
        assert_eq!(day_text(day(24)), "24 Nov");
        assert_eq!(
            (days_text(1), days_text(3)),
            ("1 day".to_owned(), "3 days".to_owned())
        );
        assert_eq!(days_line(day(24), day(24)), "Tue 24 Nov \u{b7} All day");
        assert_eq!(
            days_line(day(24), day(26)),
            "Tue 24 Nov \u{2013} Thu 26 Nov \u{b7} All day"
        );
        let start = jiff::civil::datetime(2026, 11, 24, 14, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp();
        assert_eq!(
            zone_said(start, "Europe/Berlin").as_deref(),
            Some("15:00 Europe/Berlin time")
        );
        assert_eq!(zone_said(start, "Mars/Olympus"), None);
    }

    #[test]
    fn a_server_that_tells_the_guests_is_named_as_the_one_telling() {
        assert_eq!(
            server_tells_sentence(1, true),
            "You organise this event on a calendar whose server tells the guest it is cancelled \
             itself. Postio cannot delete it without telling them."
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

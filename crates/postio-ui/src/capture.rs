//! What a capture (a task or note written to the vault from a message) is made from and says.

use jiff::civil::Weekday;
use postio_model::MessageId;
use postio_model::listing::{MarkerKind, MarkerWhen};

use crate::focus_list::FocusRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub message: MessageId,
    pub sender: String,
    pub subject: String,
    pub when: String,
    pub sentence: Option<String>,
    pub due: Option<jiff::civil::Date>,
}

/// The row under the cursor when it is the message aimed at, else the open message's title. `None`
/// for a digest.
pub fn source(
    message: MessageId,
    cursor: Option<&FocusRow>,
    open_title: &str,
    now: jiff::ZonedDateTime,
) -> Option<Source> {
    let Some(row) = cursor.filter(|row| row.id() == message) else {
        return Some(Source {
            message,
            sender: String::new(),
            subject: open_title.to_owned(),
            when: String::new(),
            sentence: None,
            due: None,
        });
    };
    let summary = &row.as_conversation()?.summary;
    let representative = &summary.representative;
    let marker = summary.marker.as_ref();
    Some(Source {
        message,
        sender: representative
            .from
            .as_ref()
            .map(|from| from.display().to_owned())
            .unwrap_or_default(),
        subject: representative.subject.clone().unwrap_or_default(),
        when: crate::row::timestamp(summary.last_at, now),
        sentence: marker.and_then(|marker| marker.excerpt.clone()),
        due: marker.and_then(|marker| match marker.when {
            Some(MarkerWhen::Due(at)) if marker.kind == MarkerKind::Todo => {
                Some(at.to_zoned_datetime(jiff::tz::TimeZone::system()).date())
            }
            _ => None,
        }),
    })
}

pub const NO_VAULT: &str =
    "Name a vault under [focus.vault] in config.toml to capture tasks and notes";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Task,
    Note,
}

impl Mode {
    pub fn field(self) -> &'static str {
        match self {
            Mode::Task => "Task",
            Mode::Note => "Note",
        }
    }

    pub fn button(self) -> &'static str {
        match self {
            Mode::Task => "Add task",
            Mode::Note => "Add note",
        }
    }

    pub fn preview_title(self) -> &'static str {
        match self {
            Mode::Task => "This exact line will be appended",
            Mode::Note => "This exact entry will be appended",
        }
    }

    pub fn has_due(self) -> bool {
        self == Mode::Task
    }
}

pub const INBOX: &str = "Inbox";

/// The first `weekday` after `today`, never `today` itself.
pub fn next_weekday(today: jiff::civil::Date, weekday: Weekday) -> jiff::civil::Date {
    let ahead = (7 + i64::from(weekday.to_monday_zero_offset())
        - i64::from(today.weekday().to_monday_zero_offset()))
        % 7;
    let ahead = if ahead == 0 { 7 } else { ahead };
    today + jiff::SignedDuration::from_hours(24 * ahead)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub words: String,
    pub day: Option<jiff::civil::Date>,
}

/// Today, the coming Mon/Wed/Fri, the mail's own due day if it is none of those, then "None".
pub fn quick_picks(today: jiff::civil::Date, due: Option<jiff::civil::Date>) -> Vec<Pick> {
    let mut days = vec![today];
    for weekday in [
        jiff::civil::Weekday::Monday,
        jiff::civil::Weekday::Wednesday,
        jiff::civil::Weekday::Friday,
    ] {
        days.push(next_weekday(today, weekday));
    }
    if let Some(due) = due
        && !days.contains(&due)
    {
        days.push(due);
    }
    days.sort();
    let mut picks: Vec<Pick> = days
        .into_iter()
        .map(|day| Pick {
            words: if day == today {
                "Today".to_owned()
            } else {
                day.strftime("%a").to_string()
            },
            day: Some(day),
        })
        .collect();
    picks.push(Pick {
        words: "None".to_owned(),
        day: None,
    });
    picks
}

pub fn due_label(due: Option<jiff::civil::Date>) -> String {
    match due {
        Some(day) => day.strftime("%A, %-d %B %Y").to_string(),
        None => "No due date".to_owned(),
    }
}

pub fn project_title(named_in_subject: Option<&str>) -> String {
    match named_in_subject {
        Some(name) => format!("Project \u{b7} suggested: the subject names {name}"),
        None => "Project".to_owned(),
    }
}

pub fn inbox_note(tasks_note: &str) -> String {
    format!("{tasks_note} (no project)")
}

pub fn project_listed(name: &str, wanted: &str) -> bool {
    name.to_lowercase().contains(&wanted.to_lowercase())
}

pub fn inbox_listed(wanted: &str) -> bool {
    INBOX.to_lowercase().contains(&wanted.to_lowercase())
}

pub fn open_count(open: usize) -> String {
    format!("{open} open")
}

pub fn footnote(mode: Mode, place: &str, due: Option<jiff::civil::Date>) -> String {
    match mode {
        Mode::Task => format!(
            "Plain markdown, Obsidian Tasks format, written on this computer. It goes in {place}{}.",
            due.map(|day| format!(", due {}", day.strftime("%a")))
                .unwrap_or_default()
        ),
        Mode::Note => {
            format!("Plain markdown, written on this computer. It goes in {place}'s note.")
        }
    }
}

pub fn added(mode: Mode, place: &str, due: Option<jiff::civil::Date>) -> String {
    match (mode, due) {
        (Mode::Task, Some(day)) => {
            format!("Task added to {place} \u{b7} due {}", day.strftime("%a"))
        }
        (Mode::Task, None) => format!("Task added to {place}"),
        (Mode::Note, _) => format!("Note added to {place}"),
    }
}

pub fn from_line(source: &Source) -> String {
    format!(
        "From {} \u{b7} {} \u{b7} {}",
        source.sender, source.subject, source.when
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_capture_says_once_written_names_its_place_and_its_day() {
        let friday = jiff::civil::Date::new(2026, 10, 2).expect("a day");
        assert_eq!(
            added(Mode::Task, "Review", Some(friday)),
            "Task added to Review \u{b7} due Fri"
        );
        assert_eq!(added(Mode::Task, INBOX, None), "Task added to Inbox");
        assert_eq!(
            added(Mode::Note, "Review", Some(friday)),
            "Note added to Review"
        );
    }

    #[test]
    fn the_from_line_names_the_sender_the_subject_and_when() {
        let source = Source {
            message: MessageId::new(42),
            sender: "Ada".to_owned(),
            subject: "Quarterly review".to_owned(),
            when: "Mon".to_owned(),
            sentence: None,
            due: None,
        };
        assert_eq!(
            from_line(&source),
            "From Ada \u{b7} Quarterly review \u{b7} Mon"
        );
    }

    fn day(y: i32, m: u32, d: u32) -> jiff::civil::Date {
        jiff::civil::Date::new(y as i16, m as i8, d as i8).expect("a day")
    }

    #[test]
    fn the_quick_picks_name_the_coming_weekday_never_today() {
        assert_eq!(
            next_weekday(day(2026, 9, 26), jiff::civil::Weekday::Wednesday),
            day(2026, 9, 30)
        );
        assert_eq!(
            next_weekday(day(2026, 9, 26), jiff::civil::Weekday::Saturday),
            day(2026, 10, 3),
            "a week on, not today"
        );
    }

    #[test]
    fn the_mails_own_day_joins_the_picks_in_order_and_none_comes_last() {
        let saturday = day(2026, 9, 26);
        let words = |due| {
            quick_picks(saturday, due)
                .into_iter()
                .map(|pick| pick.words)
                .collect::<Vec<_>>()
        };
        assert_eq!(words(None), ["Today", "Mon", "Wed", "Fri", "None"]);
        assert_eq!(
            words(Some(day(2026, 9, 29))),
            ["Today", "Mon", "Tue", "Wed", "Fri", "None"]
        );
        assert_eq!(
            words(Some(day(2026, 9, 28))),
            ["Today", "Mon", "Wed", "Fri", "None"]
        );
    }

    #[test]
    fn the_sheets_words() {
        assert_eq!(due_label(None), "No due date");
        assert_eq!(due_label(Some(day(2026, 10, 2))), "Friday, 2 October 2026");
        assert_eq!(project_title(None), "Project");
        assert!(project_title(Some("Garden")).ends_with("the subject names Garden"));
        assert_eq!(open_count(3), "3 open");
        assert!(project_listed("Garden", "GAR"));
        assert!(inbox_listed("in"));
        assert!(!inbox_listed("zzz"));
        assert_eq!(
            footnote(Mode::Task, "Garden", Some(day(2026, 10, 2))),
            "Plain markdown, Obsidian Tasks format, written on this computer. It goes in Garden, due Fri."
        );
        assert_eq!(Mode::Note.button(), "Add note");
        assert!(!Mode::Note.has_due());
    }
}

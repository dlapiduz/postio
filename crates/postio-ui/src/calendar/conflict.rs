use jiff::tz::TimeZone;
use postio_core::{CommandId, Keymap};
use postio_model::calendar::{ConflictField, ConflictSide, EventConflict, FieldValue};

use crate::hints::Hint;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictTableRow {
    pub label: String,
    pub mine: String,
    pub theirs: String,
    pub differs: bool,
    pub chosen: Option<ConflictSide>,
    pub here: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictTable {
    pub title: String,
    pub line: String,
    pub mine_heading: String,
    pub theirs_heading: String,
    pub rows: Vec<ConflictTableRow>,
    pub foot: String,
    pub buttons: Vec<(CommandId, Hint)>,
    pub keys: Vec<Hint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choosing {
    sides: Vec<ConflictSide>,
    at: usize,
}

fn differs(conflict: &EventConflict) -> Vec<usize> {
    conflict
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.mine != row.theirs)
        .map(|(at, _)| at)
        .collect()
}

impl Choosing {
    pub fn new(conflict: &EventConflict) -> Self {
        Choosing {
            sides: conflict.rows.iter().map(|row| row.merged).collect(),
            at: differs(conflict).first().copied().unwrap_or(0),
        }
    }

    pub fn step(&mut self, conflict: &EventConflict, forward: bool) {
        let rows = differs(conflict);
        let next = if forward {
            rows.iter().find(|at| **at > self.at)
        } else {
            rows.iter().rev().find(|at| **at < self.at)
        };
        if let Some(next) = next {
            self.at = *next;
        }
    }

    pub fn choose(&mut self, conflict: &EventConflict, side: ConflictSide) {
        if differs(conflict).contains(&self.at)
            && let Some(chosen) = self.sides.get_mut(self.at)
        {
            *chosen = side;
        }
    }

    pub fn pick(&mut self, conflict: &EventConflict, row: usize, side: ConflictSide) {
        if differs(conflict).contains(&row) {
            self.at = row;
            self.choose(conflict, side);
        }
    }

    pub fn mix(&self, conflict: &EventConflict) -> Vec<(ConflictField, ConflictSide)> {
        differs(conflict)
            .into_iter()
            .filter_map(|at| Some((conflict.rows.get(at)?.field.clone(), *self.sides.get(at)?)))
            .collect()
    }
}

fn label(field: &ConflictField) -> String {
    match field {
        ConflictField::Title => "Title".to_owned(),
        ConflictField::Time => "Time".to_owned(),
        ConflictField::Repeats => "Repeats".to_owned(),
        ConflictField::Where => "Where".to_owned(),
        ConflictField::Notes => "Notes".to_owned(),
        ConflictField::Reminder => "Reminder".to_owned(),
        ConflictField::Guests => "Guests".to_owned(),
        ConflictField::Other(name) => {
            let lower = name.to_lowercase();
            let mut letters = lower.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        }
    }
}

fn words(value: &FieldValue, zone: &TimeZone) -> String {
    match value {
        FieldValue::Text(text) if text.is_empty() => "None".to_owned(),
        FieldValue::Text(text) => text.clone(),
        FieldValue::People(people) if people.is_empty() => "None".to_owned(),
        FieldValue::People(people) => people.join(", "),
        FieldValue::MinutesBefore(minutes) if minutes.is_empty() => "None".to_owned(),
        FieldValue::MinutesBefore(minutes) => minutes
            .iter()
            .map(|minutes| super::reminder_words(*minutes))
            .collect::<Vec<_>>()
            .join(", "),
        FieldValue::Time {
            start,
            end,
            all_day,
        } => {
            let (start, end) = (
                start.to_zoned_datetime(zone.clone()),
                end.to_zoned_datetime(zone.clone()),
            );
            if *all_day {
                return format!("{}, all day", start.strftime("%a %-d %b"));
            }
            if start.date() == end.date() {
                format!(
                    "{}, {}",
                    start.strftime("%a %-d %b"),
                    crate::times::span(start.time(), end.time())
                )
            } else {
                format!(
                    "{} \u{2013} {}",
                    crate::times::day_time(start.datetime()),
                    crate::times::day_time(end.datetime())
                )
            }
        }
    }
}

pub fn table(
    conflict: &EventConflict,
    choosing: &Choosing,
    keymap: &Keymap,
    zone: &TimeZone,
) -> ConflictTable {
    let choosable = differs(conflict);
    let rows = conflict
        .rows
        .iter()
        .enumerate()
        .map(|(at, row)| {
            let differs = choosable.contains(&at);
            ConflictTableRow {
                label: label(&row.field),
                mine: words(&row.mine, zone),
                theirs: words(&row.theirs, zone),
                differs,
                chosen: differs.then(|| choosing.sides.get(at).copied()).flatten(),
                here: differs && choosing.at == at,
            }
        })
        .collect();
    let server = if conflict.server.is_empty() {
        "The server"
    } else {
        conflict.server.as_str()
    };
    let theirs_heading = match conflict.changed_at {
        Some(at) => format!(
            "{server}, changed on another device {}",
            crate::times::day_time(at.to_zoned_datetime(zone.clone()).datetime())
        ),
        None => format!("{server}, changed on another device"),
    };
    let buttons = [
        (CommandId::KeepMine, "Keep mine"),
        (CommandId::KeepTheirs, "Keep theirs"),
        (CommandId::SaveMix, "Save the mix"),
        (CommandId::Back, "Decide later"),
    ]
    .into_iter()
    .filter_map(|(command, label)| Some((command, crate::hints::hint(keymap, command, label)?)))
    .collect();
    ConflictTable {
        title: format!("{} changed in two places", conflict.title),
        line: format!(
            "You changed it here, and it was changed on {server} too. Pick a side for each \
             field that differs."
        ),
        mine_heading: "On this computer".to_owned(),
        theirs_heading,
        rows,
        foot: "Fields not shown in bold are the same on both sides.".to_owned(),
        buttons,
        keys: [
            crate::hints::pair(
                keymap,
                CommandId::ConflictNextField,
                CommandId::ConflictPreviousField,
                "field",
            ),
            crate::hints::pair(
                keymap,
                CommandId::ConflictChooseMine,
                CommandId::ConflictChooseTheirs,
                "side",
            ),
            crate::hints::hint(keymap, CommandId::SaveMix, "save the mix"),
            crate::hints::hint(keymap, CommandId::Back, "decide later"),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

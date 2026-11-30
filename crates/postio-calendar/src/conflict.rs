use chrono::{DateTime, Utc};
use postio_model::calendar::{ConflictField, ConflictRow, ConflictSide, FieldValue};

use crate::edit::{Merged, merge};
use crate::{CalendarError, Event, Trigger, expand, parse_object};

struct Face {
    event: Event,
    time: FieldValue,
    others: Vec<(String, String)>,
}

fn face(ics: &[u8]) -> Result<Face, CalendarError> {
    let event = parse_object(ics)?
        .into_iter()
        .find(|event| event.recurrence_id.is_none())
        .ok_or(CalendarError::NotACalendar)?;
    let first = expand(ics, earliest()..latest())?.into_iter().next();
    let time = match first {
        Some(first) => FieldValue::Time {
            start: postio_model::chrono_bridge::to_timestamp(first.start),
            end: postio_model::chrono_bridge::to_timestamp(first.end),
            all_day: first.all_day,
        },
        None => FieldValue::Text(String::new()),
    };
    let others = String::from_utf8_lossy(ics)
        .replace("\r\n ", "")
        .replace("\n ", "")
        .lines()
        .filter_map(|line| {
            let (head, value) = line.split_once(':')?;
            let name = head.split(';').next()?.to_ascii_uppercase();
            Some((name, value.trim_end().to_owned()))
        })
        .collect();
    Ok(Face {
        event,
        time,
        others,
    })
}

fn earliest() -> DateTime<Utc> {
    DateTime::<Utc>::from_timestamp(0, 0).unwrap_or_default()
}

fn latest() -> DateTime<Utc> {
    DateTime::<Utc>::from_timestamp(7_258_118_400, 0).unwrap_or_default()
}

fn value(face: &Face, field: &ConflictField) -> FieldValue {
    let event = &face.event;
    match field {
        ConflictField::Title => FieldValue::Text(event.title.clone()),
        ConflictField::Time => face.time.clone(),
        ConflictField::Where => FieldValue::Text(event.location.clone()),
        ConflictField::Notes => FieldValue::Text(event.notes.clone()),
        ConflictField::Reminder => FieldValue::MinutesBefore(
            event
                .alarms
                .iter()
                .filter_map(|alarm| match alarm.trigger {
                    Trigger::SecondsBeforeStart(seconds) => Some(seconds / 60),
                    _ => None,
                })
                .collect(),
        ),
        ConflictField::Guests => FieldValue::People(
            event
                .attendees
                .iter()
                .map(|attendee| attendee.address.to_string())
                .collect(),
        ),
        ConflictField::Repeats => named(face, &["RRULE", "RDATE", "EXDATE", "EXRULE"]),
        ConflictField::Other(name) => named(face, &[name.as_str()]),
    }
}

fn named(face: &Face, names: &[&str]) -> FieldValue {
    let values: Vec<&str> = face
        .others
        .iter()
        .filter(|(name, _)| names.contains(&name.as_str()))
        .map(|(_, value)| value.as_str())
        .collect();
    FieldValue::Text(values.join(", "))
}

const SHOWN: [ConflictField; 5] = [
    ConflictField::Time,
    ConflictField::Where,
    ConflictField::Notes,
    ConflictField::Reminder,
    ConflictField::Guests,
];

pub fn conflict_rows(
    base: &[u8],
    ours: &[u8],
    theirs: &[u8],
) -> Result<Vec<ConflictRow>, CalendarError> {
    let collided = match merge(base, ours, theirs)? {
        Merged::Collided(fields) => fields,
        Merged::Clean(_) => Vec::new(),
    };
    let (base, mine, other) = (face(base)?, face(ours)?, face(theirs)?);
    let mut fields = vec![ConflictField::Title];
    fields.extend(SHOWN.iter().cloned());
    fields.insert(2, ConflictField::Repeats);
    for field in &collided {
        if !fields.contains(field) {
            fields.push(field.clone());
        }
    }
    Ok(fields
        .into_iter()
        .filter_map(|field| {
            let (was, mine, theirs) = (
                value(&base, &field),
                value(&mine, &field),
                value(&other, &field),
            );
            let both_changed = collided.contains(&field);
            if mine == theirs && !SHOWN.contains(&field) {
                return None;
            }
            let merged = if !both_changed && mine == was && mine != theirs {
                ConflictSide::Theirs
            } else {
                ConflictSide::Mine
            };
            Some(ConflictRow {
                field,
                mine,
                theirs,
                both_changed,
                merged,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\n\
        UID:lunch@example.com\r\nDTSTAMP:20260901T120000Z\r\nDTSTART:20261001T123000Z\r\n\
        DTEND:20261001T133000Z\r\nSUMMARY:Lunch with Ana\r\nLOCATION:Harbor Café\r\n\
        SEQUENCE:0\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn changed(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut text = BASE.to_owned();
        for (from, to) in pairs {
            assert!(text.contains(from), "the base has {from:?}");
            text = text.replacen(from, to, 1);
        }
        text.into_bytes()
    }

    #[test]
    fn the_table_rings_the_side_that_changed_each_field_and_mine_where_both_did() {
        let ours = changed(&[("DTSTART:20261001T123000Z", "DTSTART:20261001T110000Z")]);
        let theirs = changed(&[
            ("DTSTART:20261001T123000Z", "DTSTART:20261001T130000Z"),
            (
                "LOCATION:Harbor Café\r\n",
                "LOCATION:Harbor Café\r\nDESCRIPTION:A table by the window\r\n",
            ),
        ]);

        let rows = conflict_rows(BASE.as_bytes(), &ours, &theirs).expect("read");

        let shape: Vec<(ConflictField, bool, ConflictSide)> = rows
            .iter()
            .map(|row| (row.field.clone(), row.both_changed, row.merged))
            .collect();
        assert_eq!(
            shape,
            [
                (ConflictField::Time, true, ConflictSide::Mine),
                (ConflictField::Where, false, ConflictSide::Mine),
                (ConflictField::Notes, false, ConflictSide::Theirs),
                (ConflictField::Reminder, false, ConflictSide::Mine),
                (ConflictField::Guests, false, ConflictSide::Mine),
            ],
            "the title is the same on both sides, so it has no row"
        );
        assert_eq!(
            rows[2].theirs,
            FieldValue::Text("A table by the window".to_owned())
        );
    }
}

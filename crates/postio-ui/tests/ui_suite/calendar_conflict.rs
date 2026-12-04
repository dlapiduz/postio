use jiff::tz::TimeZone;
use postio_config::paths::Platform;
use postio_model::calendar::{ConflictField, ConflictRow, ConflictSide, EventConflict, FieldValue};
use postio_model::ids::EventId;
use postio_ui::calendar::conflict::{Choosing, table};

fn at(text: &str) -> jiff::Timestamp {
    text.parse().expect("a timestamp")
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.to_owned())
}

fn row(
    field: ConflictField,
    mine: FieldValue,
    theirs: FieldValue,
    both_changed: bool,
    merged: ConflictSide,
) -> ConflictRow {
    ConflictRow {
        field,
        mine,
        theirs,
        both_changed,
        merged,
    }
}

fn lunch() -> EventConflict {
    let time = |start: &str, end: &str| FieldValue::Time {
        start: at(start),
        end: at(end),
        all_day: false,
    };
    EventConflict {
        event: EventId::new(7),
        title: "Lunch with Ana".to_owned(),
        server: "iCloud".to_owned(),
        changed_at: Some(at("2026-09-28T10:41:00Z")),
        rows: vec![
            row(
                ConflictField::Time,
                time("2026-10-01T12:30:00Z", "2026-10-01T13:30:00Z"),
                time("2026-10-01T13:00:00Z", "2026-10-01T14:00:00Z"),
                true,
                ConflictSide::Mine,
            ),
            row(
                ConflictField::Where,
                text("Harbor Café"),
                text("Harbor Café"),
                false,
                ConflictSide::Mine,
            ),
            row(
                ConflictField::Notes,
                text(""),
                text("Ana: I booked a table by the window"),
                false,
                ConflictSide::Theirs,
            ),
            row(
                ConflictField::Reminder,
                FieldValue::MinutesBefore(vec![15]),
                FieldValue::MinutesBefore(vec![30]),
                true,
                ConflictSide::Mine,
            ),
            row(
                ConflictField::Guests,
                FieldValue::People(vec!["ana@example.com".to_owned()]),
                FieldValue::People(vec!["ana@example.com".to_owned()]),
                false,
                ConflictSide::Mine,
            ),
        ],
    }
}

fn keymap() -> postio_core::Keymap {
    postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )
}

type Said = (String, String, String, bool, Option<ConflictSide>, bool);

fn said(choosing: &Choosing) -> Vec<Said> {
    table(&lunch(), choosing, &keymap(), &TimeZone::UTC)
        .rows
        .into_iter()
        .map(|row| {
            (
                row.label,
                row.mine,
                row.theirs,
                row.differs,
                row.chosen,
                row.here,
            )
        })
        .collect()
}

#[test]
fn the_table_says_each_field_both_sides_and_rings_what_each_one_keeps() {
    let drawn = table(
        &lunch(),
        &Choosing::new(&lunch()),
        &keymap(),
        &TimeZone::UTC,
    );

    assert_eq!(drawn.title, "Lunch with Ana changed in two places");
    assert_eq!(drawn.mine_heading, "On this computer");
    assert_eq!(
        drawn.theirs_heading,
        "iCloud, changed on another device Mon 28 Sep, 10:41"
    );
    let words = |side: Option<ConflictSide>| side.map(|_| ());
    let rows: Vec<(String, String, String, bool, Option<()>)> = said(&Choosing::new(&lunch()))
        .into_iter()
        .map(|(label, mine, theirs, differs, chosen, _)| {
            (label, mine, theirs, differs, words(chosen))
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "Time".to_owned(),
                "Thu 1 Oct, 12:30\u{2013}13:30".to_owned(),
                "Thu 1 Oct, 13:00\u{2013}14:00".to_owned(),
                true,
                Some(())
            ),
            (
                "Where".to_owned(),
                "Harbor Café".to_owned(),
                "Harbor Café".to_owned(),
                false,
                None
            ),
            (
                "Notes".to_owned(),
                "None".to_owned(),
                "Ana: I booked a table by the window".to_owned(),
                true,
                Some(())
            ),
            (
                "Reminder".to_owned(),
                "15 minutes before".to_owned(),
                "30 minutes before".to_owned(),
                true,
                Some(())
            ),
            (
                "Guests".to_owned(),
                "ana@example.com".to_owned(),
                "ana@example.com".to_owned(),
                false,
                None
            ),
        ]
    );
    let chosen: Vec<Option<ConflictSide>> = said(&Choosing::new(&lunch()))
        .into_iter()
        .map(|row| row.4)
        .collect();
    assert_eq!(
        chosen,
        [
            Some(ConflictSide::Mine),
            None,
            Some(ConflictSide::Theirs),
            Some(ConflictSide::Mine),
            None
        ],
        "each side that changed a field alone keeps it; mine where both did"
    );
    let keys: Vec<(String, String)> = drawn
        .buttons
        .iter()
        .map(|(_, hint)| (hint.label.clone(), hint.key.clone()))
        .collect();
    assert_eq!(
        keys,
        [
            ("Keep mine".to_owned(), "1".to_owned()),
            ("Keep theirs".to_owned(), "2".to_owned()),
            ("Save the mix".to_owned(), "Return".to_owned()),
            ("Decide later".to_owned(), "Escape".to_owned()),
        ]
    );
}

#[test]
fn the_cursor_walks_only_the_fields_that_differ_and_a_side_is_chosen_per_field() {
    let conflict = lunch();
    let mut choosing = Choosing::new(&conflict);
    let here = |choosing: &Choosing| {
        said(choosing)
            .into_iter()
            .position(|row| row.5)
            .expect("a ringed row")
    };
    assert_eq!(here(&choosing), 0);

    choosing.step(&conflict, true);
    assert_eq!(here(&choosing), 2, "Where is the same on both sides");
    choosing.choose(&conflict, ConflictSide::Mine);
    choosing.step(&conflict, true);
    choosing.choose(&conflict, ConflictSide::Theirs);
    choosing.step(&conflict, true);
    assert_eq!(here(&choosing), 3, "the last field stays put");
    choosing.step(&conflict, false);
    choosing.step(&conflict, false);
    choosing.step(&conflict, false);
    assert_eq!(here(&choosing), 0);

    assert_eq!(
        choosing.mix(&conflict),
        [
            (ConflictField::Time, ConflictSide::Mine),
            (ConflictField::Notes, ConflictSide::Mine),
            (ConflictField::Reminder, ConflictSide::Theirs),
        ]
    );
}

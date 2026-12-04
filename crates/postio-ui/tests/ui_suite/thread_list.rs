use postio_ui::thread_list::*;

fn at(anchor: u32, children: u32) -> Splice {
    Splice { anchor, children }
}

fn round_trips(splice: Splice, rows: u32) {
    let mut expected = Vec::new();
    for row in 0..rows {
        expected.push(Slot::Row(row));
        if row == splice.anchor {
            expected.extend((0..splice.children).map(|index| Slot::Child { row, index }));
        }
    }
    assert_eq!(splice.len(rows) as usize, expected.len());
    for (position, slot) in expected.into_iter().enumerate() {
        assert_eq!(splice.slot(position as u32), slot, "slot at {position}");
        assert_eq!(splice.display(slot), position as u32, "display of {slot:?}");
    }
}

#[test]
fn an_anchor_at_the_top_pushes_every_other_row_down() {
    round_trips(at(0, 3), 5);
    assert_eq!(at(0, 3).slot(1), Slot::Child { row: 0, index: 0 });
    assert_eq!(at(0, 3).slot(4), Slot::Row(1));
}

#[test]
fn an_anchor_in_the_middle_leaves_the_rows_above_it_alone() {
    round_trips(at(2, 4), 6);
    assert_eq!(at(2, 4).slot(2), Slot::Row(2));
    assert_eq!(at(2, 4).slot(7), Slot::Row(3));
}

#[test]
fn an_anchor_at_the_end_ends_in_its_children() {
    round_trips(at(4, 2), 5);
    assert_eq!(at(4, 2).slot(6), Slot::Child { row: 4, index: 1 });
}

#[test]
fn no_children_is_no_splice() {
    round_trips(at(1, 0), 4);
    assert_eq!(at(1, 0).len(4), 4);
}

#[test]
fn an_anchor_beyond_the_landed_rows_adds_nothing_yet() {
    let splice = at(9, 3);
    assert_eq!(splice.len(5), 5);
    for position in 0..5 {
        assert_eq!(splice.slot(position), Slot::Row(position));
        assert_eq!(splice.display(Slot::Row(position)), position);
    }
    assert_eq!(splice.len(10), 13);
}

#[test]
fn no_splice_is_the_identity() {
    assert_eq!(slot(None, 3), Slot::Row(3));
    assert_eq!(display(None, Slot::Row(3)), 3);
    assert_eq!(len(None, 8), 8);
    assert_eq!(len(Some(at(1, 2)), 8), 10);
    assert_eq!(slot(Some(at(1, 2)), 2), Slot::Child { row: 1, index: 0 });
    assert_eq!(display(Some(at(1, 2)), Slot::Row(5)), 7);
}

mod child_tests {
    use postio_core::{CommandId, Keymap};
    use postio_model::thread_view::{Line, ThreadDraft, ThreadMember, ThreadView};
    use postio_model::{DraftId, EmailAddress, MessageId, ThreadId};

    use postio_ui::thread_list::*;

    fn member(id: i64, from: &str, line: Line) -> ThreadMember {
        ThreadMember {
            id: MessageId::new(id),
            from: Some(EmailAddress::new(
                Some(from),
                format!("{}@example.com", from.to_lowercase().replace(' ', ".")),
            )),
            own: false,
            at: jiff::civil::datetime(2026, 9, 21, 9, 14, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
            seen: true,
            has_attachments: false,
            line,
            answers: None,
            marker: false,
        }
    }

    fn view(members: Vec<ThreadMember>) -> ThreadView {
        ThreadView {
            thread: ThreadId::new(1),
            subject: None,
            members,
            draft: Some(ThreadDraft {
                id: DraftId::new(4),
                first_words: "Thanks, I will send".into(),
                updated_at: jiff::civil::datetime(2026, 9, 21, 11, 0, 0, 0)
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .unwrap()
                    .timestamp(),
            }),
            muted: None,
            labels: Vec::new(),
        }
    }

    fn now() -> jiff::ZonedDateTime {
        jiff::civil::datetime(2026, 9, 21, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .unwrap()
    }

    fn child(view: &ThreadView, index: usize) -> ChildRowView {
        ChildRowView::member(view, index, &[], Keymap::defaults(), now()).unwrap()
    }

    #[test]
    fn a_child_says_who_what_and_when() {
        let mut ben = member(2, "Ben Ortiz", Line::Own("Looks good".into()));
        ben.seen = false;
        ben.has_attachments = true;
        ben.answers = Some(0);
        let v = view(vec![member(1, "Ana Ruiz", Line::Own("Plan".into())), ben]);
        let row = child(&v, 1);
        assert_eq!(row.initials, "BO");
        assert_eq!(row.sender, "Ben Ortiz");
        assert!(row.bold);
        assert_eq!(row.tag.as_deref(), Some("\u{21b3} to Ana"));
        assert_eq!(row.line, "Looks good");
        assert!(!row.placeholder);
        assert!(row.attachment);
        assert!(!row.draft);
        assert_eq!(row.time, postio_ui::row::timestamp(v.members[1].at, now()));
        assert!(!child(&v, 0).bold, "read is not bold");
        assert_eq!(child(&v, 0).tag, None);
    }

    #[test]
    fn a_quoted_only_child_says_so_quietly() {
        let v = view(vec![member(1, "Ana Ruiz", Line::Quoted)]);
        let row = child(&v, 0);
        assert_eq!(row.line, "Quoted reply only");
        assert!(row.placeholder);
    }

    #[test]
    fn an_unfetched_child_shows_its_preview_and_an_empty_one_a_placeholder() {
        let v = view(vec![
            member(1, "Ana Ruiz", Line::Preview("Short preview".into())),
            member(2, "Ben Ortiz", Line::Preview(String::new())),
        ]);
        assert_eq!(child(&v, 0).line, "Short preview");
        assert!(!child(&v, 0).placeholder);
        assert_eq!(child(&v, 1).line, NO_PREVIEW);
        assert!(child(&v, 1).placeholder);
    }

    #[test]
    fn the_accounts_own_message_is_you() {
        let mut mine = member(1, "Test User", Line::Own("Sent".into()));
        mine.own = true;
        assert_eq!(child(&view(vec![mine]), 0).sender, "You");
    }

    #[test]
    fn the_draft_child_is_italic_unsent_and_has_no_hint() {
        let v = view(vec![member(1, "Ana Ruiz", Line::Own("Plan".into()))]);
        let row = ChildRowView::draft(&v, now()).unwrap();
        assert_eq!(row.sender, "Draft \u{b7} you");
        assert_eq!(row.line, "Thanks, I will send");
        assert_eq!(row.tag.as_deref(), Some("not sent"));
        assert!(row.draft);
        assert_eq!(row.focused_hint, None);
        let mut none = v;
        none.draft = None;
        assert_eq!(ChildRowView::draft(&none, now()), None);
    }

    #[test]
    fn the_focused_hint_is_the_keymap_s_reply_and_forward() {
        let v = view(vec![member(1, "Ana Ruiz", Line::Own("Plan".into()))]);
        let hint = child(&v, 0).focused_hint.unwrap();
        assert_eq!(hint.keys, ["r", "f"]);
        assert_eq!(hint.label, "this one");

        let mut overrides = postio_config::KeyBindings::default();
        overrides.set(CommandId::Reply.as_str().to_owned(), "w");
        let rebound = Keymap::resolve(&overrides);
        assert_eq!(
            focused_hint(&rebound).keys,
            ["w", "f"],
            "a rebind reaches it"
        );
    }
}

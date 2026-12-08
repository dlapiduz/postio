use postio_model::MessageId;
use postio_model::summary::{SummaryReference, ThreadKind, ThreadStatement, ThreadSynopsis};
use postio_ui::thread_summary as words;

fn statement(kind: ThreadKind, text: &str, number: u32) -> ThreadStatement {
    ThreadStatement {
        kind,
        text: text.to_owned(),
        reference: SummaryReference {
            number,
            message: MessageId::new(i64::from(number) + 20),
            excerpt: format!("passage {number}"),
        },
    }
}

fn synopsis(statements: Vec<ThreadStatement>, used: u32, messages: u32) -> ThreadSynopsis {
    ThreadSynopsis {
        statements,
        newest: MessageId::new(23),
        used,
        messages,
    }
}

#[test]
fn statements_read_under_their_headings_in_a_fixed_order_and_empty_headings_are_left_out() {
    let found = synopsis(
        vec![
            statement(ThreadKind::Context, "The venue is free.", 1),
            statement(ThreadKind::AskedOfYou, "Confirm the caterer.", 3),
            statement(ThreadKind::Decided, "The launch moves to May.", 2),
            statement(ThreadKind::Decided, "Budget goes to Ada.", 2),
        ],
        3,
        3,
    );
    let sections = words::sections(&found);
    let seen: Vec<(&str, Vec<&str>)> = sections
        .iter()
        .map(|section| {
            (
                section.heading,
                section
                    .lines
                    .iter()
                    .map(|line| line.text.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (
                "Decided",
                vec!["The launch moves to May.", "Budget goes to Ada."]
            ),
            ("Asked of you", vec!["Confirm the caterer."]),
            ("Context", vec!["The venue is free."]),
        ]
    );
}

#[test]
fn a_line_s_index_is_its_place_on_screen_and_names_the_statement_it_came_from() {
    let found = synopsis(
        vec![
            statement(ThreadKind::Context, "Later on screen.", 1),
            statement(ThreadKind::Decided, "First on screen.", 2),
        ],
        2,
        2,
    );
    let sections = words::sections(&found);
    let lines: Vec<_> = sections.iter().flat_map(|section| &section.lines).collect();
    assert_eq!(lines[0].index, 0);
    assert_eq!(lines[0].number, 2);
    assert_eq!(lines[1].index, 1);
    let ordered = words::ordered(&found);
    assert_eq!(ordered[0].text, "First on screen.");
    assert_eq!(ordered[1].text, "Later on screen.");
}

#[test]
fn the_footer_names_the_model_where_it_ran_and_how_much_of_the_thread_it_read() {
    let found = synopsis(vec![statement(ThreadKind::Open, "Budget.", 1)], 18, 40);
    assert_eq!(
        words::footer("a-small-model", &found),
        "Written by a-small-model on this computer \u{b7} From the last 18 of 40 messages"
    );
    let all = synopsis(vec![statement(ThreadKind::Open, "Budget.", 1)], 3, 3);
    assert_eq!(
        words::footer("Apple Intelligence", &all),
        "Written by Apple Intelligence on this computer \u{b7} All 3 messages"
    );
}

#[test]
fn a_model_that_is_down_is_named_by_where_it_was_asked() {
    assert_eq!(
        words::not_answering("127.0.0.1:11434"),
        "Your model at 127.0.0.1:11434 isn't answering"
    );
    assert_eq!(
        words::not_answering("this Mac"),
        "Your model on this Mac isn't answering"
    );
}

#[test]
fn a_passage_is_quoted_with_who_wrote_it_and_when() {
    assert_eq!(
        words::reference_line(2, Some("Ada Lovelace"), Some("Dec 1")),
        "[2] Ada Lovelace \u{b7} Dec 1"
    );
    assert_eq!(words::reference_line(1, None, None), "[1]");
}

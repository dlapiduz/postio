use postio_ffi::{
    CellAlignmentFfi, CodeBlockFfi, ConformanceStepFfi as Step, EditorCellFfi, EditorChangeFfi,
    EditorDoc, EditorRunKindFfi, FormatRowFfi, composer_conformance_cases,
    composer_conformance_written,
};

#[derive(Default)]
struct Storage(Vec<u16>);

impl Storage {
    fn take(&mut self, change: &EditorChangeFfi) {
        for patch in &change.patches {
            let range = patch.start_utf16 as usize..patch.end_utf16 as usize;
            self.0.splice(range, patch.insert.encode_utf16());
        }
    }

    fn string(&self) -> String {
        String::from_utf16(&self.0).expect("whole surrogate pairs")
    }
}

fn selector(key: &str) -> &'static str {
    match key {
        "Return" => "insertNewline:",
        "BackSpace" => "deleteBackward:",
        "Delete" => "deleteForward:",
        "Tab" => "insertTab:",
        "shift+Tab" => "insertBacktab:",
        other => panic!("{other}: no selector"),
    }
}

#[test]
fn every_script_in_the_conformance_table_leaves_its_draft_across_the_boundary() {
    let cases = composer_conformance_cases();
    assert!(!cases.is_empty());
    let mut failures = Vec::new();
    for case in &cases {
        let doc = EditorDoc::new();
        let mut storage = Storage::default();
        storage.take(&doc.load(case.start.clone()));
        let end = storage.0.len() as u32;
        storage.take(&doc.select(end, end));
        for step in &case.steps {
            let change = match step {
                Step::Text(text) => Some(doc.typed(text.clone())),
                Step::Key(key) => doc.perform(selector(key).to_owned()),
                Step::Command(id) => doc.command(id.clone()),
                Step::Mark(text) => {
                    doc.set_marked(Some(text.clone()));
                    None
                }
                Step::Commit(text) => Some(doc.commit_marked(text.clone())),
            };
            if let Some(change) = change {
                storage.take(&change);
            }
        }
        let made = composer_conformance_written(doc.html());
        if made != case.expect {
            failures.push(format!(
                "{}: made {made}, wanted {}",
                case.name, case.expect
            ));
        }
        if storage.string() != doc.text() {
            failures.push(format!(
                "{}: the storage drifted from the projection",
                case.name
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn offsets_are_utf16_and_a_break_is_appkits_line_separator() {
    let doc = EditorDoc::new();
    let mut storage = Storage::default();
    storage.take(&doc.load("<p>🎉</p>".into()));
    storage.take(&doc.select(2, 2));
    storage.take(&doc.typed("a".into()));
    let change = doc.command("line_break".into()).expect("an edit");
    storage.take(&change);
    assert_eq!(storage.string(), "🎉a\u{2028}");
    assert_eq!((change.anchor_utf16, change.head_utf16), (4, 4));
    storage.take(&doc.perform("deleteBackward:".into()).expect("an edit"));
    storage.take(&doc.perform("deleteBackward:".into()).expect("an edit"));
    storage.take(&doc.perform("deleteBackward:".into()).expect("an edit"));
    assert_eq!(storage.string(), "");
}

#[test]
fn a_selector_that_is_not_an_edit_is_left_to_the_view() {
    let doc = EditorDoc::new();
    doc.load("<p>plain</p>".into());
    assert!(doc.perform("moveUp:".into()).is_none());
    assert!(
        doc.perform("insertTab:".into()).is_none(),
        "Tab outside a list moves the keyboard on"
    );
    assert!(doc.command("archive".into()).is_none());
    assert!(doc.set_link("javascript:alert(1)".into()).is_none());
}

#[test]
fn a_change_says_how_to_draw_what_it_touched() {
    let doc = EditorDoc::new();
    let opened = doc.load("<h2>Plan</h2><ul><li><p><b>one</b></p></li></ul>".into());
    assert_eq!(opened.restyle_start_utf16, 0);
    assert_eq!(
        opened.restyle_end_utf16,
        doc.text().encode_utf16().count() as u32
    );
    assert_eq!(opened.lines[0].heading, 2);
    assert!(opened.lines.iter().any(|line| line.list_depth == 1));
    assert!(
        opened
            .runs
            .iter()
            .any(|run| matches!(run.kind, EditorRunKindFfi::Prefix))
    );
    assert!(
        opened
            .runs
            .iter()
            .any(|run| matches!(run.kind, EditorRunKindFfi::Text { strong: true, .. }))
    );
    let typed = doc.typed("x".into());
    assert!(
        typed.restyle_end_utf16 - typed.restyle_start_utf16 < opened.restyle_end_utf16,
        "a keystroke restyles its own block, not the draft"
    );
}

#[test]
fn pasted_markdown_crosses_as_its_constructs() {
    let doc = EditorDoc::new();
    doc.load("<p></p>".into());
    let end = doc.text().encode_utf16().count() as u32;
    doc.select(end, end);
    let pasted = doc.paste_markdown("a **bold** word".into());
    assert!(
        pasted
            .runs
            .iter()
            .any(|run| matches!(run.kind, EditorRunKindFfi::Text { strong: true, .. })),
        "{:?}",
        pasted.runs
    );
    assert_eq!(doc.text(), "a bold word");
}

#[test]
fn removing_an_inline_pictures_row_takes_the_picture_out_of_the_body() {
    let doc = EditorDoc::new();
    doc.load("<p>before</p>".into());
    let end = doc.text().encode_utf16().count() as u32;
    doc.select(end, end);
    doc.insert_image("plan@postio.invalid".into(), "plan.png".into())
        .expect("a picture at the caret");
    assert!(
        doc.html().contains("plan%40postio.invalid"),
        "{}",
        doc.html()
    );

    let removed = doc
        .remove_image("plan@postio.invalid".into())
        .expect("the body held it");

    assert!(
        !doc.html().contains("plan%40postio.invalid"),
        "{}",
        doc.html()
    );
    assert!(removed.can_undo, "taking it out is one undoable edit");
    assert!(
        doc.remove_image("plan@postio.invalid".into()).is_none(),
        "a picture already gone changes nothing"
    );
}

const TABLE: &str = "<table><tr><th>Item</th><th align=\"right\">Cost</th></tr>\
    <tr><td>Paper</td><td align=\"right\">12</td></tr></table>";

fn caret_after(doc: &EditorDoc, words: &str) {
    let text = doc.text();
    let at = text.find(words).expect("the words are in the body") + words.len();
    let at = text[..at].encode_utf16().count() as u32;
    doc.select(at, at);
}

#[test]
fn a_tables_lines_say_which_cell_they_draw() {
    let doc = EditorDoc::new();
    let loaded = doc.load(format!("<p>Costs</p>{TABLE}"));

    let cells: Vec<EditorCellFfi> = loaded.lines.iter().filter_map(|line| line.cell).collect();
    let table = cells[0].table_utf16;
    assert!(
        cells.iter().all(|cell| cell.table_utf16 == table),
        "one table"
    );
    assert_eq!(
        cells
            .iter()
            .map(|cell| (cell.row, cell.column, cell.alignment))
            .collect::<Vec<_>>(),
        [
            (0, 0, CellAlignmentFfi::None),
            (0, 1, CellAlignmentFfi::Right),
            (1, 0, CellAlignmentFfi::None),
            (1, 1, CellAlignmentFfi::Right),
        ]
    );
    assert!(
        loaded.lines.iter().any(|line| line.cell.is_none()),
        "the paragraph before it is no cell"
    );
}

#[test]
fn the_table_picker_names_the_cell_and_the_column_alignment_in_force() {
    let doc = EditorDoc::new();
    doc.load(format!("<p>Costs</p>{TABLE}"));
    caret_after(&doc, "Costs");
    assert!(
        doc.table_picker().is_none(),
        "outside a table there is no picker"
    );

    caret_after(&doc, "12");
    let picker = doc.table_picker().expect("the caret is in a cell");
    assert_eq!(picker.title, "Table");
    assert_eq!(picker.acts_on, "Row 1, column 2");
    let rows: Vec<&FormatRowFfi> = picker.groups.iter().flat_map(|group| &group.rows).collect();
    assert_eq!(
        rows.iter()
            .map(|row| row.command.as_str())
            .collect::<Vec<_>>(),
        [
            "table_row_below",
            "table_row_above",
            "table_column_right",
            "table_column_left",
            "table_delete_row",
            "table_delete_column",
            "table_align_left",
            "table_align_center",
            "table_align_right",
            "table_delete",
        ]
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.in_force)
            .map(|row| row.command.as_str())
            .collect::<Vec<_>>(),
        ["table_align_right"]
    );

    doc.command("table_row_below".into())
        .expect("an edit of the table");
    assert_eq!(doc.html().matches("<tr>").count(), 3, "{}", doc.html());
}

#[test]
fn code_language_crosses_the_caret_and_the_change_both_ways() {
    let doc = EditorDoc::new();
    doc.load("<p>prose</p><pre data-postio-lang=\"rust\"><code>let x;</code></pre>".into());
    let in_prose = doc.text().find("prose").unwrap() as u32 + 1;
    doc.select(in_prose, in_prose);
    assert_eq!(doc.code_language_at_caret(), None, "prose is no code block");

    let in_code = doc.text().find("let").unwrap() as u32 + 1;
    doc.select(in_code, in_code);
    assert_eq!(
        doc.code_language_at_caret(),
        Some(CodeBlockFfi {
            language: Some("rust".to_owned())
        })
    );

    assert!(doc.set_code_language(Some("go".to_owned())).is_some());
    assert_eq!(
        doc.code_language_at_caret(),
        Some(CodeBlockFfi {
            language: Some("go".to_owned())
        })
    );

    assert!(
        doc.set_code_language(Some("not a language".to_owned()))
            .is_none(),
        "a space is refused"
    );
    assert_eq!(
        doc.code_language_at_caret().unwrap().language.as_deref(),
        Some("go"),
        "the refused attempt changed nothing"
    );

    doc.set_code_language(None);
    assert_eq!(
        doc.code_language_at_caret(),
        Some(CodeBlockFfi { language: None })
    );
}

#[test]
fn the_formatting_picker_names_the_caret_and_filters_its_rows() {
    let doc = EditorDoc::new();
    doc.load("<p><b>bo</b>ld plain</p>".into());
    doc.select(1, 1);
    let view = doc.format_picker("".to_owned());
    assert_eq!(view.title, "Formatting");
    assert_eq!(view.acts_on, "Paragraph");
    assert!(view.empty.is_none());
    let bold = view
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.command == "bold")
        .expect("bold is a row");
    assert!(bold.in_force, "the caret sits inside the bold run");
    assert_eq!(bold.unavailable, None);

    let strikethrough = view
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.command == "strikethrough")
        .expect("strikethrough is a row");
    assert!(!strikethrough.in_force);

    let filtered = doc.format_picker("str".to_owned());
    let rows: Vec<&FormatRowFfi> = filtered
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .collect();
    assert_eq!(
        rows.iter()
            .map(|row| row.command.as_str())
            .collect::<Vec<_>>(),
        vec!["strikethrough"],
        "the sequence or the title matches, not only the command"
    );
    assert!(filtered.empty.is_none());

    let none = doc.format_picker("xyz".to_owned());
    assert!(none.groups.is_empty());
    assert!(none.empty.is_some());
}

#[test]
fn the_toolbar_hears_the_marks_at_the_caret() {
    let doc = EditorDoc::new();
    doc.load("<p><b>bold</b> plain</p>".into());
    assert_eq!(doc.select(2, 2).active, vec!["bold".to_owned()]);
    assert!(doc.select(7, 7).active.is_empty());
}

#[test]
fn a_reply_quote_folds_after_its_first_lines() {
    let doc = EditorDoc::new();
    let opened = doc.load(
        "<p>hi</p><blockquote data-postio-quoted=\"\"><p>1</p><p>2</p><p>3</p><p>4</p></blockquote>"
            .into(),
    );
    let folded = |change: &EditorChangeFfi| {
        change
            .runs
            .iter()
            .find_map(|run| match run.kind {
                EditorRunKindFfi::Quoted { folded_from_utf16 } => Some(folded_from_utf16),
                _ => None,
            })
            .expect("a reply quote")
    };
    assert!(folded(&opened).is_some(), "four lines fold after three");
    assert_eq!(folded(&doc.set_quote_folded(false)), None);
}

#[test]
fn tab_and_shift_tab_walk_the_cells_from_the_text_view() {
    let doc = EditorDoc::new();
    doc.load(format!("<p>Costs</p>{TABLE}"));
    caret_after(&doc, "Item");
    let acts_on = |doc: &EditorDoc| doc.table_picker().map(|picker| picker.acts_on);

    doc.perform("insertTab:".into()).expect("a cell takes Tab");
    assert_eq!(acts_on(&doc).as_deref(), Some("Header, column 2"));
    doc.perform("insertTab:".into()).expect("a cell takes Tab");
    assert_eq!(acts_on(&doc).as_deref(), Some("Row 1, column 1"));
    doc.perform("insertBacktab:".into())
        .expect("a cell takes Shift+Tab");
    assert_eq!(acts_on(&doc).as_deref(), Some("Header, column 2"));
}

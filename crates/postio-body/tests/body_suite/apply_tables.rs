use postio_body::{
    Alignment, Block, Conversion, ConversionKind, DocPosition, Document, EditIntent, Inline,
    LineKind, Run, Selection, Table, TableEdit, Unit, apply, block_context, project,
};

use crate::apply::{bullets, caret, doc, li, p, span, t, ul};

fn cell(s: &str) -> Vec<Inline> {
    if s.is_empty() { Vec::new() } else { vec![t(s)] }
}

fn table(alignments: &[Alignment], header: &[&str], rows: &[&[&str]]) -> Block {
    Block::Table(Table::new(
        alignments.to_vec(),
        header.iter().map(|s| cell(s)).collect(),
        rows.iter()
            .map(|row| row.iter().map(|s| cell(s)).collect())
            .collect(),
    ))
}

fn plain(header: &[&str], rows: &[&[&str]]) -> Block {
    table(&vec![Alignment::None; header.len()], header, rows)
}

fn run(document: &Document, at: &Selection, intent: EditIntent) -> (Document, Selection) {
    let edited = apply(document, at, intent);
    (edited.document, edited.selection)
}

fn refused(document: &Document, at: &Selection, intent: EditIntent) {
    let edited = apply(document, at, intent.clone());
    assert_eq!(
        &edited.document, document,
        "{intent:?} changed the document"
    );
    assert!(edited.changed.is_empty(), "{intent:?} reported a change");
}

fn delimiter(alignments: &[Alignment], typed: &str) -> EditIntent {
    EditIntent::Convert(Conversion {
        trigger_len: typed.chars().count() as u32,
        kind: ConversionKind::Table(alignments.to_vec()),
    })
}

const NONE_RIGHT: [Alignment; 2] = [Alignment::None, Alignment::Right];

#[test]
fn a_delimiter_row_under_a_pipe_row_makes_a_table_and_the_caret_starts_its_first_row() {
    let typed = "|---|--:|";
    let (document, at) = run(
        &doc(vec![p("| Item | Qty |"), p(typed)]),
        &caret(&[1], 9),
        delimiter(&NONE_RIGHT, typed),
    );
    assert_eq!(
        document,
        doc(vec![
            table(&NONE_RIGHT, &["Item", "Qty"], &[&["", ""]]),
            p("")
        ]),
        "a header, two columns, none and right, one empty row, and a paragraph to leave by"
    );
    assert_eq!(at, caret(&[0, 1, 0], 0));
}

#[test]
fn a_delimiter_row_under_a_line_break_takes_the_line_above_as_its_header() {
    let typed = "|---|--:|";
    let (document, _) = run(
        &doc(vec![Block::Paragraph(vec![
            t("| Item | Qty |"),
            Inline::Break,
            t(typed),
        ])]),
        &caret(&[0], 15 + 9),
        EditIntent::Convert(Conversion {
            trigger_len: 10,
            kind: ConversionKind::Table(NONE_RIGHT.to_vec()),
        }),
    );
    assert_eq!(
        document,
        doc(vec![
            table(&NONE_RIGHT, &["Item", "Qty"], &[&["", ""]]),
            p("")
        ])
    );
}

#[test]
fn a_header_keeps_its_marks_and_an_escaped_pipe() {
    let typed = "|---|---|";
    let (document, _) = run(
        &doc(vec![
            Block::Paragraph(vec![
                t("| "),
                Inline::Strong(vec![t("Item")]),
                t(" | a \\| b |"),
            ]),
            p(typed),
        ]),
        &caret(&[1], 9),
        delimiter(&[Alignment::None; 2], typed),
    );
    let Block::Table(made) = &document.blocks[0] else {
        panic!("no table: {document:?}");
    };
    assert_eq!(
        made.header(),
        [vec![Inline::Strong(vec![t("Item")])], vec![t("a | b")]]
    );
}

#[test]
fn a_delimiter_row_that_does_not_match_its_header_is_left_as_typed() {
    let typed = "|---|---|---|";
    refused(
        &doc(vec![p("| Item | Qty |"), p(typed)]),
        &caret(&[1], 13),
        delimiter(&[Alignment::None; 3], typed),
    );
    refused(
        &doc(vec![p("Item and Qty"), p("|---|")]),
        &caret(&[1], 5),
        delimiter(&[Alignment::None], "|---|"),
    );
    refused(
        &doc(vec![p("|---|")]),
        &caret(&[0], 5),
        delimiter(&[Alignment::None], "|---|"),
    );
}

#[test]
fn a_table_inside_a_list_item_is_made_there() {
    let typed = "|---|";
    let (document, at) = run(
        &doc(vec![ul(vec![li(vec![p("| A |"), p(typed)])])]),
        &caret(&[0, 0, 1], 5),
        delimiter(&[Alignment::None], typed),
    );
    assert_eq!(
        document,
        doc(vec![ul(vec![li(vec![plain(&["A"], &[&[""]]), p("")])])])
    );
    assert_eq!(at, caret(&[0, 0, 0, 1, 0], 0));
}

fn grid() -> Document {
    doc(vec![
        plain(&["Item", "Qty"], &[&["milk", "2"], &["eggs", "6"]]),
        p("after"),
    ])
}

#[test]
fn a_cell_is_a_place_for_the_caret_and_a_table_is_not() {
    let document = grid();
    for (path, offset) in [(vec![0, 0, 0], 4), (vec![0, 2, 1], 1), (vec![0, 1, 0], 0)] {
        assert!(
            DocPosition::new(path.clone(), offset).is_valid_in(&document),
            "{path:?}@{offset}"
        );
    }
    for (path, offset, why) in [
        (vec![0], 0, "the table itself"),
        (vec![0, 0], 0, "a row"),
        (vec![0, 3, 0], 0, "no such row"),
        (vec![0, 0, 2], 0, "no such column"),
        (vec![0, 0, 0], 5, "past the cell's text"),
        (vec![0, 0, 0, 0], 0, "nothing nests in a cell"),
    ] {
        assert!(
            !DocPosition::new(path, offset).is_valid_in(&document),
            "{why}"
        );
    }
    let context = block_context(&document, &DocPosition::new([0, 2, 1], 0));
    assert_eq!(context.cell, Some((2, 1)), "row 2 is the second body row");
    assert_eq!(
        block_context(&document, &DocPosition::new([1], 0)).cell,
        None
    );
}

#[test]
fn typing_and_deleting_stay_inside_their_cell() {
    let (document, at) = run(
        &grid(),
        &caret(&[0, 1, 0], 4),
        EditIntent::Insert("s".into()),
    );
    assert_eq!(
        document,
        doc(vec![
            plain(&["Item", "Qty"], &[&["milks", "2"], &["eggs", "6"]]),
            p("after")
        ])
    );
    assert_eq!(at, caret(&[0, 1, 0], 5));
    let (document, _) = run(
        &grid(),
        &caret(&[0, 2, 1], 1),
        EditIntent::DeleteBackward(Unit::Char),
    );
    assert_eq!(
        document,
        doc(vec![
            plain(&["Item", "Qty"], &[&["milk", "2"], &["eggs", ""]]),
            p("after")
        ])
    );
}

#[test]
fn a_cells_edges_hold_the_caret_in() {
    for (at, intent) in [
        (caret(&[0, 1, 1], 0), EditIntent::DeleteBackward(Unit::Char)),
        (caret(&[0, 1, 0], 4), EditIntent::DeleteForward(Unit::Char)),
        (caret(&[0, 1, 0], 0), EditIntent::DeleteBackward(Unit::Word)),
        (caret(&[0, 2, 1], 1), EditIntent::DeleteForward(Unit::Char)),
    ] {
        refused(&grid(), &at, intent);
    }
}

#[test]
fn backspace_or_delete_beside_a_table_steps_into_it_and_never_takes_it() {
    let (document, at) = run(
        &grid(),
        &caret(&[1], 0),
        EditIntent::DeleteBackward(Unit::Char),
    );
    assert_eq!(document, grid());
    assert_eq!(at, caret(&[0, 2, 1], 1), "the end of the last cell");
    let before = doc(vec![p("before"), plain(&["A"], &[])]);
    let (document, at) = run(
        &before,
        &caret(&[0], 6),
        EditIntent::DeleteForward(Unit::Char),
    );
    assert_eq!(document, before);
    assert_eq!(at, caret(&[1, 0, 0], 0), "the start of the first cell");
}

#[test]
fn a_range_across_cells_neither_types_nor_deletes() {
    let across = span((&[0, 1, 0], 1), (&[0, 2, 1], 0));
    refused(&grid(), &across, EditIntent::Insert("x".into()));
    refused(&grid(), &across, EditIntent::DeleteBackward(Unit::Char));
    let out_of = span((&[0, 2, 0], 1), (&[1], 2));
    refused(&grid(), &out_of, EditIntent::DeleteForward(Unit::Char));
}

#[test]
fn a_line_break_is_the_only_block_shape_a_cell_takes() {
    let (document, _) = run(&grid(), &caret(&[0, 1, 0], 2), EditIntent::InsertBreak);
    let Block::Table(after) = &document.blocks[0] else {
        panic!()
    };
    assert_eq!(after.rows()[0][0], [t("mi"), Inline::Break, t("lk")]);
    for intent in [
        EditIntent::ToggleBlock(postio_body::BlockKind::Quote),
        EditIntent::ToggleBlock(postio_body::BlockKind::BulletList),
        EditIntent::InsertRule,
        EditIntent::Indent,
    ] {
        refused(&grid(), &caret(&[0, 1, 0], 2), intent);
    }
}

#[test]
fn a_one_line_paste_lands_in_the_cell_and_a_longer_one_is_refused() {
    let (document, _) = run(
        &grid(),
        &caret(&[0, 1, 0], 4),
        EditIntent::Paste(doc(vec![p(" and oat")])),
    );
    let Block::Table(after) = &document.blocks[0] else {
        panic!()
    };
    assert_eq!(after.rows()[0][0], [t("milk and oat")]);
    refused(
        &grid(),
        &caret(&[0, 1, 0], 4),
        EditIntent::Paste(doc(vec![p("one"), p("two")])),
    );
    refused(
        &grid(),
        &caret(&[0, 1, 0], 4),
        EditIntent::Paste(doc(vec![bullets(&["one"])])),
    );
}

#[test]
fn tab_walks_the_cells_and_adds_a_row_from_the_last() {
    let (_, at) = run(&grid(), &caret(&[0, 0, 0], 2), EditIntent::NextCell);
    assert_eq!(at, caret(&[0, 0, 1], 0), "across a row");
    let (_, at) = run(&grid(), &caret(&[0, 0, 1], 0), EditIntent::NextCell);
    assert_eq!(at, caret(&[0, 1, 0], 0), "to the next row's first cell");
    let (document, at) = run(&grid(), &caret(&[0, 2, 1], 1), EditIntent::NextCell);
    assert_eq!(
        document,
        doc(vec![
            plain(
                &["Item", "Qty"],
                &[&["milk", "2"], &["eggs", "6"], &["", ""]]
            ),
            p("after")
        ])
    );
    assert_eq!(at, caret(&[0, 3, 0], 0), "in the new row's first cell");
}

#[test]
fn shift_tab_walks_back_to_the_end_of_the_cell_before() {
    let (_, at) = run(&grid(), &caret(&[0, 1, 0], 0), EditIntent::PreviousCell);
    assert_eq!(at, caret(&[0, 0, 1], 3));
    let (_, at) = run(&grid(), &caret(&[0, 2, 1], 0), EditIntent::PreviousCell);
    assert_eq!(at, caret(&[0, 2, 0], 4));
    refused(&grid(), &caret(&[0, 0, 0], 0), EditIntent::PreviousCell);
    refused(&grid(), &caret(&[1], 0), EditIntent::NextCell);
}

#[test]
fn enter_moves_down_a_column_and_an_empty_last_row_leaves_the_table() {
    let (_, at) = run(&grid(), &caret(&[0, 1, 1], 1), EditIntent::SplitBlock);
    assert_eq!(at, caret(&[0, 2, 1], 0));
    let (document, at) = run(&grid(), &caret(&[0, 2, 1], 1), EditIntent::SplitBlock);
    assert_eq!(
        document.blocks[0],
        plain(
            &["Item", "Qty"],
            &[&["milk", "2"], &["eggs", "6"], &["", ""]]
        ),
        "the last row grows the table"
    );
    assert_eq!(at, caret(&[0, 3, 1], 0));
    let (document, at) = run(&document, &at, EditIntent::SplitBlock);
    assert_eq!(
        document,
        doc(vec![
            plain(&["Item", "Qty"], &[&["milk", "2"], &["eggs", "6"]]),
            p(""),
            p("after")
        ]),
        "the empty row is taken back, and a new line opens before the words after the table"
    );
    assert_eq!(at, caret(&[1], 0));
}

#[test]
fn leaving_a_table_onto_an_empty_line_uses_it() {
    let document = doc(vec![plain(&["A"], &[&[""]]), p(""), p("after")]);
    let (document, at) = run(&document, &caret(&[0, 1, 0], 0), EditIntent::SplitBlock);
    assert_eq!(document, doc(vec![plain(&["A"], &[]), p(""), p("after")]));
    assert_eq!(at, caret(&[1], 0));
}

#[test]
fn leaving_a_table_at_the_end_of_a_draft_opens_a_paragraph() {
    let document = doc(vec![plain(&["A"], &[&[""]])]);
    let (document, at) = run(&document, &caret(&[0, 1, 0], 0), EditIntent::SplitBlock);
    assert_eq!(document, doc(vec![plain(&["A"], &[]), p("")]));
    assert_eq!(at, caret(&[1], 0));
}

#[test]
fn a_new_table_is_two_by_two_with_a_header_and_the_caret_in_its_first_cell() {
    let (document, at) = run(&doc(vec![p("")]), &caret(&[0], 0), EditIntent::InsertTable);
    assert_eq!(document, doc(vec![plain(&["", ""], &[&["", ""]]), p("")]));
    assert_eq!(at, caret(&[0, 0, 0], 0));
    let (document, at) = run(
        &doc(vec![p("before"), p("next")]),
        &caret(&[0], 3),
        EditIntent::InsertTable,
    );
    assert_eq!(
        document,
        doc(vec![p("before"), plain(&["", ""], &[&["", ""]]), p("next")]),
        "after the caret's block, which keeps its words"
    );
    assert_eq!(at, caret(&[1, 0, 0], 0));
}

fn picked(at: Selection, edit: TableEdit) -> (Document, Selection) {
    run(&grid(), &at, EditIntent::Table(edit))
}

#[test]
fn rows_are_added_beside_the_caret_and_the_caret_goes_with_them() {
    let (document, at) = picked(caret(&[0, 1, 1], 1), TableEdit::RowBelow);
    assert_eq!(
        document.blocks[0],
        plain(
            &["Item", "Qty"],
            &[&["milk", "2"], &["", ""], &["eggs", "6"]]
        )
    );
    assert_eq!(at, caret(&[0, 2, 1], 0));
    let (document, at) = picked(caret(&[0, 1, 1], 1), TableEdit::RowAbove);
    assert_eq!(
        document.blocks[0],
        plain(
            &["Item", "Qty"],
            &[&["", ""], &["milk", "2"], &["eggs", "6"]]
        )
    );
    assert_eq!(at, caret(&[0, 1, 1], 0));
    let (document, at) = picked(caret(&[0, 0, 0], 0), TableEdit::RowAbove);
    assert_eq!(
        document.blocks[0],
        plain(
            &["Item", "Qty"],
            &[&["", ""], &["milk", "2"], &["eggs", "6"]]
        ),
        "above the header is the first body row: a table keeps one header"
    );
    assert_eq!(at, caret(&[0, 1, 0], 0));
}

#[test]
fn a_column_added_to_the_right_takes_the_caret_and_the_next_centre_is_its() {
    let (document, at) = picked(caret(&[0, 1, 0], 2), TableEdit::ColumnRight);
    assert_eq!(
        document.blocks[0],
        plain(
            &["Item", "", "Qty"],
            &[&["milk", "", "2"], &["eggs", "", "6"]]
        )
    );
    assert_eq!(at, caret(&[0, 1, 1], 0));
    let (document, _) = run(
        &document,
        &at,
        EditIntent::Table(TableEdit::Align(Alignment::Center)),
    );
    assert_eq!(
        document.blocks[0],
        table(
            &[Alignment::None, Alignment::Center, Alignment::None],
            &["Item", "", "Qty"],
            &[&["milk", "", "2"], &["eggs", "", "6"]]
        )
    );
    let (_, at) = picked(caret(&[0, 1, 0], 2), TableEdit::ColumnLeft);
    assert_eq!(at, caret(&[0, 1, 0], 0));
}

#[test]
fn aligning_a_column_again_clears_it() {
    let (document, at) = picked(caret(&[0, 2, 1], 0), TableEdit::Align(Alignment::Right));
    let Block::Table(right) = &document.blocks[0] else {
        panic!()
    };
    assert_eq!(right.alignments(), NONE_RIGHT);
    assert_eq!(at, caret(&[0, 2, 1], 0), "the caret stays");
    let (document, _) = run(
        &document,
        &at,
        EditIntent::Table(TableEdit::Align(Alignment::Right)),
    );
    assert_eq!(document, grid());
}

#[test]
fn deleting_a_row_or_a_column_keeps_the_caret_in_the_table() {
    let (document, at) = picked(caret(&[0, 1, 1], 1), TableEdit::DeleteRow);
    assert_eq!(
        document.blocks[0],
        plain(&["Item", "Qty"], &[&["eggs", "6"]])
    );
    assert_eq!(at, caret(&[0, 1, 1], 0));
    let (document, at) = picked(caret(&[0, 2, 0], 1), TableEdit::DeleteRow);
    assert_eq!(
        document.blocks[0],
        plain(&["Item", "Qty"], &[&["milk", "2"]])
    );
    assert_eq!(at, caret(&[0, 1, 0], 0), "the last row's caret moves up");
    let (document, at) = picked(caret(&[0, 0, 1], 0), TableEdit::DeleteRow);
    assert_eq!(
        document.blocks[0],
        plain(&["milk", "2"], &[&["eggs", "6"]]),
        "deleting the header promotes the first row"
    );
    assert_eq!(at, caret(&[0, 0, 1], 0));
    let (document, at) = picked(caret(&[0, 1, 1], 0), TableEdit::DeleteColumn);
    assert_eq!(
        document.blocks[0],
        plain(&["Item"], &[&["milk"], &["eggs"]])
    );
    assert_eq!(at, caret(&[0, 1, 0], 0));
}

#[test]
fn deleting_the_last_row_column_or_the_table_leaves_a_paragraph_in_its_place() {
    let one = doc(vec![plain(&["A"], &[]), p("after")]);
    for edit in [
        TableEdit::DeleteRow,
        TableEdit::DeleteColumn,
        TableEdit::Delete,
    ] {
        let (document, at) = run(&one, &caret(&[0, 0, 0], 0), EditIntent::Table(edit));
        assert_eq!(document, doc(vec![p(""), p("after")]), "{edit:?}");
        assert_eq!(at, caret(&[0], 0), "{edit:?}");
    }
    let (document, _) = run(
        &grid(),
        &caret(&[0, 1, 0], 0),
        EditIntent::Table(TableEdit::Delete),
    );
    assert_eq!(document, doc(vec![p(""), p("after")]));
}

#[test]
fn table_edits_outside_a_table_change_nothing() {
    for edit in [
        TableEdit::RowBelow,
        TableEdit::ColumnRight,
        TableEdit::DeleteRow,
        TableEdit::Align(Alignment::Left),
        TableEdit::Delete,
    ] {
        refused(&grid(), &caret(&[1], 0), EditIntent::Table(edit));
    }
}

#[test]
fn a_table_is_drawn_as_one_line_per_cell_in_rows() {
    let projection = project(&grid(), None);
    assert_eq!(
        projection.text(),
        "\tItem\tQty\n\tmilk\t2\n\teggs\t6\nafter",
        "a tab before each cell, a new line between rows"
    );
    let cells: Vec<_> = projection
        .lines()
        .map(|line| (line.path, line.style.kind))
        .take(6)
        .collect();
    let kind = |row, column| LineKind::Cell {
        row,
        column,
        alignment: Alignment::None,
    };
    assert_eq!(
        cells,
        [
            (vec![0, 0, 0], kind(0, 0)),
            (vec![0, 0, 1], kind(0, 1)),
            (vec![0, 1, 0], kind(1, 0)),
            (vec![0, 1, 1], kind(1, 1)),
            (vec![0, 2, 0], kind(2, 0)),
            (vec![0, 2, 1], kind(2, 1)),
        ]
    );
    assert!(
        projection
            .runs()
            .filter(|(_, run)| **run == Run::CellGap)
            .map(|(at, _)| at)
            .eq([0, 5, 10, 15, 18, 23]),
        "each gap is its own run, never text"
    );
    for (path, offset) in [(vec![0, 0, 1], 0), (vec![0, 1, 0], 4), (vec![0, 2, 1], 1)] {
        let position = DocPosition::new(path, offset);
        assert_eq!(
            projection.position_of(projection.offset_of(&position)),
            position
        );
    }
}

#[test]
fn a_table_edit_patches_only_the_table() {
    let edited = apply(
        &grid(),
        &caret(&[0, 1, 0], 4),
        EditIntent::Insert("s".into()),
    );
    let mut projection = project(&grid(), None);
    let patch = projection.patch(edited.changed, &edited.document);
    assert_eq!(patch.insert, "s");
    assert_eq!(projection, project(&edited.document, None));
}

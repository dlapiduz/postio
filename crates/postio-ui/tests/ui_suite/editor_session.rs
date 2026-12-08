use postio_body::{Block, Document, Inline, ListKind, parse};
use postio_core::CommandId;
use postio_ui::editor::keys::KeyEdit;
use postio_ui::editor::session::{BufferPatch, EditorSession};

#[derive(Default)]
struct Buffer {
    text: Vec<char>,
    utf16: Vec<u16>,
}

impl Buffer {
    fn take(&mut self, session: &mut EditorSession) {
        for patch in session.take_patches() {
            self.apply(&patch);
        }
    }

    fn apply(&mut self, patch: &BufferPatch) {
        let delete = patch.patch.delete.start as usize..patch.patch.delete.end as usize;
        self.text.splice(delete, patch.patch.insert.chars());
        let delete16 = patch.utf16_delete.start as usize..patch.utf16_delete.end as usize;
        self.utf16
            .splice(delete16, patch.patch.insert.encode_utf16());
    }

    fn string(&self) -> String {
        self.text.iter().collect()
    }
}

fn opened(html: &str) -> (EditorSession, Buffer) {
    let mut session = EditorSession::new();
    session.load(parse(html));
    let mut buffer = Buffer::default();
    buffer.take(&mut session);
    (session, buffer)
}

fn typed(session: &mut EditorSession, buffer: &mut Buffer, text: &str, now: u64) {
    session.typed(text, now);
    buffer.take(session);
}

#[test]
fn the_buffer_written_by_patches_alone_equals_the_projection() {
    let (mut session, mut buffer) = opened("<p>Hello</p><ul><li>one</li></ul>");
    assert_eq!(buffer.string(), session.text());
    let end = session.text().chars().count() as u32;
    session.select(end, end);
    typed(&mut session, &mut buffer, " and two", 0);
    session.key(KeyEdit::SplitBlock, 10);
    buffer.take(&mut session);
    typed(&mut session, &mut buffer, "three", 20);
    assert_eq!(buffer.string(), session.text());
    assert_eq!(String::from_utf16(&buffer.utf16).unwrap(), session.text());
}

#[test]
fn utf16_offsets_count_a_surrogate_pair_as_two() {
    let (mut session, mut buffer) = opened("<p>a</p>");
    session.select(1, 1);
    typed(&mut session, &mut buffer, "😀b", 0);
    assert_eq!(session.text(), "a😀b");
    assert_eq!(String::from_utf16(&buffer.utf16).unwrap(), "a😀b");
    assert_eq!(session.utf16_selection(), (4, 4));
    session.select_utf16(3, 3);
    assert_eq!(session.selection_offsets(), (2, 2));
    session.key(KeyEdit::DeleteBackward(postio_body::Unit::Char), 0);
    buffer.take(&mut session);
    assert_eq!(String::from_utf16(&buffer.utf16).unwrap(), "ab");
}

#[test]
fn a_dash_and_space_at_a_line_start_becomes_a_bullet_and_one_undo_restores_the_dash() {
    let (mut session, mut buffer) = opened("<p></p>");
    typed(&mut session, &mut buffer, "- ", 0);
    assert!(matches!(
        session.document().blocks[0],
        Block::List {
            kind: ListKind::Bullet,
            ..
        }
    ));
    session.undo();
    buffer.take(&mut session);
    assert_eq!(session.text(), "- ");
    assert_eq!(buffer.string(), session.text());
}

#[test]
fn typing_within_the_pause_is_one_undo_step_and_after_it_a_new_one() {
    let (mut session, mut buffer) = opened("<p></p>");
    typed(&mut session, &mut buffer, "ab", 0);
    typed(&mut session, &mut buffer, "c", 100);
    typed(&mut session, &mut buffer, "d", 100 + 701 + 100);
    session.undo();
    buffer.take(&mut session);
    assert_eq!(session.text(), "abc");
    session.undo();
    buffer.take(&mut session);
    assert_eq!(session.text(), "");
    assert_eq!(buffer.string(), "");
}

#[test]
fn a_composition_changes_nothing_until_its_commit_which_is_one_step() {
    let (mut session, mut buffer) = opened("<ul><li>a</li></ul>");
    let end = session.text().chars().count() as u32;
    session.select(end, end);
    let before = session.document().clone();
    for preedit in ["に", "にほ", "にほん"] {
        session.set_preedit(Some(preedit));
        assert!(session.take_patches().is_empty());
        session.typed("x", 0);
        assert_eq!(
            *session.document(),
            before,
            "typing mid-composition is refused"
        );
        assert!(
            !session.key(KeyEdit::SplitBlock, 0),
            "Return is the input method's"
        );
    }
    session.commit_preedit("日本語", 10);
    buffer.take(&mut session);
    assert!(session.text().ends_with("a日本語"));
    session.undo();
    buffer.take(&mut session);
    assert_eq!(*session.document(), before);
    assert_eq!(buffer.string(), session.text());
}

#[test]
fn a_composer_command_is_the_intent_its_name_says() {
    let (mut session, mut buffer) = opened("<p>word</p>");
    session.select(0, 4);
    assert!(session.command(CommandId::Bold, 0));
    buffer.take(&mut session);
    assert_eq!(
        session.document().blocks[0],
        Block::Paragraph(vec![Inline::Strong(vec![Inline::Text("word".into())])])
    );
    assert!(session.format_state().bold);
    assert!(!session.command(CommandId::Archive, 0));
}

#[test]
fn a_pasted_hostile_fragment_arrives_narrowed() {
    let (mut session, mut buffer) = opened("<p>a</p>");
    session.select(1, 1);
    session.paste_html("<script>x()</script><b onclick=\"y()\">bold</b>", 0);
    buffer.take(&mut session);
    let html = session.document().to_html();
    assert!(
        !html.contains("script") && !html.contains("onclick"),
        "{html}"
    );
    assert!(session.text().contains("bold"));
}

#[test]
fn plain_text_pastes_as_one_paragraph_per_line() {
    let (mut session, mut buffer) = opened("<p></p>");
    session.paste_text("one\r\ntwo", 0);
    buffer.take(&mut session);
    assert_eq!(session.text(), "one\ntwo");
}

#[test]
fn a_replace_over_a_range_is_one_edit_of_the_document() {
    let (mut session, mut buffer) = opened("<p>teh cat</p>");
    session.replace(0, 3, "the", 0);
    buffer.take(&mut session);
    assert_eq!(session.text(), "the cat");
    session.replace(3, 7, "", 10);
    buffer.take(&mut session);
    assert_eq!(session.text(), "the");
    assert_eq!(buffer.string(), "the");
}

#[test]
fn a_draft_that_opens_on_a_rule_gets_a_line_to_type_into_above_it() {
    let (session, _) = opened("<hr><p>earlier</p>");
    assert_eq!(session.document().blocks[0], Block::Paragraph(Vec::new()));
    assert_eq!(session.selection_offsets(), (0, 0));
}

#[test]
fn copy_gives_the_selected_fragment_as_markup_and_text() {
    let (mut session, _) = opened("<p><b>bold</b> plain</p>");
    session.select(0, 4);
    let (html, text) = session.copy().expect("a range copies");
    assert_eq!(text, "bold");
    assert!(html.contains("<strong>bold</strong>"), "{html}");
    session.select(2, 2);
    assert!(session.copy().is_none());
}

#[test]
fn loading_starts_a_fresh_history() {
    let (mut session, mut buffer) = opened("<p></p>");
    typed(&mut session, &mut buffer, "draft", 0);
    session.load(Document::new());
    buffer.take(&mut session);
    assert!(!session.can_undo());
}

#[test]
fn undo_waits_for_an_open_composition() {
    let (mut session, mut buffer) = opened("<p></p>");
    typed(&mut session, &mut buffer, "a", 0);
    session.set_preedit(Some("に"));
    session.undo();
    assert_eq!(session.text(), "a");
    session.set_preedit(None);
    session.undo();
    assert_eq!(session.text(), "");
}

#[test]
fn a_document_back_from_the_markdown_view_is_one_undo_step_with_the_caret_where_it_was() {
    let (mut session, mut buffer) = opened("<p>Hello</p>");
    let back = parse("<p>Hello</p><p>there</p>");
    session.show_at(back.clone(), Some(postio_body::DocPosition::new([1], 5)));
    buffer.take(&mut session);
    assert_eq!(session.document(), &back);
    assert_eq!(buffer.string(), session.text());
    assert_eq!(
        session.selection_offsets(),
        (11, 11),
        "the end of \"there\""
    );
    session.undo();
    buffer.take(&mut session);
    assert_eq!(session.document(), &parse("<p>Hello</p>"), "one step");
    assert_eq!(buffer.string(), session.text());
}

#[test]
fn a_caret_outside_the_returned_document_starts_it() {
    let (mut session, _) = opened("<p>Hello</p>");
    session.select(5, 5);
    session.show_at(
        parse("<p>Hi</p>"),
        Some(postio_body::DocPosition::new([4], 9)),
    );
    assert_eq!(session.selection_offsets(), (0, 0));
}

#[test]
fn the_pause_that_ends_a_typing_run_is_the_callers() {
    let mut session = EditorSession::with_coalesce(0);
    session.load(Document::from_text(""));
    session.typed("ab", 5);
    session.undo();
    assert_eq!(session.document(), &Document::from_text("a"), "no pause");
}

#[test]
fn an_intent_edits_at_the_selection_and_names_the_blocks_it_touched() {
    let (mut session, _) = opened("<p>one</p><p>two</p>");
    session.select(3, 3);
    assert!(session.edit(postio_body::EditIntent::SplitBlock, 0));
    let patches = session.take_patches();
    assert_eq!(patches.len(), 1);
    assert_eq!(
        patches[0].blocks, 1,
        "the new line alone: \"one\" is untouched"
    );
    assert_eq!(session.text(), "one\n\ntwo");
}

#[test]
fn markdown_pastes_as_its_constructs() {
    let (mut session, mut buffer) = opened("<p></p>");
    session.paste_markdown(
        "| Item | Qty |\n|---|--:|\n| tea | 2 |\n\n- [ ] call Ada\n\n```rust\nlet x = 1;\n```\n",
        0,
    );
    buffer.take(&mut session);
    let blocks = &session.document().blocks;
    assert!(
        blocks.iter().any(|b| matches!(b, Block::Table(_))),
        "{blocks:?}"
    );
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, Block::List { items, .. } if items[0].task.is_some())),
        "{blocks:?}"
    );
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, Block::Code { language: Some(_), text } if text.trim_end() == "let x = 1;")),
        "{blocks:?}"
    );
    assert_eq!(buffer.string(), session.text());
}

#[test]
fn the_caret_beside_a_remote_image_names_it() {
    let mut session = EditorSession::new();
    session.load(postio_body::markdown::to_document(
        "See ![a](https://example.com/a.png) and ![b](https://example.com/b.png)",
    ));
    let b = session.text().chars().count() as u32;
    session.select(b, b);
    assert_eq!(
        session
            .remote_image_at_caret()
            .map(|href| href.as_str().to_owned()),
        Some("https://example.com/b.png".to_owned()),
        "just after the second chip"
    );
    session.select(0, 0);
    assert_eq!(session.remote_image_at_caret(), None, "prose names none");
}

#[test]
fn the_caret_says_which_code_block_it_is_in_and_its_language() {
    let (mut session, _) =
        opened("<p>prose</p><pre data-postio-lang=\"rust\"><code>let x;</code></pre>");
    session.select(1, 1);
    assert_eq!(
        session.code_language_at_caret(),
        None,
        "prose is no code block"
    );
    let in_code = session.text().find("let").unwrap() as u32 + 1;
    session.select(in_code, in_code);
    assert_eq!(
        session.code_language_at_caret(),
        Some(postio_body::Language::parse("rust"))
    );
    session.edit(postio_body::EditIntent::SetLanguage(None), 0);
    assert_eq!(session.code_language_at_caret(), Some(None));
}

#[test]
fn the_caret_knows_its_cells_column_alignment() {
    let mut session = EditorSession::new();
    session.load(parse(
        "<table><tr><th>Item</th><th align=\"right\">Qty</th></tr><tr><td>milk</td><td align=\"right\">2</td></tr></table>",
    ));
    let end = session.text().chars().count() as u32;
    session.select(end, end);
    assert_eq!(session.cell_at_caret(), Some((1, 1)));
    assert_eq!(
        session.alignment_at_caret(),
        Some(postio_body::Alignment::Right)
    );
    session.command(CommandId::TableAlignRight, 1);
    assert_eq!(
        session.alignment_at_caret(),
        Some(postio_body::Alignment::None),
        "the same alignment again clears it"
    );
    session.select(0, 0);
    assert_eq!(session.alignment_at_caret(), None, "outside the table");
}

#[test]
fn removing_a_picture_by_its_part_takes_it_out_of_the_line_and_nothing_else() {
    let (mut session, mut buffer) = opened("<p>The chart: </p>");
    session.select(11, 11);
    let kept = postio_body::ContentId::parse("kept@postio.invalid").unwrap();
    let gone = postio_body::ContentId::parse("gone@postio.invalid").unwrap();
    session.insert_image(kept.clone(), "kept", 1);
    session.insert_image(gone.clone(), "gone", 2);
    buffer.take(&mut session);
    let pictures = |session: &EditorSession| {
        session
            .projection()
            .runs()
            .filter_map(|(_, run)| match run {
                postio_body::Run::Image { content_id, .. } => Some(content_id.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(pictures(&session), vec![kept.clone(), gone.clone()]);

    assert!(session.remove_image(&gone, 3));
    buffer.take(&mut session);
    assert_eq!(
        pictures(&session),
        vec![kept],
        "only the named picture goes"
    );
    assert!(!session.remove_image(&gone, 4), "it is gone already");
}

#[test]
fn a_suggestion_lands_as_plain_paragraphs_and_one_undo_takes_it_all_back() {
    let (mut session, mut buffer) = opened("<p>Hi Tove,</p>");
    let end = session.text().chars().count() as u32;
    session.select(end, end);
    typed(&mut session, &mut buffer, " thanks", 0);
    session.undo();
    buffer.take(&mut session);
    let before = session.document().clone();
    typed(&mut session, &mut buffer, " thanks", 100);
    let drafted = session.document().clone();

    session.insert_suggestion(
        &[
            "Yes, I will approve it.".to_owned(),
            "Expect it on Friday.".to_owned(),
        ],
        false,
        5_000,
    );
    buffer.take(&mut session);

    let text = session.text();
    assert!(
        text.contains("Yes, I will approve it.") && text.contains("Expect it on Friday."),
        "{text:?}"
    );
    let added: Vec<_> = session
        .document()
        .blocks
        .iter()
        .filter(|block| matches!(block, Block::Paragraph(_)))
        .count()
        .checked_sub(drafted.blocks.len())
        .into_iter()
        .collect();
    assert_eq!(
        added,
        [2],
        "two paragraphs were added, no list, quote or link"
    );

    session.undo();
    buffer.take(&mut session);
    assert_eq!(
        session.document(),
        &drafted,
        "one undo gives back the draft exactly"
    );
    assert_ne!(session.document(), &before);
    assert_eq!(buffer.string(), session.text());
    session.redo();
    assert!(session.text().contains("Expect it on Friday."));
}

#[test]
fn a_replacement_takes_the_selection_out_and_one_undo_puts_it_back() {
    let (mut session, mut buffer) = opened("<p>Hi Tove, wich bits</p>");
    let before = session.document().clone();
    session.select(9, 18);
    assert_eq!(
        session.copy().map(|(_, text)| text).as_deref(),
        Some("wich bits")
    );

    session.insert_suggestion(&["which bits".to_owned()], true, 7_000);
    buffer.take(&mut session);

    assert_eq!(session.text(), "Hi Tove, which bits");
    session.undo();
    buffer.take(&mut session);
    assert_eq!(session.document(), &before);
    assert_eq!(buffer.string(), session.text());
}

#[test]
fn a_replacement_of_everything_leaves_one_paragraph_per_line_and_no_stray_blank() {
    let (mut session, mut buffer) = opened("<p>one</p><p>two</p>");
    let end = session.text().chars().count() as u32;
    session.select(0, end);

    session.insert_suggestion(&["First.".to_owned(), "Second.".to_owned()], true, 8_000);
    buffer.take(&mut session);

    assert_eq!(session.text(), "First.\nSecond.");
}

fn a_reply_with_its_quote() -> (EditorSession, Buffer) {
    let mut document = postio_body::markdown::to_document("one\n\ntwo");
    document
        .blocks
        .push(postio_body::Block::Quoted(postio_body::quote_of(
            Some("<p>they wrote</p>"),
            "they wrote",
            "quote",
        )));
    let mut session = EditorSession::new();
    session.load(document);
    let mut buffer = Buffer::default();
    buffer.take(&mut session);
    (session, buffer)
}

#[test]
fn a_replacement_of_the_draft_stops_at_the_quote_a_reply_carries() {
    let (mut session, mut buffer) = a_reply_with_its_quote();
    let before = session.document().clone();

    session.select_own_text();
    assert_eq!(
        session.selection_offsets(),
        (0, 7),
        "\"one\\ntwo\", and not the quote below it"
    );
    session.insert_suggestion(&["First.".to_owned(), "Second.".to_owned()], true, 9_000);
    buffer.take(&mut session);

    assert!(
        session.text().starts_with("First.\nSecond."),
        "{:?}",
        session.text()
    );
    assert!(
        matches!(
            session.document().blocks.last(),
            Some(postio_body::Block::Quoted(_))
        ),
        "the quoted message is still the last block"
    );
    session.undo();
    buffer.take(&mut session);
    assert_eq!(session.document(), &before, "one undo gives the draft back");
}

#[test]
fn a_draft_with_no_quote_is_all_its_own_text() {
    let (mut session, _buffer) = opened("<p>one</p><p>two</p>");
    session.select_own_text();
    let end = session.text().chars().count() as u32;
    assert_eq!(session.selection_offsets(), (0, end));
}

#[test]
fn a_replacement_of_the_draft_keeps_the_line_that_introduces_the_quote() {
    let mut document =
        postio_body::markdown::to_document("one\n\ntwo\n\nOn 2026-06-02, Ada wrote:");
    document
        .blocks
        .push(postio_body::Block::Quoted(postio_body::quote_of(
            Some("<p>they wrote</p>"),
            "they wrote",
            "quote",
        )));
    let mut session = EditorSession::new();
    session.load(document);
    let mut buffer = Buffer::default();
    buffer.take(&mut session);

    session.select_own_text();
    assert_eq!(session.selection_offsets(), (0, 7), "\"one\\ntwo\" alone");
    session.insert_suggestion(&["First.".to_owned()], true, 9_000);
    buffer.take(&mut session);
    assert!(
        session
            .text()
            .starts_with("First.\nOn 2026-06-02, Ada wrote:"),
        "{:?}",
        session.text()
    );
}

#[test]
fn a_draft_of_only_the_introducing_line_has_no_own_text_to_replace() {
    let mut document = postio_body::markdown::to_document("On 2026-06-02, Ada wrote:");
    document
        .blocks
        .push(postio_body::Block::Quoted(postio_body::quote_of(
            Some("<p>they wrote</p>"),
            "they wrote",
            "quote",
        )));
    let mut session = EditorSession::new();
    session.load(document);
    assert_eq!(session.own_text_end(), 0);
}

use postio_ffi::MarkdownSource;

#[test]
fn the_source_view_edits_in_utf16_and_a_look_changes_nothing() {
    let html = "<p>🎉 Plan</p>";
    let source = MarkdownSource::new(html.to_owned());
    let text = source.text();
    assert_eq!(text, "🎉 Plan");

    let end = text.encode_utf16().count() as u32;
    let edit = source
        .edit("heading_2".to_owned(), text.clone(), end, end)
        .expect("an edit");
    assert_eq!(edit.text, "## 🎉 Plan");
    assert_eq!(
        (edit.start_utf16, edit.end_utf16),
        (end + 3, end + 3),
        "the caret stays after the words, counted as AppKit counts"
    );
    assert!(source.edit("send".to_owned(), text.clone(), 0, 0).is_none());

    let looked = source.close(text);
    assert_eq!(postio_body::parse(&looked.html), postio_body::parse(html));
    assert_eq!(looked.notice, None);
    let typed = source.close(edit.text);
    assert!(typed.html.contains("<h2>"), "{}", typed.html);
}

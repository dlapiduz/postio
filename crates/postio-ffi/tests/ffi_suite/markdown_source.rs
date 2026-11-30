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

#[test]
fn a_remote_image_typed_as_markdown_is_listed_until_made_a_link() {
    let source = MarkdownSource::new("<p></p>".to_owned());
    let html = source
        .close("![Plan](https://example.com/plan.png)".to_owned())
        .html;
    let images = postio_ffi::remote_images(html.clone());
    assert_eq!(
        images
            .iter()
            .map(|image| (image.href.as_str(), image.alt.as_str(), image.host.as_str()))
            .collect::<Vec<_>>(),
        [("https://example.com/plan.png", "Plan", "example.com")]
    );
    let attached = postio_ffi::attach_remote_image_into(
        html.clone(),
        images[0].href.clone(),
        "plan@postio".to_owned(),
    );
    assert!(postio_ffi::remote_images(attached.clone()).is_empty());
    assert!(attached.contains("postio-cid:plan%40postio"), "{attached}");
    let linked = postio_ffi::unlink_remote_image(html, images[0].href.clone());
    assert!(postio_ffi::remote_images(linked.clone()).is_empty());
    assert!(linked.contains("https://example.com/plan.png"), "{linked}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_download_leaves_the_draft_and_says_why() {
    let session = crate::focus::inbox_of(&["First"]).await;
    let draft = session.new_draft().await.expect("a draft");
    let answer = session
        .attach_remote_image(draft, "not an address".to_owned(), "⌃⌥I".to_owned())
        .await;
    match answer {
        postio_ffi::RemoteAttachFfi::Refused { words } => {
            assert!(words.contains("isn't a picture"), "{words}")
        }
        other => panic!("attached from no address: {other:?}"),
    }
    session.shutdown();
}

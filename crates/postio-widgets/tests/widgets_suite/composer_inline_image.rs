use crate::support_compose::settle as pump;
use crate::support_compose::settle_until as settle;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::support_compose::Window;
use crate::support_compose::composer;
use crate::support_compose::{app, fonts, style};
use gtk::gdk;
use gtk::prelude::*;
use postio_body::{Block, Inline};
use postio_model::Attachment;
use postio_model::attachment::Disposition;
use postio_model::ids::MessageId;

fn png_bytes() -> Vec<u8> {
    let pixels = glib::Bytes::from_owned(vec![255u8; 16]);
    let texture = gdk::MemoryTexture::new(2, 2, gdk::MemoryFormat::R8g8b8a8, &pixels, 8);
    texture.save_to_png_bytes().to_vec()
}

fn drawn_pictures(composer: &composer::Composer) -> usize {
    let view = composer
        .test_body_widget()
        .downcast::<gtk::TextView>()
        .expect("the body is a text view");
    let mut at = view.buffer().start_iter();
    let mut drawn = 0;
    loop {
        if let Some(anchor) = at.child_anchor() {
            drawn += anchor
                .widgets()
                .iter()
                .filter_map(|widget| widget.downcast_ref::<gtk::Picture>())
                .filter(|picture| picture.paintable().is_some())
                .count();
        }
        if !at.forward_char() {
            return drawn;
        }
    }
}

pub fn a_pasted_image_becomes_an_inline_attachment_and_renders_at_the_caret() {
    let display = gdk::Display::default().unwrap();
    fonts::install().expect("the embedded fonts should install");
    style::install(&display);
    app::install_icons(&display);

    let window = Window::default();
    window.present();
    pump();

    let composer = composer::install(&window);

    let stored: Rc<RefCell<HashMap<String, Vec<u8>>>> = Rc::new(RefCell::new(HashMap::new()));
    composer.connect_inline_image({
        let stored = stored.clone();
        move |bytes, mime, then| {
            let content_id = format!("pasted-{}@postio.invalid", stored.borrow().len() + 1);
            stored
                .borrow_mut()
                .insert(content_id.clone(), bytes.clone());
            let mut attachment = Attachment::new(MessageId::UNASSIGNED, mime, bytes.len() as u64);
            attachment.filename = Some("pasted-image.png".to_owned());
            attachment.disposition = Disposition::Inline;
            attachment.content_id = Some(content_id);
            then(Ok(attachment));
        }
    });
    composer.connect_attachment_bytes({
        let stored = stored.clone();
        move |attachment: &Attachment| {
            attachment
                .content_id
                .as_deref()
                .and_then(|id| stored.borrow().get(id).cloned())
        }
    });

    window.handle_key(
        gdk::Key::from_name("c").unwrap(),
        gdk::ModifierType::empty(),
    );
    pump();
    assert!(composer.is_open());

    composer.test_set_body("see ");
    composer.test_paste_image_bytes(png_bytes());

    settle("the pasted image to reach the document", || {
        composer.document().blocks.iter().any(|block| {
            matches!(block, Block::Paragraph(inlines) if inlines.iter().any(|inline| matches!(
                inline,
                Inline::Image { content_id, .. }
                    if content_id.as_str() == "pasted-1@postio.invalid"
            )))
        })
    });
    let draft = composer.draft();
    let attachment = draft
        .attachments
        .iter()
        .find(|attachment| attachment.content_id.as_deref() == Some("pasted-1@postio.invalid"))
        .expect("the attachment rides the draft");
    assert_eq!(attachment.disposition, Disposition::Inline);
    let what = "the pasted image to render from the store";
    settle(what, || drawn_pictures(&composer) == 1);

    let html = draft.body.html.expect("an image is structure");
    assert!(
        html.contains("src=\"cid:pasted-1%40postio.invalid\"")
            || html.contains("src=\"cid:pasted-1@postio.invalid\""),
        "{html}"
    );

    // Through the clipboard, where the gesture starts: the direct call above never asks it, so it
    // cannot fail when that half is broken.
    let pixels = glib::Bytes::from_owned(vec![128u8; 16]);
    let texture = gdk::MemoryTexture::new(2, 2, gdk::MemoryFormat::R8g8b8a8, &pixels, 8);
    // The seat's clipboard is shared with other clients of the compositor, which can take it back;
    // set it again if so (#1810).
    let clipboard = display.clipboard();
    clipboard.set_texture(&texture);
    settle("the clipboard to hold a texture", || {
        let holds = clipboard
            .formats()
            .contains_type(gdk::Texture::static_type());
        if !holds {
            clipboard.set_texture(&texture);
        }
        holds
    });

    let before = composer.test_attachment_count();
    assert!(
        composer.test_paste(),
        "a clipboard holding pixels must be claimed by the composer -- \
         letting it through leaves the image out of the draft (#341)"
    );
    settle("the pasted texture to become a part", || {
        composer.test_attachment_count() > before
    });
    let pasted = composer
        .draft()
        .attachments
        .into_iter()
        .next_back()
        .expect("the pasted image rides the draft");
    assert_eq!(pasted.disposition, Disposition::Inline);
    assert!(
        pasted.content_id.is_some(),
        "a pasted image with no Content-ID cannot be referenced from the body"
    );

    // The chooser path: `gtk::FileDialog` does not open headlessly, so only the half after it is
    // asserted.
    let directory = tempfile::tempdir().expect("a directory");
    let image = directory.path().join("gauge.jpg");
    std::fs::write(&image, png_bytes()).expect("write the image");

    let before = composer.test_attachment_count();
    composer.test_insert_image_file(&image);
    assert_eq!(
        composer.test_attachment_count(),
        before,
        "file IO runs off the GTK thread"
    );
    settle("the chosen image to be inlined", || {
        composer.test_attachment_count() > before
    });

    let inlined = composer
        .draft()
        .attachments
        .into_iter()
        .next_back()
        .expect("the chosen image rides the draft");
    assert_eq!(
        inlined.disposition,
        Disposition::Inline,
        "a chosen image was attached alongside instead of placed in the body, \
         which is the distinction FR-049 exists to keep"
    );
    assert_eq!(
        inlined.mime_type, "image/png",
        "the type was guessed from the name rather than the bytes, and the \
         declaration is all the recipient's client has to go on"
    );

    let text = directory.path().join("notes.png");
    std::fs::write(&text, b"not a picture").expect("write the text file");
    let count = composer.test_attachment_count();
    composer.test_insert_image_file(&text);
    settle("the refusal to be said", || {
        composer.status().contains("Attach file")
    });

    assert_eq!(
        composer.test_attachment_count(),
        count,
        "a text file was inlined as an image"
    );
    assert!(
        composer.status().contains("Attach file"),
        "the refusal does not say what to do instead, which leaves the \
         person with a file and no way to send it: {}",
        composer.status()
    );
    let large = directory.path().join("presentation.png");
    let file = std::fs::File::create(&large).unwrap();
    file.set_len(100 * 1024 * 1024 + 1).unwrap();
    composer.test_insert_image_file(&large);
    settle("the chooser to explain the limit", || {
        composer.status().contains("100 MB")
    });
    assert_eq!(composer.test_attachment_count(), count);
}

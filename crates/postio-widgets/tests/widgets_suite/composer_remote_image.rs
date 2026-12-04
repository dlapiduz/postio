use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::support_compose::{Window, app, fonts, settle, style};
use gtk::gdk;
use postio_body::markdown::to_document;
use postio_core::CommandId;
use postio_model::{AccountId, Attachment, Draft};
use postio_ui::compose::RemoteRefusal;
use postio_widgets::composer::{Composer, RemoteImageReady};

type Pending = Rc<RefCell<Vec<(String, RemoteImageReady)>>>;

fn ready() -> Option<(Window, Composer, Pending)> {
    if adw::init().is_err() || gdk::Display::default().is_none() {
        eprintln!("skipping: no display");
        return None;
    }
    let display = gdk::Display::default().expect("a display");
    fonts::install().expect("the embedded fonts should install");
    style::install(&display);
    app::install_icons(&display);
    let window = Window::default();
    let composer = window.composer();
    window.present();
    let pending: Pending = Rc::default();
    composer.connect_remote_image({
        let pending = Rc::clone(&pending);
        move |_draft, href, then| pending.borrow_mut().push((href.as_str().to_owned(), then))
    });
    Some((window, composer, pending))
}

fn with_chips(composer: &Composer, markdown: &str) {
    let mut draft = Draft::new(AccountId::new(1));
    draft.body = postio_body::message_body(&to_document(markdown));
    composer.resume(draft);
    settle();
}

fn a_png_part() -> Attachment {
    let mut part = Attachment::new(
        postio_model::ids::MessageId::UNASSIGNED,
        "image/png",
        40_960,
    );
    part.content_id = Some("x1@postio.invalid".to_owned());
    part.disposition = postio_model::attachment::Disposition::Inline;
    part
}

pub fn a_remote_image_is_a_row_and_nothing_is_fetched_until_the_press() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    with_chips(&composer, "See ![chart](https://example.com/x.png).");
    assert_eq!(
        composer.test_remote_rows(),
        vec![("chart".to_owned(), "from example.com".to_owned())]
    );
    assert_eq!(
        composer.test_remote_warning().as_deref(),
        Some("1 image isn't attached and will be sent as a link \u{b7} ctrl+alt+i to attach")
    );
    composer.save();
    settle();
    assert!(
        pending.borrow().is_empty(),
        "something but the press asked for the image"
    );

    composer.dispatch(CommandId::AttachRemoteImage);
    settle();
    assert_eq!(pending.borrow().len(), 1, "one press is one request");
    assert_eq!(pending.borrow()[0].0, "https://example.com/x.png");
    assert_eq!(composer.test_remote_rows()[0].1, "Downloading\u{2026}");
}

fn png() -> Vec<u8> {
    let pixels = gtk::glib::Bytes::from_owned(vec![255u8; 16]);
    let texture = gdk::MemoryTexture::new(2, 2, gdk::MemoryFormat::R8g8b8a8, &pixels, 8);
    texture.save_to_png_bytes().to_vec()
}

fn pictures_in(widget: &gtk::Widget) -> Vec<gtk::Picture> {
    let mut found: Vec<gtk::Picture> = widget.clone().downcast().into_iter().collect();
    let mut child = widget.first_child();
    while let Some(next) = child {
        found.extend(pictures_in(&next));
        child = next.next_sibling();
    }
    found
}

pub fn an_attached_image_takes_the_chips_place() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    composer.connect_attachment_bytes(|part| {
        (part.content_id.as_deref() == Some("x1@postio.invalid")).then(png)
    });
    with_chips(&composer, "See ![chart](https://example.com/x.png).");
    composer.test_caret_to_end();
    settle();
    let caret = composer.test_caret();
    composer.dispatch(CommandId::AttachRemoteImage);
    settle();
    let (_, then) = pending.borrow_mut().pop().expect("a request");
    then(Ok(a_png_part()));
    settle();
    assert_eq!(
        composer.test_caret(),
        caret,
        "the caret stays where the person left it"
    );
    assert!(
        composer.test_remote_rows().is_empty(),
        "the row is still there"
    );
    assert_eq!(composer.test_remote_warning(), None);
    let html = composer.draft().body.html.expect("an HTML body");
    assert!(
        html.contains("<img src=\"cid:x1@postio.invalid\" alt=\"chart\">"),
        "{html}"
    );
    assert_eq!(composer.draft().attachments.len(), 1);
    let pictures = pictures_in(composer.upcast_ref());
    assert_eq!(pictures.len(), 1, "one picture where the chip was");
    assert!(
        pictures[0].paintable().is_some(),
        "the picture is drawn from the downloaded bytes, not an empty frame"
    );
}

pub fn a_refusal_says_why_and_the_image_stays_a_link() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    with_chips(&composer, "See ![chart](https://example.com/x.png).");
    for (refusal, words) in [
        (
            RemoteRefusal::TooLarge,
            "Larger than 10 MB \u{b7} not attached \u{b7} it will be sent as a link",
        ),
        (
            RemoteRefusal::Unreachable("it answered 404".into()),
            "Couldn't download from example.com \u{b7} it answered 404",
        ),
    ] {
        composer.dispatch(CommandId::AttachRemoteImage);
        settle();
        let (_, then) = pending.borrow_mut().pop().expect("a request");
        then(Err(refusal));
        settle();
        assert_eq!(composer.test_remote_rows()[0].1, words);
        let press = crate::support_compose::label_texts(
            &crate::support_compose::find_all(
                composer.upcast_ref(),
                "postio-compose-remote-download",
            )[0],
        );
        let retry = words.starts_with("Couldn't");
        assert_eq!(
            press.iter().any(|w| w.starts_with("Try again")),
            retry,
            "the press reads {press:?}"
        );
        assert_eq!(
            press.iter().any(|w| w.starts_with("Download and attach")),
            !retry,
            "the press reads {press:?}"
        );
        let html = composer.draft().body.html.expect("an HTML body");
        assert!(
            html.contains("<a href=\"https://example.com/x.png\""),
            "{html}"
        );
        assert!(!html.contains("<img"), "{html}");
    }
    assert!(
        pending.borrow().is_empty(),
        "a failure was retried on its own"
    );
}

pub fn remove_turns_the_chip_into_a_link() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    with_chips(&composer, "See ![chart](https://example.com/x.png).");
    composer.test_unlink_remote(0);
    settle();
    assert!(composer.test_remote_rows().is_empty());
    let html = composer.draft().body.html.expect("an HTML body");
    assert!(
        html.contains("<a href=\"https://example.com/x.png\">chart</a>"),
        "{html}"
    );
    assert!(pending.borrow().is_empty());
}

pub fn a_press_with_no_image_says_so() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    with_chips(&composer, "Just words.");
    composer.dispatch(CommandId::AttachRemoteImage);
    settle();
    assert_eq!(composer.status(), postio_ui::compose::NO_REMOTE_IMAGE);
    assert_eq!(
        composer.test_source_notice().as_deref(),
        Some(postio_ui::compose::NO_REMOTE_IMAGE),
        "a framed host hides the status line, so the line under the editor says it"
    );
    assert!(pending.borrow().is_empty());
}

pub fn the_inline_chip_names_its_host_and_its_press_attaches_it() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    with_chips(
        &composer,
        "![a](https://example.com/a.png) and ![chart](https://img.example.org/c.png)",
    );
    let body = composer.test_body_widget();
    let chips = crate::support_compose::find_all(&body, "postio-compose-remote-image");
    assert_eq!(chips.len(), 2, "one chip at each image's place");
    let words = crate::support_compose::label_texts(&chips[1]);
    assert!(
        words
            .iter()
            .any(|w| w == "chart \u{b7} from img.example.org"),
        "{words:?}"
    );
    assert!(
        words.iter().any(|w| w.starts_with("Download and attach")),
        "the chip offers the press: {words:?}"
    );
    let button = crate::support_compose::find_all(&chips[1], "postio-compose-remote-press")
        .remove(0)
        .downcast::<gtk::Button>()
        .expect("a button");
    button.emit_clicked();
    settle();
    assert_eq!(pending.borrow().len(), 1, "one press is one request");
    assert_eq!(
        pending.borrow()[0].0,
        "https://img.example.org/c.png",
        "the chip's own image, not the first"
    );
}

pub fn the_key_attaches_the_chip_at_the_caret() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    with_chips(
        &composer,
        "![a](https://example.com/a.png) and ![b](https://example.com/b.png)",
    );
    composer.test_caret_to_end();
    composer.dispatch(CommandId::AttachRemoteImage);
    settle();
    assert_eq!(
        pending.borrow().first().map(|(href, _)| href.as_str()),
        Some("https://example.com/b.png"),
        "the chip beside the caret, before the first in reading order"
    );
}

pub fn an_inline_picture_and_its_row_are_one_thing() {
    let Some((_window, composer, pending)) = ready() else {
        return;
    };
    composer.connect_attachment_bytes(|part| {
        (part.content_id.as_deref() == Some("x1@postio.invalid")).then(png)
    });
    with_chips(&composer, "See ![chart](https://example.com/x.png).");
    composer.dispatch(CommandId::AttachRemoteImage);
    settle();
    let (_, then) = pending.borrow_mut().pop().expect("a request");
    then(Ok(a_png_part()));
    settle();
    assert_eq!(
        composer.attachment_notes(),
        vec!["In the message \u{b7} 40 KB".to_owned()],
        "the row says the picture is in the message"
    );
    assert_eq!(pictures_in(composer.upcast_ref()).len(), 1);

    composer.test_remove_attachment(0);
    settle();
    assert!(
        pictures_in(composer.upcast_ref()).is_empty(),
        "the row went and the picture stayed, broken for whoever reads it"
    );
    let html = composer.draft().body.html.unwrap_or_default();
    assert!(!html.contains("cid:x1@postio.invalid"), "{html}");
    assert!(composer.draft().attachments.is_empty());
}

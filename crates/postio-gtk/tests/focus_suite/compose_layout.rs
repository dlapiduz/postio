use adw::prelude::*;
use gtk::gdk;
use postio_ui::focus_dialog;

use crate::support::{self, Fixture};

async fn composing(size: Option<(i32, i32)>) -> (postio_gtk::window::FocusWindow, adw::Dialog) {
    let fixture = Fixture::empty().await;
    fixture.file_from_ada("Budget", "x", 10).await;
    let (window, _client) = fixture.open_sized(size).await;
    support::keep(fixture);
    if size.is_some() {
        window.unmaximize();
        let asked = window.default_size();
        assert!(
            crate::settle_until(async || !window.is_maximized()
                && window.width() == asked.0
                && window.height() == asked.1)
            .await,
            "the window never came back to {asked:?}"
        );
    }
    assert!(
        crate::settle_until(async || window.composer().is_some()).await,
        "Focus mounted no composer"
    );
    support::rows_shown(&window, 1).await;
    assert!(support::deliver(&window, "c"), "nothing took c");
    assert!(
        crate::settle_until(async || window.compose_dialog().is_some()).await,
        "c opened no composer"
    );
    let dialog = window.compose_dialog().expect("the compose dialog");
    support::wait_for_dialog_opened(&window, &dialog);
    crate::settle();
    (window, dialog)
}

fn shown(root: &impl IsA<gtk::Widget>, class: &str) -> gtk::Widget {
    let widget = support::only(root, class);
    assert!(widget.is_mapped(), "{class} is not on screen");
    widget
}

fn bounds(widget: &impl IsA<gtk::Widget>, root: &impl IsA<gtk::Widget>) -> gtk::graphene::Rect {
    widget
        .compute_bounds(root)
        .expect("laid out in the same tree")
}

fn within(widget: &gtk::Widget, ancestor: &gtk::Widget) -> bool {
    widget == ancestor || widget.is_ancestor(ancestor)
}

fn caps(root: &impl IsA<gtk::Widget>) -> Vec<String> {
    support::with_class(root, "postio-keyhint")
        .into_iter()
        .chain(support::with_class(root, "postio-key"))
        .filter(gtk::Widget::is_mapped)
        .filter_map(|cap| cap.downcast::<gtk::Label>().ok())
        .map(|label| label.text().to_string())
        .collect()
}

pub fn the_header_is_detach_title_close_and_the_verbs_have_a_row_of_their_own() {
    crate::gtk_case(async {
        let (_window, dialog) = composing(None).await;
        let header = shown(&dialog, "focus-compose-header")
            .downcast::<gtk::CenterBox>()
            .expect("the header is a centre box");
        let start = header.start_widget().expect("something at the left");
        let detach = shown(&dialog, "focus-compose-detach");
        assert!(
            within(&detach, &start),
            "Detach is not at the header's left"
        );
        assert!(
            detach.has_css_class("postio-icon-button"),
            "Detach is not the shared icon button"
        );
        let centre = header.center_widget().expect("something centred");
        let title = shown(&dialog, "focus-compose-title");
        assert!(within(&title, &centre), "the title is not the centre");
        assert_eq!(
            title.downcast_ref::<gtk::Label>().map(|label| label.text()),
            Some("New message".into())
        );
        let subtitle = shown(&dialog, "focus-compose-subtitle");
        assert!(
            within(&subtitle, &centre),
            "the subtitle is not under the title"
        );
        assert!(
            crate::settle_until(async || support::texts(&subtitle)
                .iter()
                .any(|text| text.starts_with("Plain text \u{b7} 0 words")))
            .await,
            "the subtitle does not say what will be sent: {:?}",
            support::texts(&subtitle)
        );
        let end = header.end_widget().expect("something at the right");
        let close = shown(&dialog, "focus-compose-close");
        assert!(within(&close, &end), "the X is not at the header's right");
        for class in [
            "focus-compose-send",
            "focus-compose-send-later",
            "focus-compose-attach",
            "focus-compose-remind",
        ] {
            assert!(
                !within(&shown(&dialog, class), header.upcast_ref()),
                "{class} is in the header"
            );
        }
        assert!(
            caps(&header).is_empty(),
            "the header draws keycaps: {:?}",
            caps(&header)
        );
        let content = dialog.child().expect("content");
        let middle = bounds(&title, &content);
        let centre_x = middle.x() + middle.width() / 2.0;
        assert!(
            (centre_x - content.width() as f32 / 2.0).abs() <= 1.0,
            "the title's centre is at {centre_x}, the dialog's at {}",
            content.width() as f32 / 2.0
        );

        let row = shown(&dialog, "focus-compose-actions");
        assert!(
            bounds(&row, &content).y()
                >= bounds(&header, &content).y() + bounds(&header, &content).height() - 0.5,
            "the action row is not under the header"
        );
        let xs: Vec<f32> = [
            "focus-compose-send",
            "focus-compose-send-later",
            "focus-compose-attach",
            "focus-compose-remind",
        ]
        .iter()
        .map(|class| {
            let button = shown(&dialog, class);
            assert!(within(&button, &row), "{class} is not in the action row");
            bounds(&button, &content).x()
        })
        .collect();
        assert!(
            xs.windows(2).all(|pair| pair[0] < pair[1]),
            "the verbs are not Send, Send later, Attach, Remind left to right: {xs:?}"
        );
        assert!(
            support::with_class(&dialog, "focus-compose-footer")
                .iter()
                .all(|footer| !footer.is_mapped()),
            "a footer is still drawn"
        );
    });
}

pub fn send_is_the_one_primary_and_nothing_wears_the_accent() {
    crate::gtk_case(async {
        let (_window, dialog) = composing(None).await;
        let send = shown(&dialog, "focus-compose-send");
        let primaries: Vec<gtk::Widget> = support::with_class(&dialog, "postio-button-primary")
            .into_iter()
            .filter(gtk::Widget::is_mapped)
            .collect();
        assert_eq!(
            primaries,
            vec![send.clone()],
            "the primaries on screen are {:?}",
            primaries.iter().map(support::texts).collect::<Vec<_>>()
        );
        let accented: Vec<Vec<String>> = support::descendants(&dialog)
            .iter()
            .filter(|widget| widget.is_mapped() && widget.has_css_class("suggested-action"))
            .map(support::texts)
            .collect();
        assert!(accented.is_empty(), "{accented:?} wear suggested-action");
        for class in [
            "focus-compose-send-later",
            "focus-compose-attach",
            "focus-compose-remind",
        ] {
            assert!(
                !shown(&dialog, class).has_css_class("postio-button-primary"),
                "{class} is drawn as a primary"
            );
        }
    });
}

pub fn the_keycaps_are_short() {
    crate::gtk_case(async {
        let (_window, dialog) = composing(None).await;
        for (class, cap) in [
            ("focus-compose-send", "ctrl+\u{21b5}"),
            ("focus-compose-send-later", "ctrl+\u{21e7}+\u{21b5}"),
            ("focus-compose-attach", "ctrl+\u{21e7}+a"),
            ("focus-compose-remind", "ctrl+h"),
        ] {
            let button = shown(&dialog, class);
            assert!(
                crate::settle_until(async || !caps(&button).is_empty()).await,
                "{class} has no keycap"
            );
            assert_eq!(caps(&button), vec![cap.to_owned()], "{class}'s keycap");
        }
        for cap in caps(&dialog) {
            assert!(
                cap.chars().count() <= 8,
                "{cap:?} is a long keycap ({} characters)",
                cap.chars().count()
            );
        }
    });
}

fn family_drawing(label: &gtk::Label, at: usize) -> Option<String> {
    let mut runs = label.layout().iter();
    loop {
        if let Some(run) = runs.run_readonly() {
            let item = run.item();
            let start = usize::try_from(item.offset()).unwrap_or_default();
            let end = start + usize::try_from(item.length()).unwrap_or_default();
            if (start..end).contains(&at) {
                return item.analysis().font().describe().family().map(Into::into);
            }
        }
        if !runs.next_run() {
            return None;
        }
    }
}

fn family_asked(label: &gtk::Label, at: usize) -> Option<String> {
    let at = u32::try_from(at).ok()?;
    label
        .attributes()?
        .attributes()
        .into_iter()
        .filter(|attribute| attribute.type_() == gtk::pango::AttrType::Family)
        .filter(|attribute| (attribute.start_index()..attribute.end_index()).contains(&at))
        .find_map(|attribute| {
            attribute
                .downcast_ref::<gtk::pango::AttrString>()
                .map(|family| family.value().to_string())
        })
}

pub fn a_shift_in_a_keycap_is_drawn_as_an_arrow() {
    crate::gtk_case(async {
        let (_window, dialog) = composing(None).await;
        let shifted: Vec<gtk::Label> = support::with_class(&dialog, "postio-keyhint")
            .into_iter()
            .filter(gtk::Widget::is_mapped)
            .filter_map(|cap| cap.downcast::<gtk::Label>().ok())
            .filter(|cap| cap.text().contains('\u{21e7}'))
            .collect();
        assert!(
            shifted.len() >= 3,
            "too few shifted caps: {}",
            shifted.len()
        );
        for cap in shifted {
            let text = cap.text();
            let at = text.find('\u{21e7}').expect("a shift");
            assert_eq!(
                family_asked(&cap, at).as_deref(),
                Some("Adwaita Sans"),
                "the shift in {text:?} asks for no face of its own, so the cap's Adwaita Mono draws it"
            );
            assert_ne!(
                family_drawing(&cap, at).as_deref(),
                Some("Adwaita Mono"),
                "the shift in {text:?} is drawn in Adwaita Mono, whose hairline ⇧ reads as an empty box at cap size"
            );
        }
    });
}

pub fn the_field_rows_share_their_edges() {
    crate::gtk_case(async {
        let (window, dialog) = composing(None).await;
        let content = dialog.child().expect("content");
        let rows: Vec<gtk::Widget> = support::with_class(&dialog, "postio-compose-row")
            .into_iter()
            .filter(gtk::Widget::is_mapped)
            .collect();
        assert!(
            rows.len() >= 4,
            "To, From, Subject and Labels are not all on screen: {}",
            rows.len()
        );
        let column = focus_dialog::column_width(
            focus_dialog::dialog_width(window.width()),
            postio_body::treatment::Treatment::AppColours,
        ) as f32;
        let left = (content.width() as f32 - column) / 2.0;
        let mut label_xs = Vec::new();
        let mut value_xs = Vec::new();
        for row in &rows {
            let at = bounds(row, &content);
            assert!(
                (at.x() - left).abs() <= 1.0 && (at.width() - column).abs() <= 1.0,
                "{:?} runs {}..{}, not the column {left}..{}",
                support::texts(row),
                at.x(),
                at.x() + at.width(),
                left + column
            );
            let mut children = Vec::new();
            let mut child = row.first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                if widget.is_visible() {
                    children.push(widget);
                }
            }
            let label = children
                .iter()
                .find(|child| child.has_css_class("postio-compose-label"))
                .unwrap_or_else(|| panic!("{:?} has no name", support::texts(row)));
            let value = children
                .iter()
                .skip_while(|child| *child != label)
                .nth(1)
                .unwrap_or_else(|| panic!("{:?} has no value", support::texts(row)));
            label_xs.push(bounds(label, &content).x());
            value_xs.push(bounds(value, &content).x());
        }
        let same = |xs: &[f32]| xs.iter().all(|x| (x - xs[0]).abs() <= 1.0);
        assert!(same(&label_xs), "the names start at {label_xs:?}");
        assert!(same(&value_xs), "the values start at {value_xs:?}");

        for class in ["postio-compose-toolbar", "postio-compose-body"] {
            let at = bounds(&shown(&dialog, class), &content);
            assert!(
                (at.x() - left).abs() <= 1.0 && (at.x() + at.width() - left - column).abs() <= 1.0,
                "{class} runs {}..{}, not the column {left}..{}",
                at.x(),
                at.x() + at.width(),
                left + column
            );
        }
    });
}

fn css(colour: [u8; 3]) -> String {
    format!("rgb({}, {}, {})", colour[0], colour[1], colour[2])
}

fn pixel(texture: &gdk::Texture, x: i32, y: i32) -> [u8; 3] {
    let (width, height) = (texture.width(), texture.height());
    assert!(
        (0..width).contains(&x) && (0..height).contains(&y),
        "({x}, {y}) is outside the {width}x{height} picture"
    );
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = downloader.download_bytes();
    let at = y as usize * stride + x as usize * 4;
    [bytes[at], bytes[at + 1], bytes[at + 2]]
}

pub fn the_editor_is_drawn_on_the_dialogs_surface() {
    crate::gtk_case(async {
        let manager = adw::StyleManager::default();
        manager.set_color_scheme(adw::ColorScheme::ForceLight);
        let (window, dialog) = composing(None).await;
        let composer = window.composer().expect("the composer");
        let body = shown(&dialog, "postio-compose-body");
        let mut seen = Vec::new();
        for scheme in [adw::ColorScheme::ForceLight, adw::ColorScheme::ForceDark] {
            manager.set_color_scheme(scheme);
            crate::settle_for(std::time::Duration::from_millis(300)).await;
            let picture = postio_widgets::capture::texture(&dialog).expect("the dialog was drawn");
            let at = bounds(&body, &dialog);
            let middle = (at.y() + at.height() / 2.0) as i32;
            let around = pixel(&picture.texture, (at.x() - 12.0) as i32, middle);
            let inside = pixel(
                &picture.texture,
                (at.x() + at.width() - 12.0) as i32,
                middle,
            );
            assert_eq!(
                css(inside),
                css(around),
                "{scheme:?}: the body's ground is not the dialog's"
            );
            seen.push(around);
        }
        manager.set_color_scheme(adw::ColorScheme::Default);
        assert_ne!(seen[0], seen[1], "the dialog did not go dark");
        let view = composer
            .test_body_widget()
            .downcast::<gtk::TextView>()
            .expect("the body is a text view");
        let start = view.iter_location(&view.buffer().start_iter());
        let (x, _) =
            view.buffer_to_window_coords(gtk::TextWindowType::Widget, start.x(), start.y());
        assert_eq!(x, 0, "the text is inset from the column's edge");
    });
}

pub fn the_field_holding_the_keyboard_shows_it() {
    crate::gtk_case(async {
        let (window, dialog) = composing(None).await;
        let composer = window.composer().expect("the composer");
        let rows: Vec<gtk::Widget> = support::with_class(&dialog, "postio-compose-row")
            .into_iter()
            .filter(gtk::Widget::is_mapped)
            .collect();
        let (to, subject) = (&rows[0], &rows[2]);
        let edge = |row: &gtk::Widget| {
            let at = bounds(row, &dialog);
            (
                (at.x() + at.width() / 2.0) as i32,
                (at.y() + at.height()) as i32 - 1,
            )
        };
        let sample = |row: &gtk::Widget| {
            let picture = postio_widgets::capture::texture(&dialog).expect("the dialog was drawn");
            let (x, y) = edge(row);
            pixel(&picture.texture, x, y)
        };

        assert!(
            crate::settle_until(
                async || composer.focused_field() == Some(postio_widgets::composer::Field::To)
            )
            .await,
            "a new composition does not put the keyboard in To"
        );
        crate::settle_for(std::time::Duration::from_millis(300)).await;
        let (to_held, subject_idle) = (sample(to), sample(subject));
        assert_ne!(
            to_held, subject_idle,
            "To holds the keyboard and its row is drawn like Subject's, which does not"
        );

        assert!(composer.test_focus_field(postio_widgets::composer::Field::Subject));
        crate::settle_for(std::time::Duration::from_millis(300)).await;
        let (to_idle, subject_held) = (sample(to), sample(subject));
        assert_eq!(to_idle, subject_idle, "an idle row has one look");
        assert_eq!(
            to_held, subject_held,
            "the row holding the keyboard has one look"
        );
    });
}

pub fn the_close_is_the_shared_x() {
    crate::gtk_case(async {
        let (window, dialog) = composing(None).await;
        let close = shown(&dialog, "focus-compose-close");
        assert!(
            close.has_css_class("postio-close-button"),
            "the composer's close is not the shared X"
        );
        let header = shown(&dialog, "focus-compose-header");
        let right = bounds(&close, &header);
        for widget in support::descendants(&header) {
            if widget.is_mapped() && !within(&widget, &close) && !close.is_ancestor(&widget) {
                let at = bounds(&widget, &header);
                assert!(
                    at.x() + at.width() <= right.x() + 0.5 || widget.width() == 0,
                    "{} stands right of the X",
                    widget.type_().name()
                );
            }
        }
        let composer = window.composer().expect("the composer");
        composer.test_set_subject("Kept for later");
        support::click(&window, &close, 1);
        assert!(
            crate::settle_until(async || window.compose_dialog().is_none()).await,
            "the X did not close the composer"
        );
    });
}

pub fn the_dialog_follows_the_message_dialogs_size_rule() {
    crate::gtk_case(async {
        let (window, dialog) = composing(Some((1024, 700))).await;
        let want = (
            focus_dialog::dialog_width(window.width()),
            focus_dialog::dialog_height(window.height()),
        );
        let content = dialog.child().expect("content");
        assert!(
            crate::settle_until(async || (content.width(), content.height()) == want).await,
            "the composer is {}x{} in a {}x{} window, not {want:?}",
            content.width(),
            content.height(),
            window.width(),
            window.height()
        );
        let row = shown(&dialog, "focus-compose-actions");
        let fits = |when: &str| {
            let (_, natural, _, _) = row.measure(gtk::Orientation::Horizontal, -1);
            assert!(
                natural <= want.0,
                "{when}, the action row wants {natural}px in a {}px dialog: {:?}",
                want.0,
                support::texts(&row)
            );
        };
        fits("with no reminder");
        let composer = window.composer().expect("the composer");
        composer.set_remind_at(Some(
            jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 3),
        ));
        crate::settle();
        fits("with a reminder chosen");
        assert_eq!(
            (content.width(), content.height()),
            want,
            "the reminder's day widened the dialog"
        );
    });
}

/// The composer is the reader's column at every width, not a width of its own (the Mac composer
/// once capped its body at 720pt, #1896).
async fn column_is_the_readers_at(size: Option<(i32, i32)>) {
    let (window, dialog) = composing(size).await;
    let content = dialog.child().expect("content");
    let wide = focus_dialog::dialog_width(window.width());
    let column = focus_dialog::column_width(wide, postio_body::treatment::Treatment::AppColours);
    let at = (window.width(), window.height());
    assert!(
        crate::settle_until(async || content.width() == wide).await,
        "{at:?}: the dialog is {}px, not {wide}",
        content.width()
    );
    for class in ["postio-compose-body", "postio-compose-toolbar"] {
        let widget = shown(&dialog, class);
        assert!(
            crate::settle_until(
                async || (bounds(&widget, &content).width() - column as f32).abs() <= 1.0
            )
            .await,
            "{at:?}: {class} is {}px, the reader's column is {column}px",
            bounds(&widget, &content).width()
        );
    }
    for row in support::with_class(&dialog, "postio-compose-row")
        .into_iter()
        .filter(gtk::Widget::is_mapped)
    {
        let width = bounds(&row, &content).width();
        assert!(
            (width - column as f32).abs() <= 1.0,
            "{at:?}: {:?} is {width}px, the reader's column is {column}px",
            support::texts(&row)
        );
    }
}

pub fn the_composer_column_is_the_readers_at_900() {
    crate::gtk_case(async {
        column_is_the_readers_at(Some((900, 700))).await;
    });
}

pub fn the_composer_column_is_the_readers_at_the_screens_width() {
    crate::gtk_case(async {
        column_is_the_readers_at(None).await;
    });
}

pub fn the_composer_column_is_the_readers_at_1024() {
    crate::gtk_case(async {
        column_is_the_readers_at(Some((1024, 700))).await;
    });
}

pub fn a_reply_keeps_its_frame_as_the_has_action_toggle_comes_and_goes() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Budget", "x", 10).await;
        let (window, _client) = fixture.open().await;
        support::keep(fixture);
        assert!(
            crate::settle_until(async || window.composer().is_some()).await,
            "Focus mounted no composer"
        );
        support::rows_shown(&window, 1).await;
        let chrome = window.chrome().expect("the chrome");
        assert!(
            crate::settle_until(async || chrome.has_action_shown()).await,
            "the inbox strip never showed Has action"
        );
        assert!(support::deliver(&window, "r"), "nothing took r");
        assert!(
            crate::settle_until(async || window.compose_dialog().is_some()).await,
            "r opened no reply"
        );
        let dialog = window.compose_dialog().expect("the reply dialog");
        support::wait_for_dialog_opened(&window, &dialog);
        let content = dialog.child().expect("content");
        let frame = || {
            let drawn = bounds(&content, &window);
            focus_dialog::frame_said(
                (window.width(), window.height()),
                (drawn.x(), drawn.y(), drawn.width(), drawn.height()),
            )
        };
        for shown in [true, false, true] {
            chrome.show_has_action(shown);
            crate::settle();
            assert_eq!(frame(), "framed", "with the toggle shown: {shown}");
        }
    });
}

pub fn a_long_body_scrolls_under_the_bars_with_the_caret_in_view() {
    crate::gtk_case(async {
        let (window, dialog) = composing(Some((1024, 700))).await;
        let tall = focus_dialog::dialog_height(window.height());
        let content = dialog.child().expect("content");
        let composer = window.composer().expect("the composer");
        composer.test_body_widget().grab_focus();
        crate::settle();
        let lines: Vec<String> = (1..=120).map(|n| format!("Line {n}")).collect();
        composer.test_set_body(&lines.join("\n"));
        composer.test_caret_to_end();
        crate::settle();

        assert!(
            crate::settle_until(async || content.height() == tall).await,
            "a long body grew the composer to {}px in a {}px window, past its {tall}px",
            content.height(),
            window.height()
        );
        let actions = shown(&dialog, "focus-compose-actions");
        assert!(
            bounds(&actions, &content).y() >= 0.0,
            "the verbs scrolled away with the body"
        );
        let body = composer
            .test_body_widget()
            .downcast::<gtk::TextView>()
            .expect("the native body");
        let buffer = body.buffer();
        let caret = body.iter_location(&buffer.iter_at_mark(&buffer.get_insert()));
        let (x, y) =
            body.buffer_to_window_coords(gtk::TextWindowType::Widget, caret.x(), caret.y());
        let shown_at = content.height() as f32;
        let caret_top = || {
            body.compute_point(&content, &gtk::graphene::Point::new(x as f32, y as f32))
                .map_or(-1.0, |point| point.y())
        };
        let in_view = crate::settle_until(async || {
            let top = caret_top();
            top >= 0.0 && top + caret.height() as f32 <= shown_at
        })
        .await;
        assert!(
            in_view,
            "the caret's line is at {}px to {}px, outside the {shown_at}px the dialog shows",
            caret_top(),
            caret_top() + caret.height() as f32
        );
    });
}

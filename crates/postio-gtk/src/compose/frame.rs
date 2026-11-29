//! The frame around the composer: header bar, action row (Send first) and Labels row. Every control
//! calls one of the composer's verbs, and every key shown is read from the keymap in force.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use chrono::{DateTime, Utc};
use gtk::{gio, glib};
use postio_core::{CommandId, Keymap};
use postio_model::{Draft, DraftKind, Label, LabelId};
use postio_ui::compose::{remind_meaning, remind_words, saved_at, subtitle, summary, title};
use postio_ui::focus_dialog;
use postio_ui::hints;
use postio_widgets::composer::Composer;
use postio_widgets::widgets::keyhint;
use postio_widgets::widgets::space::{S2, S4};
use postio_widgets::widgets::{Kind, Size};

/// The key that carries a modifier, since a bare letter is typed in the composer (`mod+h` is the
/// composer's key for `h`).
fn composer_key(keymap: &Keymap, command: CommandId) -> Option<String> {
    let bindings = keymap.bindings(command);
    bindings
        .iter()
        .find(|binding| binding.contains('+'))
        .or_else(|| bindings.first())
        .cloned()
}

pub struct Frame {
    pub header: gtk::CenterBox,
    pub actions: gtk::Box,
    pub labels_row: gtk::Box,
    close: gtk::Button,
    title: gtk::Label,
    subtitle: gtk::Label,
    summary: RefCell<String>,
    note: RefCell<String>,
    detach: gtk::Button,
    send_later: gtk::Button,
    send_later_menu: gtk::PopoverMenu,
    send: gtk::Button,
    labels: gtk::Box,
    from_thread: gtk::Label,
    attach: gtk::Button,
    pub remind: gtk::Button,
    remind_key: RefCell<Option<String>>,
    remind_at: Cell<Option<DateTime<Utc>>>,
    known: RefCell<HashMap<LabelId, Label>>,
    thread_labels: Cell<bool>,
}

impl Frame {
    pub fn new(composer: &Composer, keymap: &Keymap) -> Rc<Self> {
        let close = postio_widgets::widgets::close_button();
        close.add_css_class("focus-compose-close");
        let title = gtk::Label::new(Some(title(DraftKind::New)));
        title.add_css_class("focus-compose-title");
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        title.set_ellipsize(pango::EllipsizeMode::End);
        let subtitle = gtk::Label::new(None);
        subtitle.add_css_class("focus-compose-subtitle");
        subtitle.set_accessible_role(gtk::AccessibleRole::Status);
        subtitle.set_ellipsize(pango::EllipsizeMode::End);
        let heading = gtk::Box::new(gtk::Orientation::Vertical, 0);
        heading.add_css_class("focus-compose-heading");
        heading.append(&title);
        heading.append(&subtitle);

        let detach = postio_widgets::widgets::icon_button(
            "window-new-symbolic",
            "Write in a window of its own",
        );
        detach.add_css_class("focus-compose-detach");

        for widget in [
            detach.upcast_ref::<gtk::Widget>(),
            heading.upcast_ref(),
            close.upcast_ref(),
        ] {
            widget.set_valign(gtk::Align::Center);
        }
        let header = gtk::CenterBox::new();
        header.add_css_class("focus-compose-header");
        header.set_start_widget(Some(&detach));
        header.set_center_widget(Some(&heading));
        header.set_end_widget(Some(&close));

        // A button with a menu hung on it rather than a `GtkMenuButton`, whose own nodes the button
        // sheet never reaches.
        let send = gtk::Button::new();
        postio_widgets::widgets::button::style(&send, Kind::Primary, Size::Regular);
        send.add_css_class("focus-compose-send");
        let send_later = gtk::Button::new();
        postio_widgets::widgets::button::style(&send_later, Kind::Ghost, Size::Regular);
        send_later.add_css_class("focus-compose-send-later");
        let send_later_menu = gtk::PopoverMenu::from_model(None::<&gio::MenuModel>);
        send_later_menu.set_parent(&send_later);
        send_later_menu.set_has_arrow(false);
        send_later.connect_destroy({
            let menu = send_later_menu.clone();
            move |_| menu.unparent()
        });
        let attach = gtk::Button::new();
        postio_widgets::widgets::button::style(&attach, Kind::Ghost, Size::Regular);
        attach.add_css_class("focus-compose-attach");
        let remind = gtk::Button::new();
        postio_widgets::widgets::button::style(&remind, Kind::Ghost, Size::Regular);
        remind.add_css_class("focus-compose-remind");
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        actions.add_css_class("focus-compose-actions");
        for button in [&send, &send_later, &attach, &remind] {
            button.set_valign(gtk::Align::Center);
            actions.append(button);
        }

        let labels_row = gtk::Box::new(gtk::Orientation::Horizontal, S4);
        labels_row.add_css_class("postio-compose-row");
        labels_row.add_css_class("focus-compose-labels");
        let name = gtk::Label::new(Some("Labels"));
        name.add_css_class("postio-compose-label");
        name.set_xalign(0.0);
        name.set_width_chars(8);
        name.set_accessible_role(gtk::AccessibleRole::Presentation);
        let labels = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        labels.set_hexpand(true);
        labels.update_property(&[gtk::accessible::Property::Label("Labels")]);
        let from_thread = gtk::Label::new(Some("from the thread"));
        from_thread.add_css_class("dim-label");
        from_thread.set_visible(false);
        labels_row.append(&name);
        labels_row.append(&labels);
        labels_row.append(&from_thread);

        let frame = Rc::new(Frame {
            header,
            actions,
            labels_row,
            close,
            title,
            subtitle,
            summary: RefCell::default(),
            note: RefCell::default(),
            detach,
            send_later,
            send_later_menu,
            send,
            labels,
            from_thread,
            attach,
            remind,
            remind_key: RefCell::default(),
            remind_at: Cell::default(),
            known: RefCell::default(),
            thread_labels: Cell::new(false),
        });
        frame.set_keymap(keymap);
        frame.wire(composer);
        frame
    }

    fn wire(self: &Rc<Self>, composer: &Composer) {
        self.close.connect_clicked(glib::clone!(
            #[weak]
            composer,
            move |_| composer.dispatch(CommandId::Back)
        ));
        self.send.connect_clicked(glib::clone!(
            #[weak]
            composer,
            move |_| composer.send()
        ));
        self.attach.connect_clicked(glib::clone!(
            #[weak]
            composer,
            move |_| composer.dispatch(CommandId::AttachFile)
        ));
        self.detach.connect_clicked(glib::clone!(
            #[weak]
            composer,
            move |_| composer.dispatch(CommandId::DetachComposer)
        ));

        // Rebuilt as the menu opens: the presets are relative to the moment it does.
        let frame = Rc::downgrade(self);
        self.send_later.connect_clicked(move |_| {
            if let Some(frame) = frame.upgrade() {
                frame.pop_send_later();
            }
        });
        let actions = gio::SimpleActionGroup::new();
        let choose = gio::SimpleAction::new("choose", Some(glib::VariantTy::INT64));
        choose.connect_activate(glib::clone!(
            #[weak]
            composer,
            move |_, parameter| {
                if let Some(when) = parameter
                    .and_then(|value| value.get::<i64>())
                    .and_then(DateTime::<Utc>::from_timestamp_millis)
                {
                    composer.send_later(postio_model::chrono_bridge::to_timestamp(when));
                }
            }
        ));
        actions.add_action(&choose);
        self.send_later
            .insert_action_group("focus-send-later", Some(&actions));

        let frame = Rc::downgrade(self);
        composer.connect_changed(move |draft| {
            if let Some(frame) = frame.upgrade() {
                frame.follow(draft);
            }
        });
        let frame = Rc::downgrade(self);
        let weak = composer.downgrade();
        composer.connect_opened(move || {
            if let (Some(frame), Some(composer)) = (frame.upgrade(), weak.upgrade()) {
                frame.thread_labels.set(false);
                frame.note.replace(String::new());
                frame.follow(&composer.draft());
                frame.draw_labels(&composer);
            }
        });
    }

    pub fn set_keymap(&self, keymap: &Keymap) {
        let key = |command| hints::key(keymap, command).map(|key| hints::short(&key));
        self.send
            .set_child(Some(&labelled("Send", key(CommandId::Send).as_deref())));
        let later = labelled("Send later", key(CommandId::ScheduleSend).as_deref());
        if let Some(later) = later.downcast_ref::<gtk::Box>() {
            let arrow = gtk::Image::from_icon_name("pan-down-symbolic");
            arrow.set_accessible_role(gtk::AccessibleRole::Presentation);
            later.append(&arrow);
        }
        self.send_later.set_child(Some(&later));
        self.attach.set_child(Some(&labelled(
            "Attach",
            key(CommandId::AttachFile).as_deref(),
        )));
        self.remind_key.replace(
            composer_key(keymap, CommandId::RemindIfNoReply).map(|key| hints::short(&key)),
        );
        self.draw_remind(self.remind_at.get());
        self.detach
            .set_tooltip_text(Some(&match key(CommandId::DetachComposer) {
                Some(key) => format!("Write in a window of its own ({key})"),
                None => "Write in a window of its own".to_owned(),
            }));
    }

    fn draw_remind(&self, at: Option<DateTime<Utc>>) {
        self.remind_at.set(at);
        self.remind.set_child(Some(&labelled(
            &remind_words(at.map(postio_model::chrono_bridge::to_timestamp)),
            self.remind_key.borrow().as_deref(),
        )));
        let meaning = remind_meaning(at.map(postio_model::chrono_bridge::to_timestamp));
        self.remind.set_tooltip_text(Some(&meaning));
        self.remind
            .update_property(&[gtk::accessible::Property::Label(&meaning)]);
    }

    fn follow(&self, draft: &Draft) {
        self.title.set_text(title(draft.kind));
        self.summary.replace(summary(draft));
        self.draw_subtitle();
        self.draw_remind(
            draft
                .remind_at
                .map(postio_model::chrono_bridge::from_timestamp),
        );
    }

    pub fn saved(&self, at: DateTime<Utc>) {
        self.note
            .replace(saved_at(postio_model::chrono_bridge::to_timestamp(at)));
        self.draw_subtitle();
    }

    pub fn note(&self, note: &str) {
        self.note.replace(note.to_owned());
        self.draw_subtitle();
    }

    fn draw_subtitle(&self) {
        self.subtitle
            .set_text(&subtitle(&self.summary.borrow(), &self.note.borrow()));
    }

    pub fn pop_send_later(&self) {
        let menu = gio::Menu::new();
        for (label, when) in
            postio_ui::schedule::schedule_presets(postio_model::chrono_bridge::to_system_zoned(
                postio_model::chrono_bridge::from_zoned(&postio_ui::clock::now()),
            ))
        {
            let item = gio::MenuItem::new(Some(label), None);
            item.set_action_and_target_value(
                Some("focus-send-later.choose"),
                Some(
                    &postio_model::chrono_bridge::from_zoned(&when)
                        .with_timezone(&Utc)
                        .timestamp_millis()
                        .to_variant(),
                ),
            );
            menu.append_item(&item);
        }
        self.send_later_menu.set_menu_model(Some(&menu));
        self.send_later_menu.popup();
    }

    pub fn know(&self, labels: impl IntoIterator<Item = Label>) {
        let mut known = self.known.borrow_mut();
        for label in labels {
            known.insert(label.id, label);
        }
    }

    pub fn knows_all(&self, composer: &Composer) -> bool {
        let known = self.known.borrow();
        composer.labels().iter().all(|id| known.contains_key(id))
    }

    pub fn from_the_thread(self: &Rc<Self>, composer: &Composer) {
        self.thread_labels.set(!composer.labels().is_empty());
        self.draw_labels(composer);
    }

    pub fn draw_labels(self: &Rc<Self>, composer: &Composer) {
        while let Some(child) = self.labels.first_child() {
            self.labels.remove(&child);
        }
        let known = self.known.borrow();
        let chosen = composer.labels();
        for id in &chosen {
            let Some(label) = known.get(id) else {
                continue;
            };
            let chip = gtk::Box::new(gtk::Orientation::Horizontal, S2);
            chip.add_css_class("postio-chip");
            chip.add_css_class("focus-compose-label-chip");
            let name = gtk::Label::new(Some(&label.name));
            name.add_css_class("heading");
            let spoken = format!("Remove the label {}", label.name);
            let remove = postio_widgets::widgets::icon_button("window-close-symbolic", &spoken);
            remove.add_css_class("circular");
            let id = *id;
            let frame = Rc::downgrade(self);
            remove.connect_clicked(glib::clone!(
                #[weak]
                composer,
                move |_| {
                    let kept: Vec<LabelId> = composer
                        .labels()
                        .into_iter()
                        .filter(|label| *label != id)
                        .collect();
                    composer.set_labels(kept);
                    if let Some(frame) = frame.upgrade() {
                        frame.thread_labels.set(false);
                        frame.draw_labels(&composer);
                    }
                }
            ));
            chip.append(&name);
            chip.append(&remove);
            self.labels.append(&chip);
        }
        self.from_thread
            .set_visible(self.thread_labels.get() && !chosen.is_empty());
    }

    pub fn commands() -> [CommandId; 6] {
        [
            CommandId::Back,
            CommandId::Send,
            CommandId::ScheduleSend,
            CommandId::AttachFile,
            CommandId::DetachComposer,
            CommandId::RemindIfNoReply,
        ]
    }
}

fn labelled(text: &str, key: Option<&str>) -> gtk::Widget {
    let widget = keyhint::labelled(text, key);
    if let Some(row) = widget.downcast_ref::<gtk::Box>() {
        row.set_spacing(focus_dialog::KEYCAP_GAP);
    }
    widget
}

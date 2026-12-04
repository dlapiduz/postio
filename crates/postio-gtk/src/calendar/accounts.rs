use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use postio_core::CommandId;
use postio_focus::Input;
use postio_ui::calendar::accounts::{AddAccountView, OfferField};
use postio_widgets::widgets::button::{Kind, Size, style};
use postio_widgets::widgets::space::{S1, S2, S3};

use crate::list::Feed;

pub struct AccountsCard {
    card: gtk::Box,
    title: gtk::Label,
    lede: gtk::Label,
    rows: gtk::Box,
    form: gtk::Grid,
    syncs: gtk::Label,
    error: gtk::Label,
    footer: gtk::Label,
    connect: gtk::Button,
    cancel: gtk::Button,
    entries: RefCell<Vec<(OfferField, gtk::Entry)>>,
    echo: Rc<Cell<bool>>,
    feed: Feed,
    shown: RefCell<Option<AddAccountView>>,
}

fn words(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

fn clear(container: &impl IsA<gtk::Widget>) {
    while let Some(child) = container.as_ref().first_child() {
        child.unparent();
    }
}

impl AccountsCard {
    pub fn new(feed: &Feed, act: Rc<dyn Fn(CommandId)>) -> Rc<Self> {
        let card = gtk::Box::new(gtk::Orientation::Vertical, S3);
        card.add_css_class("focus-calendar-card");
        card.add_css_class("focus-calendar-accounts");
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        card.set_accessible_role(gtk::AccessibleRole::Dialog);
        card.set_focusable(true);
        card.set_visible(false);

        let title = words("", "focus-calendar-card-title");
        title.set_hexpand(true);
        let close = postio_widgets::widgets::button::close_button();
        close.set_valign(gtk::Align::Start);
        let back = Rc::clone(&act);
        close.connect_clicked(move |_| back(CommandId::Back));
        let header = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        header.append(&title);
        header.append(&close);
        card.append(&header);
        let lede = words("", "dim-label");
        card.append(&lede);

        let rows = gtk::Box::new(gtk::Orientation::Vertical, 0);
        rows.add_css_class("focus-calendar-accounts-rows");
        rows.set_accessible_role(gtk::AccessibleRole::List);
        card.append(&rows);

        let form = gtk::Grid::new();
        form.set_row_spacing(S1 as u32);
        form.set_column_spacing(S3 as u32);
        card.append(&form);
        let syncs = words("", "focus-calendar-card-line");
        card.append(&syncs);
        let error = words("", "error");
        error.set_accessible_role(gtk::AccessibleRole::Alert);
        card.append(&error);

        let footer = words("", "dim-label");
        footer.set_hexpand(true);
        footer.set_valign(gtk::Align::Center);
        let cancel = gtk::Button::new();
        style(&cancel, Kind::Secondary, Size::Regular);
        let back = Rc::clone(&act);
        cancel.connect_clicked(move |_| back(CommandId::Back));
        let connect = gtk::Button::new();
        style(&connect, Kind::Primary, Size::Regular);
        connect.set_widget_name("calendar-accounts-connect");
        let pressed = feed.clone();
        connect.connect_clicked(move |_| pressed.input(Input::CalendarAccountConnect));
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        actions.append(&footer);
        actions.append(&cancel);
        actions.append(&connect);
        card.append(&actions);

        let keys_the_entries_would_eat = gtk::EventControllerKey::new();
        keys_the_entries_would_eat.connect_key_pressed(move |_, key, _, state| {
            if !state.is_empty() {
                return gtk::glib::Propagation::Proceed;
            }
            match key {
                gtk::gdk::Key::Escape => act(CommandId::Back),
                gtk::gdk::Key::Down => act(CommandId::NextMessage),
                gtk::gdk::Key::Up => act(CommandId::PrevMessage),
                _ => return gtk::glib::Propagation::Proceed,
            }
            gtk::glib::Propagation::Stop
        });
        keys_the_entries_would_eat.set_propagation_phase(gtk::PropagationPhase::Capture);
        card.add_controller(keys_the_entries_would_eat);

        Rc::new(AccountsCard {
            card,
            title,
            lede,
            rows,
            form,
            syncs,
            error,
            footer,
            connect,
            cancel,
            entries: RefCell::new(Vec::new()),
            echo: Rc::new(Cell::new(false)),
            feed: feed.clone(),
            shown: RefCell::new(None),
        })
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.card
    }

    pub fn is_open(&self) -> bool {
        self.shown.borrow().is_some()
    }

    pub fn shown(&self) -> Option<AddAccountView> {
        self.shown.borrow().clone()
    }

    pub fn show(&self, view: Option<&AddAccountView>) {
        let was = self.shown.replace(view.cloned());
        let Some(view) = view else {
            self.card.set_visible(false);
            return;
        };
        self.title.set_text(&view.title);
        self.card
            .update_property(&[gtk::accessible::Property::Label(&view.title)]);
        self.lede.set_text(&view.lede);
        self.draw_rows(view);
        let kinds = |view: &AddAccountView| {
            (
                view.selected,
                view.fields
                    .iter()
                    .map(|field| field.field)
                    .collect::<Vec<_>>(),
            )
        };
        let same_form = was.as_ref().is_some_and(|was| kinds(was) == kinds(view));
        if !same_form {
            self.draw_form(view);
        }
        for (_, entry) in self.entries.borrow().iter() {
            entry.set_sensitive(!view.busy);
        }
        self.syncs.set_visible(view.syncs.is_some());
        self.syncs.set_text(
            &view
                .syncs
                .as_deref()
                .map_or_else(String::new, |syncs| format!("What syncs: {syncs}")),
        );
        self.error.set_visible(view.error.is_some());
        self.error
            .set_text(view.error.as_deref().unwrap_or_default());
        self.footer.set_text(&view.footer);
        self.connect.set_visible(view.connect.is_some());
        self.connect.set_sensitive(!view.busy);
        if let Some(label) = &view.connect {
            let said = if view.busy {
                "Connecting\u{2026}"
            } else {
                label.as_str()
            };
            self.connect
                .set_child(Some(&postio_widgets::widgets::keyhint::labelled(
                    said,
                    view.connect_key.as_deref(),
                )));
        }
        self.cancel
            .set_child(Some(&postio_widgets::widgets::keyhint::labelled(
                "Cancel",
                view.cancel_key.as_deref(),
            )));
        self.card.set_visible(true);
        if was.is_none() || !same_form {
            match self.entries.borrow().first() {
                Some((_, entry)) => {
                    entry.grab_focus();
                }
                None => {
                    self.card.grab_focus();
                }
            }
        }
    }

    fn draw_rows(&self, view: &AddAccountView) {
        clear(&self.rows);
        for (at, row) in view.rows.iter().enumerate() {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, S3);
            line.add_css_class("focus-calendar-accounts-row");
            if at == view.selected {
                line.add_css_class("focus-calendar-accounts-selected");
            }
            line.set_accessible_role(gtk::AccessibleRole::ListItem);
            line.update_property(&[gtk::accessible::Property::Label(&row.title)]);
            let badge = gtk::Label::new(Some(&row.badge));
            badge.add_css_class("focus-calendar-accounts-badge");
            badge.set_valign(gtk::Align::Center);
            line.append(&badge);
            let said = gtk::Box::new(gtk::Orientation::Vertical, 0);
            said.set_hexpand(true);
            said.append(&words(&row.title, "focus-calendar-accounts-title"));
            said.append(&words(&row.detail, "dim-label"));
            line.append(&said);
            if !row.said.is_empty() {
                let state = gtk::Label::new(Some(&row.said));
                state.add_css_class("dim-label");
                state.set_valign(gtk::Align::Center);
                line.append(&state);
            }
            if let Some(action) = row.action {
                let button = gtk::Button::with_label(action.label());
                style(&button, Kind::Secondary, Size::Small);
                button.set_valign(gtk::Align::Center);
                button.set_widget_name(&format!("calendar-accounts-row:{at}"));
                let feed = self.feed.clone();
                button.connect_clicked(move |_| feed.input(Input::CalendarAccountAction(action)));
                line.append(&button);
            }
            let click = gtk::GestureClick::new();
            let feed = self.feed.clone();
            click.connect_released(move |_, _, _, _| feed.input(Input::CalendarAccountPicked(at)));
            line.add_controller(click);
            self.rows.append(&line);
        }
    }

    fn draw_form(&self, view: &AddAccountView) {
        clear(&self.form);
        let mut entries = Vec::new();
        self.echo.set(true);
        for (row, field) in view.fields.iter().enumerate() {
            let at = i32::try_from(row * 2).unwrap_or(i32::MAX);
            let label = gtk::Label::new(Some(&field.label));
            label.set_xalign(1.0);
            label.add_css_class("dim-label");
            let entry = gtk::Entry::new();
            entry.set_hexpand(true);
            entry.set_width_chars(32);
            entry.set_text(&field.value);
            entry.set_placeholder_text(Some(&field.placeholder));
            if field.field == OfferField::Password {
                entry.set_visibility(false);
                entry.set_input_purpose(gtk::InputPurpose::Password);
            }
            label.set_mnemonic_widget(Some(&entry));
            entry.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
            let (feed, echo, kind) = (self.feed.clone(), Rc::clone(&self.echo), field.field);
            entry.connect_changed(move |entry| {
                if !echo.get() {
                    feed.input(Input::CalendarAccountTyped {
                        field: kind,
                        text: entry.text().to_string(),
                    });
                }
            });
            let pressed = self.feed.clone();
            entry.connect_activate(move |_| pressed.input(Input::CalendarAccountConnect));
            self.form.attach(&label, 0, at, 1, 1);
            self.form.attach(&entry, 1, at, 1, 1);
            if let Some(help) = &field.help {
                let help = words(help, "dim-label");
                help.add_css_class("caption");
                self.form.attach(&help, 1, at + 1, 1, 1);
            }
            entries.push((field.field, entry));
        }
        self.echo.set(false);
        self.entries.replace(entries);
    }

    pub fn type_into(&self, field: OfferField, text: &str) {
        if let Some((_, entry)) = self
            .entries
            .borrow()
            .iter()
            .find(|(each, _)| *each == field)
        {
            entry.set_text(text);
        }
    }

    pub fn press_connect(&self) {
        self.connect.emit_clicked();
    }

    pub fn texts(&self) -> Vec<String> {
        let mut texts = Vec::new();
        let mut stack = vec![self.card.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = stack.pop() {
            if !widget.is_visible() {
                continue;
            }
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                texts.push(label.text().to_string());
            }
            let mut child = widget.last_child();
            while let Some(each) = child {
                child = each.prev_sibling();
                stack.push(each);
            }
        }
        texts
    }
}

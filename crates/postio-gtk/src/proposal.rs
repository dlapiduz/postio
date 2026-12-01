//! A cleanup proposal's review over the list (`g p`, ADR 0010): drawn whole from the controller's
//! `ReviewView`, its buttons running the same commands as its keys.

use std::rc::Rc;

use adw::prelude::*;
use postio_core::CommandId;
use postio_ui::proposal::ReviewView;
use postio_widgets::widgets::keyhint::{self, KeyLine};
use postio_widgets::widgets::space::{S1, S2, S3};
use postio_widgets::widgets::{Kind, Size, button};

pub const DIALOG_NAME: &str = "focus-proposal";

const WIDTH: i32 = 560;

pub struct ProposalDialog {
    dialog: adw::Dialog,
    headline: std::cell::RefCell<String>,
    later: std::cell::RefCell<Option<gtk::Button>>,
    body: gtk::Box,
    run: Rc<dyn Fn(CommandId)>,
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

fn clear(holder: &gtk::Box) {
    while let Some(child) = holder.first_child() {
        holder.remove(&child);
    }
}

impl ProposalDialog {
    pub fn new(run: impl Fn(CommandId) + 'static) -> Self {
        let body = gtk::Box::new(gtk::Orientation::Vertical, S3);
        body.add_css_class("focus-proposal");
        let dialog = adw::Dialog::builder()
            .content_width(WIDTH)
            .child(&body)
            .build();
        dialog.set_widget_name(DIALOG_NAME);
        ProposalDialog {
            dialog,
            headline: std::cell::RefCell::default(),
            later: std::cell::RefCell::default(),
            body,
            run: Rc::new(run),
        }
    }

    pub fn dialog(&self) -> &adw::Dialog {
        &self.dialog
    }

    pub fn show(&self, view: &ReviewView) {
        clear(&self.body);
        self.headline.replace(
            view.empty
                .as_ref()
                .map_or_else(|| view.count.clone(), |(line, _)| line.clone()),
        );
        self.dialog.set_title(&view.title);
        self.body
            .append(&label(&view.title, "focus-proposal-title"));
        self.body.append(&{
            let subtitle = label(view.subtitle, "focus-proposal-subtitle");
            subtitle.add_css_class("dim-label");
            subtitle
        });
        if let Some((line, why)) = &view.empty {
            self.body.append(&label(line, "focus-proposal-count"));
            let why = label(why, "focus-proposal-why");
            why.add_css_class("dim-label");
            self.body.append(&why);
        } else {
            self.body
                .append(&label(&view.count, "focus-proposal-count"));
            for line in view.moved.iter().chain(&view.range) {
                let line = label(line, "focus-proposal-line");
                line.add_css_class("dim-label");
                self.body.append(&line);
            }
            for warning in &view.warnings {
                self.body.append(&label(warning, "focus-proposal-warning"));
            }
            if !view.senders.is_empty() {
                self.body
                    .append(&label("Senders", "focus-proposal-heading"));
                for sender in &view.senders {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
                    row.add_css_class("focus-proposal-sender");
                    let address = label(&sender.address, "focus-proposal-address");
                    address.set_hexpand(true);
                    row.append(&address);
                    row.append(&label(&sender.count, "focus-proposal-number"));
                    self.body.append(&row);
                }
            }
            if !view.samples.is_empty() {
                self.body
                    .append(&label("Among them", "focus-proposal-heading"));
                for sample in &view.samples {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
                    row.add_css_class("focus-proposal-sample");
                    let from = label(&sample.from, "focus-proposal-from");
                    from.set_wrap(false);
                    from.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    from.set_width_chars(16);
                    from.set_max_width_chars(16);
                    let subject = label(&sample.subject, "focus-proposal-subject");
                    subject.set_wrap(false);
                    subject.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    subject.set_hexpand(true);
                    row.append(&from);
                    row.append(&subject);
                    row.append(&label(&sample.when, "focus-proposal-number"));
                    self.body.append(&row);
                }
            }
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, S1);
        buttons.add_css_class("focus-proposal-buttons");
        buttons.set_halign(gtk::Align::End);
        for choice in &view.buttons {
            let control = gtk::Button::new();
            button::style(
                &control,
                match choice.command {
                    CommandId::AcceptProposal => Kind::Destructive,
                    CommandId::DismissProposal => Kind::Secondary,
                    _ => Kind::Ghost,
                },
                Size::Regular,
            );
            keyhint::dress(&control, &choice.label, choice.key.as_deref());
            let (run, command) = (Rc::clone(&self.run), choice.command);
            control.connect_clicked(move |_| run(command));
            buttons.append(&control);
            if command == CommandId::Back {
                self.later.replace(Some(control.clone()));
            }
        }
        self.body.append(&buttons);
        let footer = KeyLine::new("focus-proposal-footer");
        footer.set(&view.footer);
        self.body.append(footer.widget());
    }

    /// Return presses the focused button, and it must never be the delete.
    pub fn focus_later(&self) {
        if let Some(later) = self.later.borrow().as_ref() {
            self.dialog.set_focus(Some(later));
        }
    }

    /// The count, or the line said in its place.
    pub fn headline(&self) -> String {
        self.headline.borrow().clone()
    }

    /// Every line shown, top to bottom.
    pub fn texts(&self) -> Vec<String> {
        let mut said = Vec::new();
        let mut stack = vec![self.body.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = stack.pop() {
            if let Some(label) = widget.downcast_ref::<gtk::Label>()
                && !label.text().is_empty()
            {
                said.push(label.text().to_string());
            }
            let mut children = Vec::new();
            let mut child = widget.first_child();
            while let Some(next) = child {
                child = next.next_sibling();
                children.push(next);
            }
            stack.extend(children.into_iter().rev());
        }
        said
    }
}

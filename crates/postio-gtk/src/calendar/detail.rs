use std::rc::Rc;

use gtk::prelude::*;
use postio_ui::calendar::detail::{DetailPanel, InvitationPopover, PersonRow, Verb, WhereRow};
use postio_widgets::widgets::keycap::KeycapButton;
use postio_widgets::widgets::space::{S1, S2, S3};

use super::grid::{Act, clear, dot, label};

fn wrapped(text: &str, class: &str) -> gtk::Label {
    let shown = label(text, class);
    shown.set_ellipsize(gtk::pango::EllipsizeMode::None);
    shown.set_wrap(true);
    shown.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    shown
}

fn heading(text: &str) -> gtk::Label {
    let shown = label(text, "focus-grid-detail-heading");
    shown.set_margin_top(S3);
    shown
}

fn verbs(verbs: &[Verb], act: &Act) -> gtk::FlowBox {
    let row = gtk::FlowBox::new();
    row.set_selection_mode(gtk::SelectionMode::None);
    row.set_max_children_per_line(8);
    row.set_column_spacing(S2 as u32);
    row.set_row_spacing(S2 as u32);
    row.set_can_focus(false);
    row.add_css_class("focus-grid-detail-verbs");
    for verb in verbs {
        let button = KeycapButton::new(
            Some(verb.command),
            &verb.label,
            "focus-grid-detail-verb",
            verb.primary,
        );
        button.set_key(verb.key.as_deref());
        let (act, command) = (Rc::clone(act), verb.command);
        button.connect_clicked(move || act(command));
        button.widget().set_halign(gtk::Align::Start);
        row.append(&button.widget());
    }
    let mut child = row.first_child();
    while let Some(slot) = child {
        slot.set_can_focus(false);
        child = slot.next_sibling();
    }
    row
}

fn person(row: &PersonRow) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, S2);
    let avatar = gtk::Label::new(Some(&row.initials));
    avatar.add_css_class("focus-grid-avatar");
    avatar.set_valign(gtk::Align::Center);
    line.append(&avatar);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.set_hexpand(true);
    words.append(&label(&row.name, "focus-grid-detail-name"));
    if !row.note.is_empty() {
        words.append(&label(&row.note, "dim-label"));
    }
    line.append(&words);
    let answer = label(&row.answer, "focus-grid-detail-answer");
    answer.add_css_class(if row.tentative {
        "focus-grid-warning"
    } else {
        "dim-label"
    });
    answer.set_valign(gtk::Align::Center);
    line.append(&answer);
    let said = match (row.note.is_empty(), row.answer.is_empty()) {
        (true, true) => row.name.clone(),
        (false, true) => format!("{}, {}", row.name, row.note),
        (true, false) => format!("{}, {}", row.name, row.answer),
        (false, false) => format!("{}, {}, {}", row.name, row.note, row.answer),
    };
    line.update_property(&[gtk::accessible::Property::Label(&said)]);
    line
}

fn place(row: &WhereRow) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, S2);
    let icon = gtk::Image::from_icon_name(if row.call {
        "camera-web-symbolic"
    } else {
        "mark-location-symbolic"
    });
    icon.add_css_class("dim-label");
    icon.set_valign(gtk::Align::Start);
    line.append(&icon);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.set_hexpand(true);
    words.append(&wrapped(&row.text, "focus-grid-detail-name"));
    if !row.note.is_empty() {
        words.append(&label(&row.note, "dim-label"));
    }
    line.append(&words);
    line
}

fn calendar_line(colour: &str, text: &str) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, S2);
    line.append(&dot(colour, 8));
    line.append(&label(text, "dim-label"));
    line
}

pub fn fill_banner(slot: &gtk::Box, panel: Option<&DetailPanel>) {
    clear(slot);
    let banner = panel.and_then(|panel| panel.banner.as_deref());
    slot.set_visible(banner.is_some());
    if let Some(banner) = banner {
        slot.append(&wrapped(banner, "focus-calendar-guest-banner"));
    }
}

pub fn fill_panel(
    head: &gtk::Box,
    body: &gtk::Box,
    panel: Option<&DetailPanel>,
    act: &Act,
    open_mail: &(impl Fn(postio_model::ids::MessageId) + Clone + 'static),
) {
    clear(head);
    clear(body);
    let Some(panel) = panel else {
        return;
    };
    head.append(&calendar_line(&panel.colour, &panel.calendar_line));
    head.append(&wrapped(&panel.title, "focus-grid-detail-title"));
    let when = match &panel.countdown {
        Some(countdown) => format!("{} \u{b7} {countdown}", panel.when),
        None => panel.when.clone(),
    };
    head.append(&label(&when, "focus-grid-detail-when"));
    if !panel.verbs.is_empty() {
        let row = verbs(&panel.verbs, act);
        row.set_margin_top(S2);
        head.append(&row);
    }
    if let Some(people) = &panel.people_heading {
        body.append(&heading(people));
        for row in &panel.people {
            body.append(&person(row));
        }
    }
    if !panel.where_rows.is_empty() {
        body.append(&heading("Where"));
        for row in &panel.where_rows {
            body.append(&place(row));
        }
    }
    if let Some(empty) = &panel.empty {
        let said = label(empty, "dim-label");
        said.set_margin_top(S3);
        body.append(&said);
    }
    if !panel.notes.is_empty() {
        body.append(&heading("Notes"));
        body.append(&wrapped(&panel.notes, "focus-grid-detail-notes"));
    }
    if let Some(related) = &panel.related_heading {
        body.append(&heading(related));
        for row in &panel.related {
            let shown = mail(row);
            let (open, message) = (open_mail.clone(), row.message);
            let click = gtk::GestureClick::new();
            click.connect_released(move |_, _, _, _| open(message));
            shown.add_controller(click);
            shown.set_cursor_from_name(Some("pointer"));
            shown.set_accessible_role(gtk::AccessibleRole::Button);
            shown.update_property(&[gtk::accessible::Property::Label(&row.subject)]);
            body.append(&shown);
        }
    }
    if let Some(note) = &panel.private_note {
        body.append(&heading(&note.heading));
        body.append(&wrapped(&note.text, "focus-grid-detail-notes"));
        body.append(&wrapped(&note.said, "dim-label"));
    }
    head.update_property(&[gtk::accessible::Property::Label(&format!(
        "{}, {when}",
        panel.title
    ))]);
}

fn mail(row: &postio_ui::calendar::detail::RelatedRow) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.append(&label(&row.subject, "focus-grid-detail-name"));
    words.append(&label(&row.detail, "dim-label"));
    words
}

pub fn fill_invitation(shown: &gtk::Box, popover: &InvitationPopover, act: &Act) {
    clear(shown);
    shown.append(&calendar_line(&popover.colour, &popover.calendar_line));
    shown.append(&wrapped(&popover.title, "focus-grid-popover-title"));
    shown.append(&wrapped(&popover.when, "dim-label"));
    if let Some(overlaps) = &popover.overlaps_heading {
        let said = heading(overlaps);
        said.add_css_class("focus-grid-warning");
        shown.append(&said);
        for overlap in &popover.overlaps {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, S2);
            line.append(&dot(&overlap.colour, 8));
            let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
            words.set_hexpand(true);
            words.append(&label(&overlap.title, "focus-grid-detail-name"));
            let note = if overlap.mine {
                format!("{} \u{b7} you organised it", overlap.time)
            } else {
                overlap.time.clone()
            };
            words.append(&label(&note, "dim-label"));
            line.append(&words);
            if let Some(hint) = popover.move_key.as_ref().filter(|_| overlap.mine) {
                let said = label(&hint.label, "dim-label");
                said.set_ellipsize(gtk::pango::EllipsizeMode::None);
                said.set_valign(gtk::Align::Center);
                line.append(&said);
                let cap = postio_widgets::widgets::keyhint::cap(&hint.key);
                cap.set_valign(gtk::Align::Center);
                line.append(&cap);
            }
            shown.append(&line);
        }
    }
    if let Some(people) = &popover.people_heading {
        shown.append(&heading(people));
        for row in &popover.people {
            shown.append(&person(row));
        }
    }
    if let Some(row) = &popover.mail {
        shown.append(&heading("In your mail"));
        shown.append(&mail(row));
    }
    let row = verbs(&popover.verbs, act);
    row.set_margin_top(S3);
    shown.append(&row);
    shown.set_spacing(S1);
    shown.update_property(&[gtk::accessible::Property::Label(&format!(
        "Invitation: {}",
        popover.title
    ))]);
}

use std::rc::Rc;

use gtk::prelude::*;
use postio_model::MessageId;
use postio_ui::earlier::EarlierView;

pub type Open = Rc<dyn Fn(MessageId, &str)>;

pub fn section(view: &EarlierView, open: Open) -> gtk::Box {
    let section = gtk::Box::new(
        gtk::Orientation::Vertical,
        postio_widgets::widgets::space::S1,
    );
    section.add_css_class("focus-earlier");
    let heading = gtk::Label::new(Some(view.heading));
    heading.add_css_class("focus-earlier-heading");
    heading.set_xalign(0.0);
    section.append(&heading);
    for row in &view.rows {
        let count = row
            .count
            .as_deref()
            .map_or_else(String::new, |count| format!(" ({count})"));
        let said = format!(
            "{}{count} \u{b7} {} \u{b7} {}",
            row.subject, row.from, row.when
        );
        let line = gtk::Label::new(Some(&said));
        line.set_xalign(0.0);
        line.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let button = gtk::Button::new();
        button.set_child(Some(&line));
        button.set_halign(gtk::Align::Start);
        button.add_css_class("flat");
        button.add_css_class("focus-earlier-row");
        let (message, subject, open) = (row.message, row.subject.clone(), Rc::clone(&open));
        button.connect_clicked(move |_| open(message, &subject));
        section.append(&button);
    }
    section
}

//! The "Earlier about this" section under an open message.

use gtk::prelude::*;
use postio_ui::earlier::EarlierView;

pub fn section(view: &EarlierView) -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 2);
    section.add_css_class("focus-earlier");
    let heading = gtk::Label::new(Some(view.heading));
    heading.add_css_class("focus-earlier-heading");
    heading.set_xalign(0.0);
    section.append(&heading);
    for row in &view.rows {
        let line = gtk::Label::new(Some(&format!(
            "{} \u{b7} {} \u{b7} {}",
            row.subject, row.from, row.when
        )));
        line.set_xalign(0.0);
        line.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.add_css_class("focus-earlier-row");
        section.append(&line);
    }
    section
}

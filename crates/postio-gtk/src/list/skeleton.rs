use gtk::prelude::*;

use super::heading::DayHeading;
use super::row::RowWidget;

pub const ROWS: usize = 24;

pub fn skeleton() -> gtk::Widget {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&RowWidget::default()));
            item.set_activatable(false);
            item.set_selectable(false);
            item.set_focusable(false);
        }
    });
    let blanks = gtk::StringList::new(&[""; ROWS]);
    let view = gtk::ListView::new(Some(gtk::NoSelection::new(Some(blanks))), Some(factory));
    view.add_css_class("focus-list");
    view.set_can_target(false);
    view.set_focusable(false);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.add_css_class("focus-list");
    column.add_css_class("focus-skeleton");
    column.set_overflow(gtk::Overflow::Hidden);
    column.set_vexpand(true);
    column.set_can_target(false);
    let scroller = gtk::ScrolledWindow::builder()
        .child(&view)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .vexpand(true)
        .build();
    scroller.set_can_target(false);
    column.append(&DayHeading::default());
    column.append(&scroller);
    column.update_property(&[gtk::accessible::Property::Label("Mail is on its way")]);
    column.upcast()
}

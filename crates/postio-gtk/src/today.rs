use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use postio_ui::today::{TodayPart, TodayRow, TodayScreen};

type Point = Rc<dyn Fn(u32)>;

pub struct TodayView {
    root: gtk::Box,
    scroller: gtk::ScrolledWindow,
    footer: crate::scope_footer::ScopeFooter,
    content: gtk::Box,
    point: Point,
    rows: RefCell<Vec<gtk::Widget>>,
    cursor: std::cell::Cell<Option<usize>>,
}

impl TodayView {
    pub fn new(point: Point) -> Rc<Self> {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.add_css_class("focus-today");
        content.set_halign(gtk::Align::Center);
        content.set_width_request(640);
        content.set_margin_bottom(postio_widgets::widgets::space::S8 * 3);
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_child(Some(&content));
        scroller.set_hexpand(true);
        scroller.set_vexpand(true);
        scroller.set_focusable(true);
        scroller.set_widget_name("today");
        scroller.update_property(&[gtk::accessible::Property::Label("Today")]);
        let footer = crate::scope_footer::ScopeFooter::new();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&scroller);
        root.append(footer.widget());
        Rc::new(TodayView {
            root,
            scroller,
            footer,
            content,
            point,
            rows: RefCell::new(Vec::new()),
            cursor: std::cell::Cell::new(None),
        })
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn said(&self) -> Vec<String> {
        fn words(widget: &gtk::Widget, out: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                out.push(label.text().to_string());
            }
            let mut child = widget.first_child();
            while let Some(next) = child {
                words(&next, out);
                child = next.next_sibling();
            }
        }
        let mut said = Vec::new();
        words(self.content.upcast_ref(), &mut said);
        said
    }

    pub fn show_scope(&self, footer: &postio_ui::scope::FooterView) {
        self.footer.set(footer);
    }

    fn extent_of(&self, widget: &gtk::Widget) -> Option<(f64, f64)> {
        let bounds = widget.compute_bounds(&self.scroller)?;
        let top = f64::from(bounds.y()) + self.scroller.vadjustment().value();
        Some((top, f64::from(bounds.height())))
    }

    fn next_edge_from(&self, from: f64, limit: f64) -> f64 {
        let mut best = limit;
        let mut child = self.content.first_child();
        while let Some(widget) = child {
            if let Some((top, _)) = self.extent_of(&widget)
                && top >= from - 0.5
                && top < best
            {
                best = top;
            }
            child = widget.next_sibling();
        }
        best
    }

    fn keep_cursor_in_view(self: &Rc<Self>) {
        let view = Rc::clone(self);
        glib::idle_add_local_once(move || {
            let rows = view.rows.borrow();
            let Some(at) = view.cursor.get() else {
                return;
            };
            let (Some(row), Some(next)) = (
                rows.get(at),
                rows.get((at + 1).min(rows.len().saturating_sub(1))),
            ) else {
                return;
            };
            let (Some((top, _)), Some((next_top, next_height))) =
                (view.extent_of(row), view.extent_of(next))
            else {
                return;
            };
            let adjustment = view.scroller.vadjustment();
            let bottom = next_top + next_height + f64::from(postio_widgets::widgets::space::S2);
            if bottom > adjustment.value() + adjustment.page_size() {
                let from = bottom - adjustment.page_size();
                let edge = view.next_edge_from(from, top);
                let reach = adjustment.upper() - adjustment.page_size();
                adjustment.set_value(if edge <= reach { edge } else { from });
            } else if top < adjustment.value() {
                adjustment.set_value(top);
            }
        });
    }

    /// Whether no heading or row is cut by the top edge of the view.
    pub fn nothing_cut_at_the_top(&self) -> bool {
        let value = self.scroller.vadjustment().value();
        let mut child = self.content.first_child();
        while let Some(widget) = child {
            if let Some((top, height)) = self.extent_of(&widget) {
                let bottom = top + height;
                if top + 0.5 < value && value + 0.5 < bottom {
                    return false;
                }
            }
            child = widget.next_sibling();
        }
        true
    }

    /// Whether the row after the one under the cursor is wholly in view, or the cursor row is the
    /// last.
    pub fn room_below_the_cursor(&self) -> bool {
        let rows = self.rows.borrow();
        let Some(at) = self.cursor.get() else {
            return true;
        };
        let Some(row) = rows.get((at + 1).min(rows.len().saturating_sub(1))) else {
            return true;
        };
        let Some((top, height)) = self.extent_of(row) else {
            return false;
        };
        let adjustment = self.scroller.vadjustment();
        top + height <= adjustment.value() + adjustment.page_size()
    }

    pub fn footer_title(&self) -> String {
        self.footer.title()
    }

    pub fn footer_labels(&self) -> String {
        self.footer.labels()
    }

    pub fn has_keyboard(&self) -> bool {
        self.scroller.is_focus()
    }

    pub fn focus(&self) {
        self.scroller.grab_focus();
    }

    pub fn show(self: &Rc<Self>, screen: &TodayScreen) {
        self.footer.set(&postio_ui::scope::FooterView {
            title: "Today".to_owned(),
            keys: screen
                .footer
                .iter()
                .map(|hint| (postio_ui::hints::short(&hint.key), hint.label.clone()))
                .collect(),
            note: None,
        });
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
        self.rows.borrow_mut().clear();
        self.cursor.set(None);
        let mut place = 0u32;
        for part in &screen.parts {
            self.content.append(&heading(part));
            if !part.note.is_empty() {
                let note = gtk::Label::new(Some(&part.note));
                note.add_css_class("focus-today-detail");
                note.set_xalign(0.0);
                self.content.append(&note);
            }
            if part.rows.is_empty() {
                if screen.loaded {
                    let empty = gtk::Label::new(Some(part.empty));
                    empty.add_css_class("focus-today-empty");
                    empty.set_xalign(0.0);
                    self.content.append(&empty);
                }
                continue;
            }
            for row in &part.rows {
                let widget = self.row(row, place);
                if row.cursor {
                    self.cursor.set(Some(place as usize));
                }
                self.content.append(&widget);
                if row.cursor {
                    self.keep_in_view(&widget);
                }
                self.rows.borrow_mut().push(widget.upcast());
                place += 1;
            }
        }
        self.keep_cursor_in_view();
    }

    fn keep_in_view(&self, row: &gtk::Box) {
        let (scroller, content, row) = (self.scroller.clone(), self.content.clone(), row.clone());
        glib::idle_add_local_once(move || {
            let Some(bounds) = row.compute_bounds(&content) else {
                return;
            };
            let adjustment = scroller.vadjustment();
            let (top, bottom) = (
                f64::from(bounds.y()),
                f64::from(bounds.y() + bounds.height()),
            );
            if top < adjustment.value() {
                adjustment.set_value(top);
            } else if bottom > adjustment.value() + adjustment.page_size() {
                adjustment.set_value(bottom - adjustment.page_size() + 24.0);
            }
        });
    }

    fn row(self: &Rc<Self>, row: &TodayRow, place: u32) -> gtk::Box {
        let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
        line.add_css_class("focus-today-row");
        if row.cursor {
            line.add_css_class("focus-today-cursor");
        }
        let title = gtk::Label::new(Some(&row.title));
        title.add_css_class("focus-today-title");
        title.set_xalign(0.0);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.append(&title);
        let detail = if row.mark.is_empty() {
            row.detail.clone()
        } else {
            format!("{} · {}", row.mark, row.detail)
        };
        let detail = gtk::Label::new(Some(&detail));
        detail.add_css_class("focus-today-detail");
        detail.set_xalign(0.0);
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.append(&detail);
        if let Some(why) = &row.why {
            let why = gtk::Label::new(Some(why));
            why.add_css_class("focus-today-why");
            why.set_xalign(0.0);
            why.set_ellipsize(gtk::pango::EllipsizeMode::End);
            line.append(&why);
        }
        line.update_property(&[gtk::accessible::Property::Label(&format!(
            "{}, {}",
            row.title,
            row.why.clone().unwrap_or_else(|| detail.text().to_string())
        ))]);
        let click = gtk::GestureClick::new();
        let point = Rc::clone(&self.point);
        click.connect_pressed(move |_, _, _, _| point(place));
        line.add_controller(click);
        line
    }
}

fn heading(part: &TodayPart) -> gtk::Label {
    let heading = gtk::Label::new(Some(part.kind.title()));
    heading.add_css_class("focus-today-heading");
    heading.set_xalign(0.0);
    heading.set_accessible_role(gtk::AccessibleRole::Heading);
    heading
}

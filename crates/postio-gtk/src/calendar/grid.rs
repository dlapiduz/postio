use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use postio_core::CommandId;
use postio_focus::Input;
use postio_ui::calendar::card::CardLine;
use postio_ui::calendar::screen::{CalendarScreen, CardView, DayColumn, GridView, MonthCell};
use postio_widgets::widgets::keycap::KeycapButton;
use postio_widgets::widgets::space::{S1, S2, S3, S8};

use crate::list::Feed;

const HEADER_HEIGHT: f64 = 54.0;
const ALL_DAY_HEIGHT: f64 = 28.0;

pub(super) type Act = Rc<dyn Fn(CommandId)>;

pub struct GridSurface {
    root: gtk::Box,
    title: gtk::Label,
    subtitle: gtk::Label,
    today: Rc<KeycapButton>,
    tabs: gtk::Box,
    pages: gtk::Stack,
    header: gtk::Fixed,
    timeline: gtk::Fixed,
    canvas: gtk::DrawingArea,
    scroller: gtk::ScrolledWindow,
    month: gtk::Grid,
    weekdays: gtk::Box,
    month_page: gtk::Overlay,
    popover: gtk::Box,
    days_page: gtk::Overlay,
    invitation: gtk::Box,
    ringed_card: RefCell<Option<gtk::Button>>,
    panel: gtk::Box,
    panel_head: gtk::Box,
    panel_banner: gtk::Box,
    panel_body: gtk::Box,
    footer: gtk::Box,
    summary: gtk::Label,
    empty: gtk::Label,
    calendars: Rc<KeycapButton>,
    calendars_popover: gtk::Box,
    conflict: gtk::Box,
    conflict_drawn: RefCell<Option<Option<postio_ui::calendar::conflict::ConflictTable>>>,
    screen: Rc<RefCell<Option<CalendarScreen>>>,
    sent_width: Cell<f32>,
    act: Act,
    feed: Feed,
    scrolled_for: RefCell<Option<(GridView, i32, u16)>>,
    ringed_at: Cell<Option<(f64, f64)>>,
}

pub(super) fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label
}

fn rgb(colour: &str) -> (f64, f64, f64) {
    let hex = colour.trim_start_matches('#');
    let channel = |at: usize| {
        hex.get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    match (channel(0), channel(2), channel(4)) {
        (Some(r), Some(g), Some(b)) => (
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
        ),
        _ => (0.36, 0.55, 0.53),
    }
}

pub(super) fn clear(container: &impl IsA<gtk::Widget>) {
    let container = container.as_ref();
    while let Some(child) = container.first_child() {
        child.unparent();
    }
}

pub(super) fn dot(colour: &str, size: i32) -> gtk::DrawingArea {
    let dot = gtk::DrawingArea::new();
    dot.set_content_width(size);
    dot.set_content_height(size);
    dot.set_valign(gtk::Align::Center);
    let (r, g, b) = rgb(colour);
    dot.set_draw_func(move |_, cairo, width, height| {
        cairo.set_source_rgb(r, g, b);
        cairo.arc(
            f64::from(width) / 2.0,
            f64::from(height) / 2.0,
            f64::from(width.min(height)) / 2.0,
            0.0,
            std::f64::consts::TAU,
        );
        let _ = cairo.fill();
    });
    dot
}

fn idle(work: impl FnOnce() + 'static) {
    let mut work = Some(work);
    gtk::glib::idle_add_local_once(move || {
        if let Some(work) = work.take() {
            work();
        }
    });
}

impl GridSurface {
    pub fn new(feed: Feed, act: Act) -> Rc<Self> {
        let previous = gtk::Button::from_icon_name("go-previous-symbolic");
        let next = gtk::Button::from_icon_name("go-next-symbolic");
        for (button, name) in [(&previous, "Earlier"), (&next, "Later")] {
            button.add_css_class("flat");
            button.update_property(&[gtk::accessible::Property::Label(name)]);
        }
        let title = label("", "focus-grid-title");
        let subtitle = label("", "dim-label");
        let today = Rc::new(KeycapButton::new(
            Some(CommandId::CalendarToday),
            "Today",
            "focus-grid-today",
            false,
        ));
        KeycapButton::arm(&today);
        let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        tabs.add_css_class("linked");
        tabs.add_css_class("focus-grid-tabs");
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        bar.add_css_class("focus-grid-bar");
        bar.append(&previous);
        bar.append(&next);
        bar.append(&title);
        bar.append(&subtitle);
        bar.append(&today.widget());
        bar.append(&spacer);
        let calendars = Rc::new(KeycapButton::new(
            Some(CommandId::CalendarsPopover),
            "",
            "focus-grid-calendars",
            false,
        ));
        KeycapButton::arm(&calendars);
        calendars.widget().set_visible(false);
        bar.append(&calendars.widget());
        bar.append(&tabs);

        let header = gtk::Fixed::new();
        let header_room = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        header_room.set_size_request(-1, (HEADER_HEIGHT + ALL_DAY_HEIGHT) as i32);
        let header_overlaid_so_it_asks_no_width = gtk::Overlay::new();
        header_overlaid_so_it_asks_no_width.add_css_class("focus-grid-header");
        header_overlaid_so_it_asks_no_width.set_child(Some(&header_room));
        header_overlaid_so_it_asks_no_width.add_overlay(&header);
        header_overlaid_so_it_asks_no_width.set_overflow(gtk::Overflow::Hidden);

        let canvas = gtk::DrawingArea::new();
        canvas.set_hexpand(true);
        canvas.set_can_target(false);
        let timeline = gtk::Fixed::new();
        let layers = gtk::Overlay::new();
        layers.set_child(Some(&canvas));
        layers.add_overlay(&timeline);
        layers.set_overflow(gtk::Overflow::Hidden);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&layers)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .hexpand(true)
            .build();
        let days = gtk::Box::new(gtk::Orientation::Vertical, 0);
        days.append(&header_overlaid_so_it_asks_no_width);
        days.append(&scroller);
        let invitation = gtk::Box::new(gtk::Orientation::Vertical, S1);
        invitation.add_css_class("focus-grid-popover");
        invitation.add_css_class("focus-grid-invitation");
        invitation.set_halign(gtk::Align::Start);
        invitation.set_valign(gtk::Align::Start);
        invitation.set_accessible_role(gtk::AccessibleRole::Dialog);
        invitation.set_visible(false);
        let days_page = gtk::Overlay::new();
        days_page.set_child(Some(&days));
        days_page.add_overlay(&invitation);

        let weekdays = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        weekdays.set_homogeneous(true);
        weekdays.add_css_class("focus-grid-month-weekdays");
        let month = gtk::Grid::new();
        month.set_row_homogeneous(true);
        month.set_column_homogeneous(true);
        month.set_vexpand(true);
        month.set_hexpand(true);
        month.add_css_class("focus-grid-month");
        let month_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        month_box.append(&weekdays);
        month_box.append(&month);
        let popover = gtk::Box::new(gtk::Orientation::Vertical, S2);
        popover.add_css_class("focus-grid-popover");
        popover.set_halign(gtk::Align::Start);
        popover.set_valign(gtk::Align::Start);
        popover.set_accessible_role(gtk::AccessibleRole::Dialog);
        popover.set_visible(false);
        let month_page = gtk::Overlay::new();
        month_page.set_child(Some(&month_box));
        month_page.add_overlay(&popover);

        let pages = gtk::Stack::new();
        pages.set_transition_type(gtk::StackTransitionType::None);
        pages.add_named(&days_page, Some("days"));
        pages.add_named(&month_page, Some("month"));
        pages.set_hexpand(true);

        let panel_head = gtk::Box::new(gtk::Orientation::Vertical, S1);
        panel_head.add_css_class("focus-grid-detail-head");
        let panel_banner = gtk::Box::new(gtk::Orientation::Vertical, S2);
        panel_banner.add_css_class("focus-grid-detail-banner");
        panel_banner.set_visible(false);
        let panel_body = gtk::Box::new(gtk::Orientation::Vertical, S2);
        panel_body.add_css_class("focus-grid-detail-body");
        let panel_content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        panel_content.append(&panel_head);
        panel_content.append(&panel_banner);
        panel_content.append(&panel_body);
        let scroller_so_long_words_ask_no_width = gtk::ScrolledWindow::builder()
            .child(&panel_content)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
        panel.add_css_class("focus-grid-panel");
        panel.set_accessible_role(gtk::AccessibleRole::Group);
        panel.append(&scroller_so_long_words_ask_no_width);
        panel.set_hexpand(false);
        panel.set_visible(false);
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        body.append(&pages);
        body.append(&panel);
        body.set_vexpand(true);

        let empty = gtk::Label::new(None);
        empty.add_css_class("focus-grid-empty");
        empty.set_halign(gtk::Align::Center);
        empty.set_valign(gtk::Align::Center);
        empty.set_can_target(false);
        empty.set_visible(false);
        let body_and_empty = gtk::Overlay::new();
        body_and_empty.set_child(Some(&body));
        body_and_empty.add_overlay(&empty);
        let calendars_popover = gtk::Box::new(gtk::Orientation::Vertical, S2);
        calendars_popover.add_css_class("focus-grid-popover");
        calendars_popover.add_css_class("focus-grid-calendars-popover");
        calendars_popover.set_halign(gtk::Align::End);
        calendars_popover.set_valign(gtk::Align::Start);
        calendars_popover.set_margin_end(S3 * 4);
        calendars_popover.set_accessible_role(gtk::AccessibleRole::Dialog);
        calendars_popover.update_property(&[gtk::accessible::Property::Label("Calendars")]);
        calendars_popover.set_visible(false);
        body_and_empty.add_overlay(&calendars_popover);
        let conflict = gtk::Box::new(gtk::Orientation::Vertical, S3);
        conflict.add_css_class("focus-grid-popover");
        conflict.add_css_class("focus-grid-conflict");
        conflict.set_halign(gtk::Align::Center);
        conflict.set_valign(gtk::Align::Start);
        conflict.set_margin_top(S8 * 4);
        conflict.set_accessible_role(gtk::AccessibleRole::Dialog);
        conflict.set_visible(false);
        body_and_empty.add_overlay(&conflict);

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, S3);
        footer.set_hexpand(true);
        let summary = label("", "dim-label");
        summary.set_halign(gtk::Align::End);
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, S3);
        foot.add_css_class("focus-grid-footer");
        foot.append(&footer);
        foot.append(&summary);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("focus-grid");
        root.append(&bar);
        root.append(&body_and_empty);
        root.append(&foot);

        let surface = Rc::new(GridSurface {
            root,
            title,
            subtitle,
            today,
            tabs,
            pages,
            header,
            timeline,
            canvas,
            scroller,
            month,
            weekdays,
            month_page,
            popover,
            days_page,
            invitation,
            ringed_card: RefCell::new(None),
            panel,
            panel_head,
            panel_banner,
            panel_body,
            footer,
            summary,
            empty,
            calendars,
            calendars_popover,
            conflict,
            conflict_drawn: RefCell::default(),
            screen: Rc::new(RefCell::new(None)),
            sent_width: Cell::new(0.0),
            act,
            feed,
            scrolled_for: RefCell::new(None),
            ringed_at: Cell::new(None),
        });
        for (button, command) in [
            (&previous, CommandId::CalendarPrevious),
            (&next, CommandId::CalendarNext),
        ] {
            let act = Rc::clone(&surface.act);
            button.connect_clicked(move |_| act(command));
        }
        let act = Rc::clone(&surface.act);
        surface
            .today
            .connect_clicked(move || act(CommandId::CalendarToday));
        let act = Rc::clone(&surface.act);
        surface
            .calendars
            .connect_clicked(move || act(CommandId::CalendarsPopover));
        let screen = Rc::clone(&surface.screen);
        surface.canvas.set_draw_func(move |_, cairo, width, _| {
            if let Some(screen) = screen.borrow().as_ref() {
                paint(cairo, screen, f64::from(width));
            }
        });
        let weak = Rc::downgrade(&surface);
        surface.canvas.connect_map(move |canvas| {
            if let Some(surface) = weak.upgrade() {
                surface.sent_width.set(0.0);
                surface.report_width(canvas.width() as f32);
            }
        });
        let weak = Rc::downgrade(&surface);
        surface.canvas.connect_resize(move |_, width, _| {
            if let Some(surface) = weak.upgrade() {
                surface.report_width(width as f32);
            }
        });
        surface
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    fn report_width(&self, canvas: f32) {
        let panel = self
            .screen
            .borrow()
            .as_ref()
            .map_or(0.0, |screen| screen.panel_width);
        let width = canvas + panel;
        if canvas >= 1.0 && (width - self.sent_width.get()).abs() > 0.5 {
            self.sent_width.set(width);
            self.feed.input(Input::CalendarWidth(width));
        }
    }

    pub fn show(&self, screen: &CalendarScreen) {
        self.title.set_label(&screen.title);
        self.subtitle.set_label(&screen.subtitle);
        self.subtitle.set_visible(!screen.subtitle.is_empty());
        self.today.set_key(screen.today_key.as_deref());
        clear(&self.tabs);
        for tab in &screen.views {
            let button = KeycapButton::new(Some(tab.command), &tab.label, "focus-grid-tab", false);
            button.set_key(tab.key.as_deref());
            if tab.selected {
                button.widget().add_css_class("focus-grid-tab-active");
            }
            let (act, command) = (Rc::clone(&self.act), tab.command);
            button.connect_clicked(move || act(command));
            self.tabs.append(&button.widget());
        }
        clear(&self.footer);
        for hint in &screen.footer {
            self.footer.append(&postio_widgets::widgets::keyhint::chip(
                hint,
                "focus-grid-footer-key",
            ));
        }
        self.summary.set_label(&screen.summary);
        self.calendars
            .widget()
            .set_visible(screen.calendars.is_some());
        self.calendars
            .set_label(screen.calendars.as_deref().unwrap_or_default());
        self.calendars.set_key(screen.calendars_key.as_deref());
        self.show_calendars(screen.popover.as_ref());
        self.show_conflict(screen.conflict.as_ref());
        self.empty.set_visible(screen.empty.is_some());
        self.empty
            .set_label(screen.empty.as_deref().unwrap_or_default());
        self.panel
            .set_visible(screen.panel_width > 0.0 && screen.drawn != GridView::Month);
        self.panel.set_size_request(screen.panel_width as i32, -1);
        let feed = self.feed.clone();
        super::detail::fill_panel(
            &self.panel_head,
            &self.panel_body,
            screen.detail.as_ref(),
            &self.act,
            &move |message| feed.input(Input::CalendarOpenMail(message)),
        );
        super::detail::fill_banner(&self.panel_banner, screen.detail.as_ref());
        self.screen.replace(Some(screen.clone()));
        if screen.drawn == GridView::Month {
            self.pages.set_visible_child_name("month");
            self.show_month(screen);
        } else {
            self.pages.set_visible_child_name("days");
            self.popover.set_visible(false);
            self.place(screen);
            self.scroll(screen);
        }
        self.show_invitation(screen);
        self.canvas
            .set_content_height((screen.day_height.max(1.0)) as i32);
        self.canvas.queue_draw();
    }

    fn scroll(&self, screen: &CalendarScreen) {
        let at = (screen.drawn, screen.anchor, screen.scroll_minute);
        if self.scrolled_for.borrow().as_ref() != Some(&at) {
            self.scrolled_for.replace(Some(at));
            let adjustment = self.scroller.vadjustment();
            let to = f64::from(screen.scroll_minute)
                * f64::from(postio_ui::calendar::screen::HOUR_HEIGHT)
                / 60.0;
            idle(move || adjustment.set_value(to));
        }
        if let Some((top, height)) = self.ringed_at.get() {
            let adjustment = self.scroller.vadjustment();
            idle(move || {
                let page = adjustment.page_size();
                let value = adjustment.value();
                if top + height > value + page {
                    adjustment.set_value(top + height - page + f64::from(S8));
                } else if top < value {
                    adjustment.set_value((top - f64::from(S8)).max(0.0));
                }
            });
        }
    }

    fn place(&self, screen: &CalendarScreen) {
        self.ringed_at.set(None);
        self.ringed_card.replace(None);
        clear(&self.header);
        clear(&self.timeline);
        for column in &screen.columns {
            self.place_header(column);
            for card in &column.cards {
                self.place_card(column, card);
            }
        }
    }

    fn place_header(&self, column: &DayColumn) {
        let head = gtk::Box::new(gtk::Orientation::Vertical, S1);
        head.add_css_class("focus-grid-day");
        if column.today {
            head.add_css_class("focus-grid-day-today");
        }
        let line = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        line.append(&label(&column.weekday, "focus-grid-weekday"));
        let date = label(&column.date, "focus-grid-date");
        if column.today {
            date.add_css_class("focus-grid-date-today");
        }
        line.append(&date);
        if !column.note.is_empty() {
            line.append(&label(&column.note, "focus-grid-note"));
        }
        head.append(&line);
        let load = gtk::LevelBar::new();
        load.set_value(f64::from(column.load.meeting).clamp(0.0, 1.0));
        load.add_css_class("focus-grid-load");
        load.set_tooltip_text(Some(&column.load.tooltip));
        head.append(&load);
        let chips = gtk::Box::new(gtk::Orientation::Horizontal, S1);
        chips.set_margin_top(S2);
        for chip in &column.all_day {
            let item = label(&chip.title, "focus-grid-all-day");
            if chip.cursor {
                item.add_css_class("focus-grid-ringed");
            }
            item.update_property(&[gtk::accessible::Property::Label(&chip.accessible)]);
            let (feed, key) = (self.feed.clone(), chip.id.clone());
            let click = gtk::GestureClick::new();
            click.connect_released(move |_, _, _, _| feed.input(Input::CalendarPick(key.clone())));
            item.add_controller(click);
            chips.append(&item);
        }
        if let Some(more) = &column.all_day_more {
            chips.append(&label(more, "dim-label"));
        }
        head.append(&chips);
        head.update_property(&[gtk::accessible::Property::Label(&column.accessible)]);
        head.set_size_request(
            (column.w as i32 - S2).max(1),
            (HEADER_HEIGHT + ALL_DAY_HEIGHT) as i32,
        );
        self.header
            .put(&head, f64::from(column.x) + f64::from(S1), 0.0);
    }

    fn place_card(&self, column: &DayColumn, card: &CardView) {
        let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
        for line in &card.lines {
            match line {
                CardLine::Title(text) => words.append(&label(text, "focus-grid-card-title")),
                CardLine::Time(text) | CardLine::Detail(text) => {
                    words.append(&label(text, "focus-grid-card-line"));
                }
                CardLine::Avatars(names) => {
                    words.append(&label(&names.join(" "), "focus-grid-card-line"));
                }
            }
        }
        let button = gtk::Button::new();
        button.set_child(Some(&words));
        button.add_css_class("focus-grid-card");
        if card.cursor {
            button.add_css_class("focus-grid-ringed");
            self.ringed_card.replace(Some(button.clone()));
            self.ringed_at
                .set(Some((f64::from(card.y), f64::from(card.h))));
        }
        button.update_property(&[gtk::accessible::Property::Label(&card.accessible)]);
        button.set_size_request((card.w as i32 - 2).max(8), (card.h as i32 - 2).max(14));
        let (feed, key) = (self.feed.clone(), card.id.clone());
        button.connect_clicked(move |_| feed.input(Input::CalendarPick(key.clone())));
        self.timeline.put(
            &button,
            f64::from(column.x + card.x) + 1.0,
            f64::from(card.y) + 1.0,
        );
    }

    fn show_month(&self, screen: &CalendarScreen) {
        clear(&self.month);
        clear(&self.weekdays);
        let Some(month) = &screen.month else {
            return;
        };
        for day in &month.weekdays {
            self.weekdays.append(&label(day, "focus-grid-weekday"));
        }
        let mut ringed = None;
        for (row, week) in month.weeks.iter().enumerate() {
            for (at, cell) in week.iter().enumerate() {
                let drawn = self.month_cell(cell);
                if cell.cursor {
                    ringed = Some(drawn.clone());
                }
                self.month.attach(&drawn, at as i32, row as i32, 1, 1);
            }
        }
        self.show_popover(screen, ringed);
    }

    fn month_cell(&self, cell: &MonthCell) -> gtk::Box {
        let drawn = gtk::Box::new(gtk::Orientation::Vertical, S1);
        drawn.add_css_class("focus-grid-month-cell");
        for (on, class) in [
            (cell.weekend, "focus-grid-month-weekend"),
            (!cell.in_month, "focus-grid-month-outside"),
            (cell.cursor, "focus-grid-ringed"),
        ] {
            if on {
                drawn.add_css_class(class);
            }
        }
        let number = label(&cell.label, "focus-grid-date");
        if cell.today {
            number.add_css_class("focus-grid-date-today");
        }
        number.set_halign(gtk::Align::Start);
        drawn.append(&number);
        for item in &cell.items {
            let words = if item.time.is_empty() {
                item.title.clone()
            } else {
                format!("{}  {}", item.time, item.title)
            };
            drawn.append(&label(&words, "focus-grid-month-event"));
        }
        if let Some(more) = &cell.more {
            drawn.append(&label(more, "dim-label"));
        }
        let load = gtk::LevelBar::new();
        load.set_value(f64::from(cell.load).clamp(0.0, 1.0));
        load.add_css_class("focus-grid-load");
        load.set_valign(gtk::Align::End);
        load.set_vexpand(true);
        drawn.append(&load);
        drawn.update_property(&[gtk::accessible::Property::Label(&cell.accessible)]);
        let (feed, day) = (self.feed.clone(), cell.day);
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| feed.input(Input::CalendarPickDay(day)));
        drawn.add_controller(click);
        drawn
    }

    fn show_popover(&self, screen: &CalendarScreen, ringed: Option<gtk::Box>) {
        clear(&self.popover);
        let Some(day) = &screen.day_popover else {
            self.popover.set_visible(false);
            return;
        };
        self.popover
            .append(&label(&day.title, "focus-grid-popover-title"));
        self.popover.append(&label(&day.summary, "dim-label"));
        if !day.lines.is_empty() {
            self.popover
                .append(&label("Agenda", "focus-grid-detail-heading"));
        }
        for line in &day.lines {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
            row.append(&dot(&line.colour, 8));
            let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
            words.set_hexpand(true);
            words.append(&label(&line.title, "focus-grid-detail-name"));
            let when = if line.calendar.is_empty() {
                line.time.clone()
            } else {
                format!("{} \u{b7} {}", line.time, line.calendar)
            };
            words.append(&label(&when, "dim-label"));
            row.append(&words);
            self.popover.append(&row);
        }
        let keys = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        for hint in &day.keys {
            keys.append(&postio_widgets::widgets::keyhint::chip(
                hint,
                "focus-grid-footer-key",
            ));
        }
        self.popover.append(&keys);
        self.popover.set_visible(true);
        let (page, popover) = (self.month_page.clone(), self.popover.clone());
        idle(move || {
            let Some(bounds) = ringed.and_then(|cell| cell.compute_bounds(&page)) else {
                return;
            };
            let room = f64::from(page.width());
            let wide = f64::from(popover.width().max(320));
            let x = f64::from(bounds.x() + bounds.width()) + f64::from(S2);
            let x = if x + wide > room {
                (f64::from(bounds.x()) - wide - f64::from(S2)).max(0.0)
            } else {
                x
            };
            popover.set_margin_start(x as i32);
            popover.set_margin_top(bounds.y() as i32);
        });
    }

    fn show_invitation(&self, screen: &CalendarScreen) {
        let shown = screen
            .invitation
            .as_ref()
            .filter(|_| screen.drawn != GridView::Month);
        let Some(popover) = shown else {
            self.invitation.set_visible(false);
            return;
        };
        super::detail::fill_invitation(&self.invitation, popover, &self.act);
        self.invitation.set_visible(true);
        let ringed = self.ringed_card.borrow().clone();
        let (page, invitation) = (self.days_page.clone(), self.invitation.clone());
        idle(move || {
            let Some(bounds) = ringed.and_then(|card| card.compute_bounds(&page)) else {
                return;
            };
            let room = (f64::from(page.width()), f64::from(page.height()));
            let (wide, tall) = (
                f64::from(invitation.width().max(360)),
                f64::from(invitation.height().max(1)),
            );
            let gap = f64::from(S2);
            let right = f64::from(bounds.x() + bounds.width()) + gap;
            let x = if right + wide > room.0 {
                (f64::from(bounds.x()) - wide - gap).max(0.0)
            } else {
                right
            };
            let y = f64::from(bounds.y()).min(room.1 - tall).max(0.0);
            invitation.set_margin_start(x as i32);
            invitation.set_margin_top(y as i32);
        });
    }

    pub fn panel_banner_said(&self) -> Option<String> {
        if !self.panel_banner.is_visible() {
            return None;
        }
        let shown = self
            .panel_banner
            .first_child()?
            .downcast::<gtk::Label>()
            .ok()?;
        Some(shown.label().to_string())
    }

    pub fn panel_said(&self) -> Option<String> {
        if !self.panel.is_visible() {
            return None;
        }
        let screen = self.screen.borrow();
        screen
            .as_ref()?
            .detail
            .as_ref()
            .map(|detail| detail.title.clone())
    }

    pub fn invitation_texts(&self) -> Vec<String> {
        let mut said = Vec::new();
        let mut stack = vec![self.invitation.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = stack.pop() {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                said.push(label.text().to_string());
            }
            let mut child = widget.last_child();
            while let Some(previous) = child {
                child = previous.prev_sibling();
                stack.push(previous);
            }
        }
        said
    }

    pub fn invitation_said(&self) -> Option<String> {
        if !self.invitation.is_visible() {
            return None;
        }
        let screen = self.screen.borrow();
        screen
            .as_ref()?
            .invitation
            .as_ref()
            .map(|popover| popover.title.clone())
    }

    fn show_calendars(&self, popover: Option<&postio_ui::calendar::popover::CalendarsPopover>) {
        clear(&self.calendars_popover);
        let Some(popover) = popover else {
            self.calendars_popover.set_visible(false);
            return;
        };
        self.calendars_popover
            .append(&label(&popover.title, "focus-grid-popover-title"));
        let mut at = 0;
        for group in &popover.groups {
            self.calendars_popover
                .append(&label(&group.heading, "focus-grid-calendars-heading"));
            for row in &group.rows {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, S2);
                line.append(&dot(&row.colour, 10));
                let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
                words.set_hexpand(true);
                words.append(&label(&row.name, "focus-grid-calendars-name"));
                if !row.note.is_empty() {
                    words.append(&label(&row.note, "dim-label"));
                }
                line.append(&words);
                if let Some(key) = &row.key {
                    line.append(&postio_widgets::widgets::keyhint::cap(key));
                }
                let switch = gtk::Switch::new();
                switch.set_active(row.shown);
                switch.set_valign(gtk::Align::Center);
                switch.set_can_focus(false);
                switch.update_property(&[gtk::accessible::Property::Label(&format!(
                    "Show {}",
                    row.name
                ))]);
                match postio_ui::calendar::popover::TOGGLES.get(at).copied() {
                    Some(toggle) => {
                        let (act, shown) = (Rc::clone(&self.act), row.shown);
                        switch.connect_state_set(move |switch, wanted| {
                            if wanted != shown {
                                act(toggle);
                            }
                            switch.set_state(shown);
                            gtk::glib::Propagation::Stop
                        });
                    }
                    None => switch.set_sensitive(false),
                }
                line.append(&switch);
                self.calendars_popover.append(&line);
                at += 1;
            }
        }
        let keys = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        for hint in &popover.keys {
            keys.append(&postio_widgets::widgets::keyhint::chip(
                hint,
                "focus-grid-footer-key",
            ));
        }
        self.calendars_popover.append(&keys);
        self.calendars_popover.set_visible(true);
    }

    fn show_conflict(&self, table: Option<&postio_ui::calendar::conflict::ConflictTable>) {
        let drawn = Some(table.cloned());
        if *self.conflict_drawn.borrow() == drawn {
            return;
        }
        self.conflict_drawn.replace(drawn);
        clear(&self.conflict);
        let Some(table) = table else {
            self.conflict.set_visible(false);
            return;
        };
        self.conflict
            .update_property(&[gtk::accessible::Property::Label(&table.title)]);
        self.conflict
            .append(&label(&table.title, "focus-grid-conflict-title"));
        let line = label(&table.line, "dim-label");
        line.set_wrap(true);
        line.set_ellipsize(gtk::pango::EllipsizeMode::None);
        line.set_max_width_chars(70);
        self.conflict.append(&line);
        let grid = gtk::Grid::new();
        grid.add_css_class("focus-grid-conflict-table");
        grid.set_column_homogeneous(false);
        for (column, heading) in [
            (1, table.mine_heading.as_str()),
            (2, table.theirs_heading.as_str()),
        ] {
            grid.attach(&label(heading, "focus-grid-conflict-head"), column, 0, 1, 1);
        }
        for (at, row) in table.rows.iter().enumerate() {
            let line = i32::try_from(at + 1).unwrap_or(i32::MAX);
            let field = label(&row.label, "focus-grid-conflict-field");
            if row.here {
                field.add_css_class("focus-grid-conflict-here");
            }
            grid.attach(&field, 0, line, 1, 1);
            for (column, text, side) in [
                (1, &row.mine, postio_model::calendar::ConflictSide::Mine),
                (2, &row.theirs, postio_model::calendar::ConflictSide::Theirs),
            ] {
                let cell = label(text, "focus-grid-conflict-cell");
                cell.set_hexpand(true);
                if row.differs {
                    cell.add_css_class("focus-grid-conflict-differs");
                }
                if row.chosen == Some(side) {
                    cell.add_css_class("focus-grid-conflict-chosen");
                    cell.update_property(&[gtk::accessible::Property::Description("chosen")]);
                }
                if row.here {
                    cell.add_css_class("focus-grid-conflict-here");
                }
                if row.differs {
                    let feed = self.feed.clone();
                    let click = gtk::GestureClick::new();
                    click.connect_released(move |_, _, _, _| {
                        feed.input(Input::ConflictPick(at, side));
                    });
                    cell.add_controller(click);
                }
                grid.attach(&cell, column, line, 1, 1);
            }
        }
        self.conflict.append(&grid);
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        let said = label(&table.foot, "dim-label");
        said.set_hexpand(true);
        foot.append(&said);
        for (command, hint) in &table.buttons {
            let command = *command;
            let button = KeycapButton::new(
                Some(command),
                &hint.label,
                "focus-grid-conflict-button",
                command == CommandId::SaveMix,
            );
            button.set_key(Some(&hint.key));
            let act = Rc::clone(&self.act);
            button.connect_clicked(move || act(command));
            foot.append(&button.widget());
        }
        self.conflict.append(&foot);
        self.conflict.set_visible(true);
    }

    #[doc(hidden)]
    pub fn test_show_again(&self) {
        let screen = self.screen.borrow().clone();
        if let Some(screen) = screen {
            self.show(&screen);
        }
    }

    pub fn conflict_cell(&self, words: &str) -> Option<gtk::Label> {
        let mut walk = vec![self.conflict.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = walk.pop() {
            let mut child = widget.first_child();
            while let Some(next) = child {
                walk.push(next.clone());
                child = next.next_sibling();
            }
            if let Ok(label) = widget.downcast::<gtk::Label>()
                && label.has_css_class("focus-grid-conflict-cell")
                && label.label() == words
            {
                return Some(label);
            }
        }
        None
    }

    pub fn conflict_said(&self) -> Option<Vec<String>> {
        if !self.conflict.is_visible() {
            return None;
        }
        let mut said = Vec::new();
        let mut walk = vec![self.conflict.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = walk.pop() {
            let mut child = widget.last_child();
            while let Some(next) = child {
                walk.push(next.clone());
                child = next.prev_sibling();
            }
            let Ok(text) = widget.downcast::<gtk::Label>() else {
                continue;
            };
            let words = text.label().to_string();
            said.push(if text.has_css_class("focus-grid-conflict-chosen") {
                format!("[{words}]")
            } else if text.has_css_class("focus-grid-conflict-differs") {
                format!("*{words}*")
            } else {
                words
            });
        }
        Some(said)
    }

    pub fn calendars_said(&self) -> Option<String> {
        self.calendars
            .widget()
            .is_visible()
            .then(|| self.calendars.label())
    }

    pub fn calendars_key_said(&self) -> String {
        self.calendars.key()
    }

    pub fn click_calendars(&self) {
        if let Ok(button) = self.calendars.widget().downcast::<gtk::Button>() {
            button.emit_clicked();
        }
    }

    pub fn calendars_popover_said(&self) -> Option<Vec<(String, bool)>> {
        let screen = self.screen.borrow();
        let popover = screen.as_ref()?.popover.as_ref()?;
        Some(
            popover
                .groups
                .iter()
                .flat_map(|group| group.rows.iter())
                .map(|row| (row.name.clone(), row.shown))
                .collect(),
        )
    }

    pub fn has_keyboard(&self) -> bool {
        self.root
            .root()
            .and_then(|root| root.focus())
            .is_some_and(|focus| {
                focus == *self.root.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&self.root)
            })
    }

    pub fn view_said(&self) -> Option<GridView> {
        self.screen.borrow().as_ref().map(|screen| screen.drawn)
    }

    pub fn title_said(&self) -> String {
        self.title.label().to_string()
    }

    pub fn ringed_said(&self) -> Option<String> {
        let screen = self.screen.borrow();
        let screen = screen.as_ref()?;
        if let Some(cell) = screen
            .month
            .iter()
            .flat_map(|month| month.weeks.iter().flatten())
            .find(|cell| cell.cursor)
        {
            return Some(cell.accessible.clone());
        }
        screen
            .columns
            .iter()
            .flat_map(|column| column.cards.iter())
            .find(|card| card.cursor)
            .and_then(|card| {
                let title = card.lines.iter().find_map(|line| match line {
                    CardLine::Title(title) => Some(title.clone()),
                    _ => None,
                })?;
                Some(format!(
                    "{} {title}",
                    postio_ui::calendar::card::clock(card.start_minute)
                ))
            })
            .or_else(|| {
                screen
                    .columns
                    .iter()
                    .flat_map(|column| column.all_day.iter())
                    .find(|chip| chip.cursor)
                    .map(|chip| chip.title.clone())
            })
    }

    pub fn anchor_said(&self) -> Option<i32> {
        self.screen.borrow().as_ref().map(|screen| screen.anchor)
    }

    pub fn titles_said(&self) -> Vec<String> {
        let screen = self.screen.borrow();
        let Some(screen) = screen.as_ref() else {
            return Vec::new();
        };
        screen
            .columns
            .iter()
            .flat_map(|column| column.cards.iter())
            .filter_map(|card| {
                card.lines.iter().find_map(|line| match line {
                    CardLine::Title(title) => Some(title.clone()),
                    _ => None,
                })
            })
            .collect()
    }

    pub fn empty_said(&self) -> Option<String> {
        self.empty
            .is_visible()
            .then(|| self.empty.label().to_string())
    }

    pub fn popover_said(&self) -> Option<String> {
        self.popover.is_visible().then(|| {
            self.screen
                .borrow()
                .as_ref()
                .and_then(|screen| screen.day_popover.as_ref())
                .map(|day| day.title.clone())
                .unwrap_or_default()
        })
    }
}

fn paint(cairo: &gtk::cairo::Context, screen: &CalendarScreen, width: f64) {
    let gutter = screen
        .columns
        .first()
        .map_or(44.0, |column| f64::from(column.x));
    let height = f64::from(screen.day_height);
    cairo.set_line_width(1.0);
    let near_now = |y: f64| {
        screen
            .now
            .as_ref()
            .is_some_and(|now| (f64::from(now.y) - y).abs() < 14.0)
    };
    for hour in &screen.hours {
        let y = f64::from(hour.y).floor() + 0.5;
        cairo.set_source_rgba(0.5, 0.5, 0.5, 0.18);
        cairo.move_to(gutter, y);
        cairo.line_to(width, y);
        let _ = cairo.stroke();
        if !near_now(y) {
            cairo.set_source_rgba(0.45, 0.45, 0.45, 1.0);
            cairo.move_to(4.0, y + 12.0);
            let _ = cairo.show_text(&hour.label);
        }
    }
    for column in &screen.columns {
        let (x, w) = (f64::from(column.x), f64::from(column.w));
        if column.today || column.weekend {
            cairo.set_source_rgba(0.5, 0.5, 0.5, if column.today { 0.05 } else { 0.03 });
            cairo.rectangle(x, 0.0, w, height);
            let _ = cairo.fill();
        }
        cairo.set_source_rgba(0.5, 0.5, 0.5, 0.18);
        cairo.move_to(x + 0.5, 0.0);
        cairo.line_to(x + 0.5, height);
        let _ = cairo.stroke();
        for card in &column.cards {
            paint_card(cairo, x, card);
        }
    }
    if let Some(now) = &screen.now
        && let Some(column) = screen.columns.get(now.column)
    {
        let (x, w, y) = (f64::from(column.x), f64::from(column.w), f64::from(now.y));
        cairo.set_source_rgba(0.88, 0.11, 0.14, 1.0);
        cairo.set_line_width(2.0);
        cairo.move_to(x, y);
        cairo.line_to(x + w, y);
        let _ = cairo.stroke();
        cairo.arc(x, y, 3.5, 0.0, std::f64::consts::TAU);
        let _ = cairo.fill();
        cairo.move_to(2.0, y + 4.0);
        let _ = cairo.show_text(&now.label);
    }
}

fn paint_card(cairo: &gtk::cairo::Context, column_x: f64, card: &CardView) {
    let x = column_x + f64::from(card.x) + 1.0;
    let (y, w, h) = (
        f64::from(card.y) + 1.0,
        (f64::from(card.w) - 2.0).max(8.0),
        (f64::from(card.h) - 2.0).max(14.0),
    );
    let (r, g, b) = rgb(&card.colour);
    rounded(cairo, x, y, w, h, 5.0);
    cairo.set_source_rgba(r, g, b, 0.14);
    let _ = cairo.fill();
    cairo.set_source_rgba(r, g, b, 0.9);
    cairo.rectangle(x, y, 3.0, h);
    let _ = cairo.fill();
    if card.hatched {
        cairo.save().ok();
        rounded(cairo, x, y, w, h, 5.0);
        cairo.clip();
        cairo.set_source_rgba(r, g, b, 0.25);
        let mut stripe = -h;
        while stripe < w {
            cairo.move_to(x + stripe, y + h);
            cairo.line_to(x + stripe + h, y);
            stripe += 8.0;
        }
        let _ = cairo.stroke();
        cairo.restore().ok();
    }
}

fn rounded(cairo: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let r = r.min(h / 2.0).min(w / 2.0);
    cairo.new_sub_path();
    cairo.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cairo.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cairo.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cairo.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cairo.close_path();
}

//! The window's chrome: the top bar and the header strip. Every key shown is read from the keymap
//! in force, so a `[keys]` rebind
//! reaches the keycaps at once; every control goes through the window's one `act`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use postio_core::{CommandId, Keymap};
use postio_ui::hints;
use postio_widgets::widgets::keyhint;
use postio_widgets::widgets::space::{S1, S2, S3};
use postio_widgets::widgets::{Kind, Size, close_button, icon_button, icon_menu_button};

type Handler = Rc<dyn Fn(CommandId)>;

pub(crate) fn maximize_button() -> gtk::Button {
    let button = icon_button("window-maximize-symbolic", "Maximize window");
    button.add_css_class("focus-maximize");
    button.set_action_name(Some("window.toggle-maximized"));
    button
}

use postio_ui::focus_row::{BUTTONS, MENU};

pub const READING_PANE_ACTION: &str = "win.reading-pane";
/// Fired by a copy button once the clipboard holds the code.
pub const CODE_COPIED_ACTION: &str = "win.code-copied";

pub struct Chrome {
    top: gtk::CenterBox,
    strip: gtk::Box,
    compose: gtk::Button,
    field: gtk::Button,
    center: gtk::Stack,
    query_slot: gtk::Box,
    close: gtk::Button,
    maximize: gtk::Button,
    field_keys: gtk::Box,
    sync: gtk::Label,
    calendar_trouble: gtk::Button,
    sync_icon: gtk::Image,
    place: gtk::Button,
    place_name: gtk::Label,
    place_key: gtk::Box,
    counts: gtk::Label,
    divider: gtk::Separator,
    has_action: gtk::ToggleButton,
    has_action_label: gtk::Label,
    has_action_key: gtk::Box,
    showing: gtk::Label,
    filtered_today: gtk::Box,
    filtered_today_label: gtk::Label,
    filtered_today_key: gtk::Box,
    filtered_today_button: gtk::Button,
    digest_rules: gtk::Box,
    digest_rules_label: gtk::Label,
    digest_rules_key: gtk::Box,
    proposals: gtk::Box,
    proposals_label: gtk::Label,
    proposals_key: gtk::Box,
    handler: RefCell<Option<Handler>>,
    sections: [(CommandId, gtk::Button); 3],
}

fn caps_for(holder: &gtk::Box, keymap: &Keymap, command: CommandId) {
    while let Some(child) = holder.first_child() {
        holder.remove(&child);
    }
    if let Some(key) = hints::key(keymap, command) {
        holder.append(&keyhint::cap(&key));
    }
}

impl Chrome {
    pub fn new(keymap: &Keymap) -> Rc<Self> {
        let compose = icon_button("document-edit-symbolic", "Compose");
        compose.add_css_class("focus-compose");

        let field = gtk::Button::new();
        postio_widgets::widgets::button::style(&field, Kind::Secondary, Size::Regular);
        field.add_css_class("focus-command-field");
        field.set_width_request(480);
        // Its own width, not the bar's: the prompt inside expands and would otherwise widen the
        // field to the bar.
        field.set_hexpand(false);
        field.set_halign(gtk::Align::Center);
        field.set_valign(gtk::Align::Center);
        let field_row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        let search_icon = gtk::Image::from_icon_name("system-search-symbolic");
        search_icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        field_row.append(&search_icon);
        let prompt = gtk::Label::new(Some(postio_ui::focus_row::COMMAND_PROMPT));
        prompt.add_css_class("dim-label");
        prompt.set_xalign(0.0);
        prompt.set_hexpand(true);
        prompt.set_ellipsize(pango::EllipsizeMode::End);
        field_row.append(&prompt);
        let field_keys = gtk::Box::new(gtk::Orientation::Horizontal, S1);
        field_keys.set_valign(gtk::Align::Center);
        field_row.append(&field_keys);
        field.set_child(Some(&field_row));
        field.update_property(&[gtk::accessible::Property::Label(
            postio_ui::focus_row::COMMAND_PROMPT,
        )]);

        let sync_row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        sync_row.add_css_class("focus-sync");
        let sync_icon = gtk::Image::from_icon_name("emblem-synchronizing-symbolic");
        sync_icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        let sync = gtk::Label::new(None);
        sync.add_css_class("dim-label");
        sync_row.append(&sync_icon);
        sync_row.append(&sync);

        let menu = gio::Menu::new();
        for (label, command) in MENU {
            match command {
                // The window's stateful action runs the command and carries the check.
                Some(CommandId::ToggleReadingPane) => {
                    menu.append(Some(label), Some(READING_PANE_ACTION));
                }
                Some(command) => {
                    menu.append(Some(label), Some(&format!("win.run::{}", command.as_str())));
                }
                None => menu.append(Some(label), Some("win.about")),
            }
        }
        let menu_button = icon_menu_button("open-menu-symbolic", "Main menu", menu.upcast_ref());
        menu_button.add_css_class("focus-menu");

        let close = close_button();
        close.add_css_class("focus-close");
        close.add_css_class("circular");
        let maximize = maximize_button();

        let calendar_trouble = gtk::Button::new();
        calendar_trouble.add_css_class("flat");
        calendar_trouble.add_css_class("focus-calendar-trouble");
        calendar_trouble.set_visible(false);

        let end = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        end.append(&calendar_trouble);
        end.append(&sync_row);
        end.append(&menu_button);
        end.append(&maximize);
        end.append(&close);

        let top = gtk::CenterBox::new();
        top.add_css_class("focus-top-bar");
        let sections = [
            (CommandId::GoToMail, "Mail", "mail-unread-symbolic"),
            (
                CommandId::GoToCalendar,
                "Calendar",
                "x-office-calendar-symbolic",
            ),
            (CommandId::GoToToday, "Today", "weather-clear-symbolic"),
        ]
        .map(|(command, label, icon)| {
            let button = if command == CommandId::GoToToday {
                postio_widgets::widgets::button::icon_button(icon, label)
            } else {
                let content = adw::ButtonContent::builder()
                    .label(label)
                    .icon_name(icon)
                    .build();
                gtk::Button::builder().child(&content).build()
            };
            button.update_property(&[gtk::accessible::Property::Label(label)]);
            button.add_css_class("focus-section");
            button.set_widget_name(label);
            (command, button)
        });
        let switcher = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        switcher.add_css_class("linked");
        switcher.add_css_class("focus-sections");
        switcher.set_valign(gtk::Align::Center);
        for (_, button) in &sections {
            switcher.append(button);
        }
        let start = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        start.append(&compose);
        start.append(&switcher);
        top.set_start_widget(Some(&start));
        // A search's query takes the command field's place, at its width, so `/` opens the bar over
        // what it edits.
        let query_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        query_slot.set_width_request(480);
        query_slot.set_halign(gtk::Align::Center);
        query_slot.set_valign(gtk::Align::Center);
        let center = gtk::Stack::new();
        center.set_hhomogeneous(false);
        center.add_child(&field);
        center.add_child(&query_slot);
        center.set_visible_child(&field);
        top.set_center_widget(Some(&center));
        top.set_end_widget(Some(&end));

        let place = gtk::Button::new();
        postio_widgets::widgets::button::style(&place, Kind::Ghost, Size::Regular);
        place.add_css_class("focus-place");
        place.set_valign(gtk::Align::Center);
        let place_row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        let place_name = gtk::Label::new(Some("Inbox"));
        place_name.add_css_class("focus-place-name");
        let place_arrow = gtk::Image::from_icon_name("pan-down-symbolic");
        place_arrow.set_accessible_role(gtk::AccessibleRole::Presentation);
        let place_key = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        place_key.set_valign(gtk::Align::Center);
        place_row.append(&place_name);
        place_row.append(&place_arrow);
        place_row.append(&place_key);
        place.set_child(Some(&place_row));

        let counts_holder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        counts_holder.add_css_class("focus-counts");
        let counts = gtk::Label::new(None);
        counts.add_css_class("dim-label");
        counts_holder.append(&counts);

        let divider = gtk::Separator::new(gtk::Orientation::Vertical);
        divider.add_css_class("focus-strip-divider");

        let has_action = gtk::ToggleButton::new();
        postio_widgets::widgets::button::style(&has_action, Kind::Ghost, Size::Regular);
        has_action.add_css_class("focus-has-action");
        has_action.set_valign(gtk::Align::Center);
        let has_action_row = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        let flag = gtk::Image::from_icon_name(crate::places::HAS_ACTION_ICON);
        flag.set_accessible_role(gtk::AccessibleRole::Presentation);
        let has_action_label = gtk::Label::new(Some("Has action"));
        has_action_label.add_css_class("focus-has-action-label");
        let has_action_key = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        has_action_key.set_valign(gtk::Align::Center);
        has_action_row.append(&flag);
        has_action_row.append(&has_action_label);
        has_action_row.append(&has_action_key);
        has_action.set_child(Some(&has_action_row));

        let showing = gtk::Label::new(None);
        showing.add_css_class("dim-label");
        showing.add_css_class("focus-showing");
        showing.set_visible(false);

        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);

        let filtered_today = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        filtered_today.add_css_class("focus-filtered-today");
        filtered_today.set_visible(false);
        let filtered_today_label = gtk::Label::new(None);
        let filtered_today_key = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let filtered_today_words = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        filtered_today_words.append(&filtered_today_label);
        filtered_today_words.append(&filtered_today_key);
        let filtered_today_button = gtk::Button::new();
        filtered_today_button.add_css_class("flat");
        filtered_today_button.add_css_class("focus-filtered-today-button");
        filtered_today_button.set_child(Some(&filtered_today_words));
        filtered_today.append(&filtered_today_button);
        let digest_rules = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        digest_rules.add_css_class("focus-digest-rules");
        digest_rules.set_visible(false);
        let digest_rules_label = gtk::Label::new(None);
        let digest_rules_key = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let digest_rules_words = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        digest_rules_words.append(&digest_rules_label);
        digest_rules_words.append(&digest_rules_key);
        let digest_rules_button = gtk::Button::new();
        digest_rules_button.add_css_class("flat");
        digest_rules_button.add_css_class("focus-filtered-today-button");
        digest_rules_button.set_child(Some(&digest_rules_words));
        digest_rules.append(&digest_rules_button);
        let proposals = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        proposals.add_css_class("focus-proposals-waiting");
        proposals.set_visible(false);
        let proposals_label = gtk::Label::new(None);
        let proposals_key = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let proposals_words = gtk::Box::new(gtk::Orientation::Horizontal, S2);
        proposals_words.append(&proposals_label);
        proposals_words.append(&proposals_key);
        let proposals_button = gtk::Button::new();
        proposals_button.add_css_class("flat");
        proposals_button.add_css_class("focus-filtered-today-button");
        proposals_button.set_child(Some(&proposals_words));
        proposals.append(&proposals_button);

        let strip = gtk::Box::new(gtk::Orientation::Horizontal, S3);
        strip.add_css_class("focus-header-strip");
        strip.append(&place);
        strip.append(&counts_holder);
        strip.append(&divider);
        strip.append(&has_action);
        strip.append(&showing);
        strip.append(&spacer);
        strip.append(&filtered_today);
        strip.append(&digest_rules);
        strip.append(&proposals);

        let chrome = Rc::new(Chrome {
            top,
            strip,
            compose: compose.clone(),
            field: field.clone(),
            center,
            query_slot,
            close: close.clone(),
            maximize,
            field_keys,
            sync,
            calendar_trouble,
            sync_icon,
            place: place.clone(),
            place_name,
            place_key,
            counts,
            divider: divider.clone(),
            has_action: has_action.clone(),
            has_action_label,
            has_action_key,
            showing,
            filtered_today,
            filtered_today_label,
            filtered_today_key,
            filtered_today_button,
            digest_rules,
            digest_rules_label,
            digest_rules_key,
            proposals,
            proposals_label,
            proposals_key,
            handler: RefCell::default(),
            sections,
        });
        digest_rules_button.connect_clicked({
            let chrome = Rc::downgrade(&chrome);
            move |_| {
                if let Some(chrome) = chrome.upgrade() {
                    chrome.run(CommandId::GoToDigestRules);
                }
            }
        });
        proposals_button.connect_clicked({
            let chrome = Rc::downgrade(&chrome);
            move |_| {
                if let Some(chrome) = chrome.upgrade() {
                    chrome.run(CommandId::GoToProposals);
                }
            }
        });
        chrome.filtered_today_button.connect_clicked({
            let chrome = Rc::downgrade(&chrome);
            move |_| {
                if let Some(chrome) = chrome.upgrade() {
                    chrome.run(CommandId::GoToFiltered);
                }
            }
        });
        chrome.set_keymap(keymap);

        for (button, command) in [
            (compose, CommandId::Compose),
            (field, CommandId::Search),
            (place, CommandId::GoToFolders),
            (close, CommandId::Quit),
        ] {
            let weak = Rc::downgrade(&chrome);
            button.connect_clicked(move |_| {
                if let Some(chrome) = weak.upgrade() {
                    chrome.run(command);
                }
            });
        }
        for (command, button) in &chrome.sections {
            let (weak, command) = (Rc::downgrade(&chrome), *command);
            button.connect_clicked(move |_| {
                if let Some(chrome) = weak.upgrade() {
                    chrome.run(command);
                }
            });
        }
        chrome.show_section(postio_focus::Section::Mail);
        let weak = Rc::downgrade(&chrome);
        has_action.connect_clicked(move |_| {
            if let Some(chrome) = weak.upgrade() {
                chrome.run(CommandId::ToggleHasAction);
            }
        });
        chrome
    }

    pub fn show_section(&self, section: postio_focus::Section) {
        use postio_focus::Section;
        let on = [
            section == Section::Mail,
            section == Section::Calendar,
            section == Section::Today,
        ];
        for ((_, widget), on) in self.sections.iter().zip(on) {
            if on {
                widget.add_css_class("focus-section-active");
            } else {
                widget.remove_css_class("focus-section-active");
            }
            widget.update_state(&[gtk::accessible::State::Pressed(if on {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            })]);
        }
    }

    pub fn section_said(&self) -> String {
        self.sections
            .iter()
            .find(|(_, button)| button.has_css_class("focus-section-active"))
            .map(|(_, button)| button.widget_name().to_string())
            .unwrap_or_default()
    }

    pub fn field(&self) -> &gtk::Button {
        &self.field
    }

    pub fn center(&self) -> &gtk::Stack {
        &self.center
    }

    pub fn show_query(&self, query: Option<&gtk::Widget>) {
        match query {
            Some(query) => {
                if query.parent().as_ref() != Some(self.query_slot.upcast_ref()) {
                    if let Some(parent) = query.parent() {
                        if let Some(parent) = parent.downcast_ref::<gtk::Box>() {
                            parent.remove(query);
                        } else {
                            query.unparent();
                        }
                    }
                    while let Some(child) = self.query_slot.first_child() {
                        self.query_slot.remove(&child);
                    }
                    query.set_hexpand(true);
                    self.query_slot.append(query);
                }
                self.center.set_visible_child(&self.query_slot);
            }
            None => self.center.set_visible_child(&self.field),
        }
    }

    pub fn close_button(&self) -> &gtk::Button {
        &self.close
    }

    pub fn top_bar(&self) -> &gtk::CenterBox {
        &self.top
    }

    pub(crate) fn maximize(&self) -> &gtk::Button {
        &self.maximize
    }

    pub fn strip(&self) -> &gtk::Box {
        &self.strip
    }

    pub fn connect_command(&self, handler: impl Fn(CommandId) + 'static) {
        self.handler.replace(Some(Rc::new(handler)));
    }

    fn run(&self, command: CommandId) {
        let handler = self.handler.borrow().clone();
        if let Some(handler) = handler {
            handler(command);
        }
    }

    pub fn set_keymap(&self, keymap: &Keymap) {
        let compose = postio_ui::focus_row::compose_tooltip(
            hints::key(keymap, CommandId::Compose).as_deref(),
        );
        self.compose.set_tooltip_text(Some(&compose));
        while let Some(child) = self.field_keys.first_child() {
            self.field_keys.remove(&child);
        }
        for command in [CommandId::Search, CommandId::CommandPalette] {
            if let Some(key) = hints::key(keymap, command) {
                self.field_keys.append(&keyhint::framed_cap(&key));
            }
        }
        for ((_, button), tab) in self
            .sections
            .iter()
            .zip(postio_ui::calendar::screen::sections(keymap, false))
        {
            let tip = match &tab.key {
                Some(key) => format!("{} ({})", tab.label, hints::shortcut(key)),
                None => tab.label.clone(),
            };
            button.set_tooltip_text(Some(&tip));
        }
        if let Some((_, button)) = self.sections.last() {
            let tip = match hints::key(keymap, CommandId::GoToToday) {
                Some(key) => format!("Today ({})", hints::shortcut(&key)),
                None => "Today".to_owned(),
            };
            button.set_tooltip_text(Some(&tip));
        }
        caps_for(&self.place_key, keymap, CommandId::GoToFolders);
        caps_for(&self.has_action_key, keymap, CommandId::ToggleHasAction);
        caps_for(&self.filtered_today_key, keymap, CommandId::GoToFiltered);
        caps_for(&self.digest_rules_key, keymap, CommandId::GoToDigestRules);
        caps_for(&self.proposals_key, keymap, CommandId::GoToProposals);
    }

    pub fn set_proposals(&self, line: Option<&str>) {
        self.proposals_label.set_text(line.unwrap_or_default());
        self.proposals.set_visible(line.is_some());
    }

    pub fn proposals_said(&self) -> Option<String> {
        self.proposals
            .is_visible()
            .then(|| self.proposals_label.text().to_string())
    }

    pub fn set_digest_rules(&self, count: usize) {
        self.digest_rules_label
            .set_text(&postio_ui::focus_row::digest_rules(count));
        self.digest_rules.set_visible(count > 0);
    }

    /// `None` (filtering off) shows nothing.
    pub fn set_filtered_today(&self, count: Option<u32>) {
        match count {
            Some(count) => {
                self.filtered_today_label
                    .set_text(&postio_ui::filtered::today(count));
                self.filtered_today.set_visible(true);
            }
            None => self.filtered_today.set_visible(false),
        }
    }

    pub fn set_place(&self, name: &str) {
        self.place_name.set_text(name);
    }

    pub fn place(&self) -> String {
        self.place_name.text().to_string()
    }

    pub fn place_button(&self) -> &gtk::Button {
        &self.place
    }

    pub fn set_counts(&self, conversations: u32, unread: u32) {
        self.show_has_action(true);
        self.counts
            .set_text(&postio_ui::focus_row::strip_counts(conversations, unread));
    }

    /// No has-action toggle: it narrows the inbox, and its count is the inbox's.
    pub fn set_place_counts(&self, conversations: Option<u32>) {
        self.counts.set_text(
            &conversations
                .map(postio_ui::focus_row::place_counts)
                .unwrap_or_default(),
        );
        self.show_has_action(false);
    }

    pub fn counts_said(&self) -> String {
        self.counts.text().to_string()
    }

    pub fn has_action_shown(&self) -> bool {
        self.has_action.is_visible()
    }

    pub fn show_has_action(&self, shown: bool) {
        self.divider.set_visible(shown);
        self.has_action.set_visible(shown);
        if !shown {
            self.showing.set_visible(false);
        }
    }

    pub fn set_sync(&self, said: &str, icon: &str, detail: Option<&str>) {
        self.sync.set_text(said);
        self.sync_icon.set_icon_name(Some(icon));
        // Folders that cannot sync, and why (#1731): a tooltip for the pointer, the description for
        // a screen reader.
        self.sync.set_tooltip_text(detail);
        self.sync
            .update_property(&[gtk::accessible::Property::Description(
                detail.unwrap_or_default(),
            )]);
    }

    pub fn set_calendar_trouble(&self, line: Option<&str>) {
        self.calendar_trouble.set_label(
            &line
                .map(|line| format!("\u{25cf} {line}"))
                .unwrap_or_default(),
        );
        self.calendar_trouble.set_visible(line.is_some());
    }

    pub fn calendar_trouble(&self) -> Option<String> {
        self.calendar_trouble.is_visible().then(|| {
            self.calendar_trouble
                .label()
                .unwrap_or_default()
                .to_string()
        })
    }

    pub fn connect_calendar_trouble(&self, pressed: impl Fn() + 'static) {
        self.calendar_trouble.connect_clicked(move |_| pressed());
    }

    pub fn press_calendar_trouble(&self) {
        self.calendar_trouble.emit_clicked();
    }

    pub fn sync_said(&self) -> String {
        self.sync.text().to_string()
    }

    pub fn sync_detail(&self) -> Option<String> {
        self.sync.tooltip_text().map(|text| text.to_string())
    }

    pub fn set_has_action(&self, on: bool, label: &str, showing: Option<&str>) {
        self.has_action.set_active(on);
        self.has_action_label.set_text(label);
        match showing {
            Some(showing) => {
                self.showing.set_text(showing);
                self.showing.set_visible(true);
            }
            None => self.showing.set_visible(false),
        }
    }

    pub fn commands() -> Vec<CommandId> {
        BUTTONS
            .iter()
            .copied()
            .chain(MENU.iter().filter_map(|(_, command)| *command))
            .collect()
    }

    pub fn digest_rules_said(&self) -> Option<String> {
        self.digest_rules
            .is_visible()
            .then(|| self.digest_rules_label.text().to_string())
    }

    pub fn filtered_today_said(&self) -> Option<String> {
        self.filtered_today
            .is_visible()
            .then(|| self.filtered_today_label.text().to_string())
    }
}

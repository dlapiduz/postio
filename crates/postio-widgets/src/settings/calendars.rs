use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib;
use postio_ui::calendar::settings::{
    CalendarRow, CalendarsView, Control, REMINDERS, reminder_label,
};

use super::SettingsPanel;
use crate::widgets::{SettingsGroup, space};

#[derive(Clone)]
pub struct CalendarsHooks {
    pub opened: Rc<dyn Fn()>,
    pub changed: Rc<dyn Fn(Control)>,
}

fn words(title: &str, detail: Option<&str>) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, space::S1);
    words.set_hexpand(true);
    let label = gtk::Label::new(Some(title));
    label.add_css_class("postio-settings-switch-title");
    label.set_xalign(0.0);
    label.set_wrap(true);
    words.append(&label);
    if let Some(detail) = detail {
        let detail = gtk::Label::new(Some(detail));
        detail.add_css_class("dim-label");
        detail.set_xalign(0.0);
        detail.set_wrap(true);
        words.append(&detail);
    }
    words
}

fn switch_the_answer_redraws(
    on: bool,
    label: &str,
    enabled: bool,
    flipped: impl Fn() + 'static,
) -> gtk::Switch {
    let switch = gtk::Switch::new();
    switch.set_active(on);
    switch.set_sensitive(enabled);
    switch.set_valign(gtk::Align::Center);
    switch.update_property(&[gtk::accessible::Property::Label(label)]);
    switch.connect_state_set(move |switch, wanted| {
        if wanted != on {
            flipped();
        }
        switch.set_state(on);
        glib::Propagation::Stop
    });
    switch
}

impl SettingsPanel {
    pub fn connect_calendars(
        &self,
        opened: impl Fn() + 'static,
        changed: impl Fn(Control) + 'static,
    ) {
        self.imp().calendars_hooks.replace(Some(CalendarsHooks {
            opened: Rc::new(opened),
            changed: Rc::new(changed),
        }));
    }

    fn calendars_changed(&self) -> impl Fn(Control) + 'static {
        let changed = self
            .imp()
            .calendars_hooks
            .borrow()
            .as_ref()
            .map(|hooks| Rc::clone(&hooks.changed));
        move |control| {
            if let Some(changed) = &changed {
                changed(control);
            }
        }
    }

    fn calendar_row(&self, group: &SettingsGroup, row: &CalendarRow) {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, space::S3);
        line.add_css_class("postio-settings-switch-row");
        line.append(&words(&row.name, row.error.as_deref()));
        let labels: Vec<String> = REMINDERS
            .iter()
            .map(|minutes| reminder_label(*minutes))
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let reminder = gtk::DropDown::from_strings(&labels);
        reminder.set_valign(gtk::Align::Center);
        reminder.update_property(&[gtk::accessible::Property::Label(&format!(
            "{}'s reminder",
            row.name
        ))]);
        if let Some(at) = REMINDERS
            .iter()
            .position(|minutes| *minutes == row.minutes_before)
        {
            reminder.set_selected(at as u32);
        }
        let (changed, calendar, was) = (self.calendars_changed(), row.id, row.minutes_before);
        reminder.connect_selected_notify(move |dropdown| {
            if let Some(&minutes) = REMINDERS.get(dropdown.selected() as usize)
                && minutes != was
            {
                changed(Control::Reminder { calendar, minutes });
            }
        });
        line.append(&reminder);
        let show = gtk::Label::new(Some("Show"));
        show.add_css_class("dim-label");
        show.set_valign(gtk::Align::Center);
        line.append(&show);
        let changed = self.calendars_changed();
        line.append(&switch_the_answer_redraws(
            row.shown,
            &format!("Show {}", row.name),
            true,
            move || changed(Control::Shown(calendar)),
        ));
        group.control(&line);
    }

    pub fn show_calendars(&self, view: &CalendarsView) {
        let imp = self.imp();
        let pane = &imp.calendars_pane;
        while let Some(child) = pane.first_child() {
            pane.remove(&child);
        }
        let group = SettingsGroup::on(pane);
        for shown in &view.groups {
            group.section(&shown.title);
            let status = gtk::Label::new(Some(&shown.status));
            status.add_css_class("dim-label");
            status.set_xalign(0.0);
            status.set_wrap(true);
            group.note(&status);
            if let (Some(account), Some(on)) = (shown.account, &shown.switch) {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, space::S3);
                line.add_css_class("postio-settings-switch-row");
                line.append(&words(&on.label, None));
                let changed = self.calendars_changed();
                line.append(&switch_the_answer_redraws(
                    on.on,
                    &on.label,
                    on.enabled,
                    move || changed(Control::Account(account)),
                ));
                group.control(&line);
            }
            if let (Some(account), Some(field)) = (shown.account, &shown.address) {
                let entry = gtk::Entry::new();
                entry.set_text(&field.value);
                entry.set_placeholder_text(Some(&field.placeholder));
                entry.set_input_purpose(gtk::InputPurpose::Url);
                entry.update_property(&[gtk::accessible::Property::Label(&field.label)]);
                let changed = self.calendars_changed();
                entry.connect_activate(move |entry| {
                    changed(Control::Address {
                        account,
                        text: entry.text().to_string(),
                    })
                });
                let line = gtk::Box::new(gtk::Orientation::Vertical, space::S1);
                line.append(&words(&field.label, None));
                line.append(&entry);
                group.control(&line);
            }
            for row in &shown.calendars {
                self.calendar_row(&group, row);
            }
        }
        if let Some(error) = &view.error {
            let said = gtk::Label::new(Some(error));
            said.add_css_class("postio-settings-error");
            said.set_xalign(0.0);
            group.note(&said);
        }
        let foot = gtk::Label::new(Some(&view.reminders_note));
        foot.add_css_class("dim-label");
        foot.set_xalign(0.0);
        foot.set_wrap(true);
        group.note(&foot);
    }
}

//! The desktop's 12- or 24-hour clock, followed while Postio runs (#2421).

use gtk::gio;
use gtk::prelude::*;
use postio_ui::times::HourCycle;

use crate::window::FocusWindow;

const SCHEMA: &str = "org.gnome.desktop.interface";
const KEY: &str = "clock-format";

pub fn hour_cycle(format: &str) -> HourCycle {
    match format {
        "12h" => HourCycle::Twelve,
        _ => HourCycle::TwentyFour,
    }
}

/// `None` off GNOME: `gio::Settings::new` aborts on a schema that is not installed.
pub fn settings() -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?.lookup(SCHEMA, true)?;
    schema.has_key(KEY).then(|| gio::Settings::new(SCHEMA))
}

pub fn current(settings: &gio::Settings) -> HourCycle {
    hour_cycle(&settings.string(KEY))
}

/// Follows for as long as `settings` is held.
pub fn follow(settings: &gio::Settings, window: &FocusWindow) {
    let window = window.downgrade();
    settings.connect_changed(Some(KEY), move |settings, key| {
        if let Some(window) = window.upgrade() {
            window.desktop_clock_format(&settings.string(key));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_s_two_settings_name_the_two_clocks() {
        assert_eq!(hour_cycle("12h"), HourCycle::Twelve);
        assert_eq!(hour_cycle("24h"), HourCycle::TwentyFour);
        assert_eq!(hour_cycle(""), HourCycle::TwentyFour);
    }
}

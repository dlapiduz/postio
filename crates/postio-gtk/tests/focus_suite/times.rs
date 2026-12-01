use crate::support;

fn at(hours: i8) -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 9, 26, 21, 50, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .with_time_zone(jiff::tz::TimeZone::fixed(jiff::tz::offset(hours)))
}

fn drawn_texts(window: &postio_gtk::window::FocusWindow) -> Vec<String> {
    window
        .pane()
        .map(|pane| {
            pane.rows_on_screen()
                .iter()
                .flat_map(|row| row.drawn().texts)
                .collect()
        })
        .unwrap_or_default()
}

pub fn a_zone_change_redraws_the_rows_and_the_open_message_in_the_new_zone() {
    crate::gtk_case(async {
        postio_ui::clock::freeze(at(2));
        let (_fixture, window) = support::three_in_the_inbox().await;
        window.tick_clock();
        assert!(
            crate::settle_until(async || drawn_texts(&window).iter().any(|text| text == "15:59"))
                .await,
            "the newest row at 13:59 UTC reads 15:59 in UTC+2: {:?}",
            drawn_texts(&window)
        );
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        assert!(
            crate::settle_until(async || window
                .reading()
                .is_some_and(|reading| reading.date_said().contains("15:59")))
            .await,
            "the header says {:?}",
            window.reading().map(|reading| reading.date_said())
        );

        postio_ui::clock::freeze(at(-5));
        window.tick_clock();
        assert!(
            crate::settle_until(async || drawn_texts(&window).iter().any(|text| text == "08:59"))
                .await,
            "the row still reads the old zone: {:?}",
            drawn_texts(&window)
        );
        let said = window.reading().map(|reading| reading.date_said());
        assert!(
            said.as_deref().is_some_and(|said| said.contains("08:59")),
            "the header still reads the old zone: {said:?}"
        );
    });
}

/// `org.gnome.desktop.interface clock-format` reaches the controller, and what is drawn already
/// follows it without a restart (#2421).
pub fn the_desktop_s_twelve_hour_clock_redraws_the_rows_and_the_open_message() {
    crate::gtk_case(async {
        postio_ui::clock::freeze(at(2));
        let (_fixture, window) = support::three_in_the_inbox().await;
        window.tick_clock();
        assert!(
            crate::settle_until(async || drawn_texts(&window).iter().any(|text| text == "15:59"))
                .await,
            "{:?}",
            drawn_texts(&window)
        );
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        assert!(
            crate::settle_until(async || window
                .reading()
                .is_some_and(|reading| reading.date_said().contains("15:59")))
            .await,
            "the header says {:?}",
            window.reading().map(|reading| reading.date_said())
        );

        window.desktop_clock_format("12h");
        assert!(
            crate::settle_until(async || drawn_texts(&window).iter().any(|text| text == "3:59 PM"))
                .await,
            "the rows kept a 24-hour clock: {:?}",
            drawn_texts(&window)
        );
        let said = window.reading().map(|reading| reading.date_said());
        assert!(
            said.as_deref().is_some_and(|said| said.contains("3:59 PM")),
            "the header kept a 24-hour clock: {said:?}"
        );
    });
}

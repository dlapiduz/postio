use jiff::civil::Date;
use jiff::tz::{Offset, TimeZone};
use postio_config::KeyBindings;
use postio_config::paths::Platform;
use postio_core::{CommandId, Keymap};
use postio_model::calendar::{AgendaEntry, CalendarMark, EventStatus, RangeOccurrence};
use postio_model::ids::{CalendarId, EventId};
use postio_ui::calendar::card::CardLine;
use postio_ui::calendar::grid::{Moment, Occurrence, Reply};
use postio_ui::calendar::screen::{
    CalendarScreen, Frame, GridView, day_number, from_day_number, occurrences, range, screen,
    sections,
};

fn day(m: u32, d: u32) -> Date {
    jiff::civil::date(2026, m as i8, d as i8)
}

fn mac() -> Keymap {
    Keymap::resolve_on(&KeyBindings::default(), Platform::Apple)
}

fn timed(id: &str, title: &str, on: Date, from: (u16, u16), to: (u16, u16)) -> Occurrence {
    let mut event = Occurrence::timed(
        id,
        title,
        Moment::new(on, from.0, from.1),
        Moment::new(on, to.0, to.1),
    );
    event.calendar_name = "Work".to_owned();
    event.colour = "#2f7d5b".to_owned();
    event
}

fn week() -> Vec<Occurrence> {
    vec![
        timed("standup", "Atlas standup", day(9, 28), (9, 0), (9, 15)),
        timed("one", "1:1 Ada Moreno", day(9, 28), (11, 0), (11, 45)),
        timed("lunch", "Lunch with Ana", day(9, 28), (12, 30), (13, 15)),
        timed("vendor", "Vendor call", day(9, 29), (15, 0), (16, 0)),
        Occurrence::all_day("out", "Ben out", day(10, 1), day(10, 1)),
    ]
}

fn frame(view: GridView, anchor: Date, events: &[Occurrence]) -> Frame<'_> {
    Frame {
        view,
        anchor,
        now: Moment::new(day(9, 28), 11, 20),
        events,
        cursor: Some("one"),
        width: 1440.0,
        loaded: true,
        day_popover: false,
    }
}

fn drawn(view: GridView, anchor: Date) -> CalendarScreen {
    let events = week();
    screen(&frame(view, anchor, &events), &mac())
}

#[test]
fn plan_on_today_says_today_and_the_next_six_days() {
    let plan = drawn(GridView::Plan, day(9, 28));
    assert_eq!(plan.title, "Monday 28 September");
    assert_eq!(plan.subtitle, "Today and the next 6 days");

    let moved = drawn(GridView::Plan, day(10, 1));
    assert_eq!(moved.title, "Thursday 1 October");
    assert_eq!(moved.subtitle, "Thu 1 Oct and the next 6 days");
}

#[test]
fn week_and_month_name_their_period() {
    let week = drawn(GridView::Week, day(9, 30));
    assert_eq!(week.title, "Week 40");
    assert_eq!(week.subtitle, "28 September \u{2013} 4 October");

    let month = drawn(GridView::Month, day(10, 15));
    assert_eq!(month.title, "October 2026");
}

#[test]
fn day_s_subtitle_is_how_full_the_day_is() {
    let day_view = drawn(GridView::Day, day(9, 28));
    assert_eq!(day_view.title, "Monday 28 September");
    assert_eq!(day_view.subtitle, "3 meetings \u{b7} 7h 15m free");
}

#[test]
fn the_view_switcher_runs_day_plan_week_month_on_their_digits() {
    let plan = drawn(GridView::Plan, day(9, 28));
    let tabs: Vec<(&str, Option<&str>, bool)> = plan
        .views
        .iter()
        .map(|tab| (tab.label.as_str(), tab.key.as_deref(), tab.selected))
        .collect();
    assert_eq!(
        tabs,
        [
            ("Day", Some("1"), false),
            ("Plan", Some("2"), true),
            ("Week", Some("3"), false),
            ("Month", Some("4"), false),
        ]
    );
    assert_eq!(plan.views[2].command, CommandId::CalendarWeek);
    assert_eq!(plan.today_key.as_deref(), Some("."));
}

#[test]
fn plan_draws_the_anchor_380_wide_and_six_days_after_it() {
    let plan = drawn(GridView::Plan, day(9, 28));
    assert_eq!(plan.columns.len(), 7);
    let first = &plan.columns[0];
    assert_eq!((first.x, first.w), (44.0, 380.0));
    assert!(first.wide && first.today);
    assert_eq!((first.weekday.as_str(), first.date.as_str()), ("Mon", "28"));
    assert_eq!(first.day, day_number(day(9, 28)));
    assert_eq!(plan.columns[3].date, "1");
    assert!(
        plan.columns[1..]
            .iter()
            .all(|column| !column.wide && !column.today)
    );
}

#[test]
fn a_card_carries_its_place_its_lines_and_the_ring() {
    let plan = drawn(GridView::Plan, day(9, 28));
    let card = plan.columns[0]
        .cards
        .iter()
        .find(|card| card.id == "one")
        .expect("the 1:1 is drawn");
    assert_eq!((card.start_minute, card.end_minute), (660, 705));
    assert_eq!(
        card.y,
        11.0 * 62.0 + 1.0,
        "minutes from midnight at 62 an hour"
    );
    assert_eq!(card.lanes, 1);
    assert!(card.cursor);
    assert_eq!(
        card.lines,
        [
            CardLine::Title("1:1 Ada Moreno".to_owned()),
            CardLine::Time("11:00\u{2013}11:45 \u{b7} Work".to_owned()),
        ]
    );
    assert_eq!(
        card.accessible,
        "1:1 Ada Moreno, 11:00\u{2013}11:45, Work calendar"
    );
    assert_eq!(card.colour, "#2f7d5b");
    let others = plan
        .columns
        .iter()
        .flat_map(|c| &c.cards)
        .filter(|c| c.cursor);
    assert_eq!(others.count(), 1, "one ring on the grid");
}

#[test]
fn a_header_says_the_day_s_load_where_it_fits() {
    let plan = drawn(GridView::Plan, day(9, 28));
    assert_eq!(plan.columns[0].note, "3 meetings \u{b7} 7h 15m free");
    assert_eq!(plan.columns[1].note, "1h meetings");
    assert!(plan.columns[0].load.meeting > 0.19 && plan.columns[0].load.meeting < 0.2);
    assert_eq!(
        plan.columns[0].load.tooltip,
        "3 meetings, 1h 45m booked of 9h, 7h 15m free"
    );
}

#[test]
fn the_all_day_row_holds_its_chip_in_the_right_column() {
    let plan = drawn(GridView::Plan, day(9, 28));
    let thursday = &plan.columns[3];
    assert_eq!(thursday.all_day.len(), 1);
    assert_eq!(thursday.all_day[0].title, "Ben out");
    assert!(thursday.cards.is_empty());
    assert!(plan.columns[0].all_day.is_empty());
}

#[test]
fn the_now_line_is_on_today_s_column_with_its_time() {
    let plan = drawn(GridView::Plan, day(9, 28));
    let now = plan.now.expect("today is shown");
    assert_eq!(now.column, 0);
    assert_eq!(now.label, "11:20");
    assert_eq!(now.y, (11.0 * 60.0 + 20.0) * 62.0 / 60.0);

    assert!(drawn(GridView::Plan, day(10, 1)).now.is_none());
}

#[test]
fn the_hour_gutter_marks_every_hour_of_the_day() {
    let plan = drawn(GridView::Plan, day(9, 28));
    assert_eq!(plan.hours.len(), 24);
    assert_eq!(
        (plan.hours[9].y, plan.hours[9].label.as_str()),
        (558.0, "09:00")
    );
    assert_eq!(plan.day_height, 24.0 * 62.0);
    assert_eq!(plan.scroll_minute, 8 * 60);
}

#[test]
fn each_view_s_footer_names_its_keys_and_the_period_s_load() {
    let keys = |view| -> Vec<String> {
        drawn(view, day(9, 28))
            .footer
            .iter()
            .map(|hint| format!("{} {}", hint.key, hint.label))
            .collect()
    };
    assert_eq!(
        keys(GridView::Plan),
        [
            "h/l day",
            "j/k item",
            "Return open",
            "c new event",
            "1\u{2013}4 view"
        ]
    );
    assert_eq!(
        keys(GridView::Day),
        ["h/l day", "j/k item", "c new event", "1\u{2013}4 view"]
    );
    assert_eq!(
        keys(GridView::Month),
        [
            "h/l day",
            "j/k week",
            "Return open day",
            "c new event",
            "[/] month",
            "1\u{2013}4 view"
        ]
    );
    assert_eq!(
        drawn(GridView::Plan, day(9, 28)).summary,
        "This week: 2h 45m meetings"
    );
}

#[test]
fn plan_day_and_week_read_one_total_for_this_week() {
    let mut events = week();
    events.push(timed(
        "next",
        "Next week's review",
        day(10, 5),
        (10, 0),
        (12, 0),
    ));
    let tuesday = day(9, 29);
    let summary = |view| screen(&frame(view, tuesday, &events), &mac()).summary;
    assert_eq!(summary(GridView::Week), "This week: 2h 45m meetings");
    assert_eq!(
        summary(GridView::Plan),
        summary(GridView::Week),
        "Plan's columns reach next Monday, but its footer counts this week"
    );
    assert_eq!(summary(GridView::Day), summary(GridView::Week));
}

#[test]
fn an_empty_period_says_so_over_the_grid() {
    let screen = screen(&frame(GridView::Week, day(11, 16), &[]), &mac());
    assert_eq!(screen.empty.as_deref(), Some("Nothing on week 47."));
    assert!(screen.columns.iter().all(|column| column.cards.is_empty()));

    let loading = Frame {
        loaded: false,
        ..frame(GridView::Week, day(11, 16), &[])
    };
    assert_eq!(screen_of(&loading).empty, None);
}

fn screen_of(frame: &Frame<'_>) -> CalendarScreen {
    screen(frame, &mac())
}

#[test]
fn month_lays_out_its_weeks_with_the_ring_on_the_anchor_day() {
    let month = drawn(GridView::Month, day(10, 15));
    let grid = month.month.expect("Month draws its grid");
    assert_eq!(
        grid.weekdays,
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    );
    assert_eq!(grid.weeks.len(), 5);
    let first = &grid.weeks[0][0];
    assert_eq!((first.label.as_str(), first.in_month), ("28", false));
    assert_eq!(first.items[0].title, "Atlas standup");
    let ringed: Vec<i32> = grid
        .weeks
        .iter()
        .flatten()
        .filter(|cell| cell.cursor)
        .map(|cell| cell.day)
        .collect();
    assert_eq!(ringed, [day_number(day(10, 15))]);
    assert!(month.columns.is_empty());
    assert!(month.day_popover.is_none());
}

#[test]
fn month_s_day_popover_lists_that_day() {
    let events = week();
    let open = Frame {
        day_popover: true,
        ..frame(GridView::Month, day(9, 28), &events)
    };
    let popover = screen(&open, &mac()).day_popover.expect("open");
    assert_eq!(popover.title, "Monday 28 September");
    assert_eq!(popover.summary, "3 events \u{b7} 7h 15m free");
    let lines: Vec<(&str, &str)> = popover
        .lines
        .iter()
        .map(|line| (line.time.as_str(), line.title.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            ("09:00\u{2013}09:15", "Atlas standup"),
            ("11:00\u{2013}11:45", "1:1 Ada Moreno"),
            ("12:30\u{2013}13:15", "Lunch with Ana"),
        ]
    );
    let linux = Keymap::resolve_on(&KeyBindings::default(), Platform::Freedesktop);
    let keys: Vec<(String, String)> = screen(&open, &linux)
        .day_popover
        .expect("open")
        .keys
        .into_iter()
        .map(|hint| (hint.key, hint.label))
        .collect();
    assert_eq!(
        keys,
        [
            ("Return".to_owned(), "open day".to_owned()),
            ("c".to_owned(), "new event".to_owned())
        ]
    );
}

#[test]
fn week_falls_back_to_day_below_1024_wide() {
    let events = week();
    let narrow = Frame {
        width: 900.0,
        ..frame(GridView::Week, day(9, 28), &events)
    };
    let screen = screen(&narrow, &mac());
    assert_eq!(screen.drawn, GridView::Day);
    assert_eq!(screen.columns.len(), 1);
    assert!(screen.views[2].selected, "the switcher still says Week");
}

#[test]
fn day_keeps_room_for_the_detail_panel() {
    let day_view = drawn(GridView::Day, day(9, 28));
    assert_eq!(day_view.columns.len(), 1);
    assert_eq!(day_view.columns[0].w, 1440.0 - 44.0 - 480.0);
    assert_eq!(day_view.panel_width, 480.0);
    assert_eq!(drawn(GridView::Plan, day(9, 28)).panel_width, 0.0);
}

#[test]
fn each_view_reads_its_own_range() {
    assert_eq!(range(GridView::Plan, day(10, 1)), (day(10, 1), day(10, 8)));
    assert_eq!(range(GridView::Week, day(10, 1)), (day(9, 28), day(10, 5)));
    assert_eq!(range(GridView::Day, day(10, 1)), (day(9, 28), day(10, 5)));
    assert_eq!(
        range(GridView::Month, day(10, 15)),
        (day(9, 28), day(11, 2))
    );
    assert_eq!(
        range(GridView::Month, day(11, 15)),
        (day(10, 26), day(12, 7)),
        "November 2026 needs six weeks"
    );
}

#[test]
fn day_numbers_count_from_1970() {
    assert_eq!(day_number(jiff::civil::date(1970, 1, 2)), 1);
    assert_eq!(from_day_number(day_number(day(9, 28))), day(9, 28));
}

fn found(id: i64, start: jiff::Timestamp, minutes: i64, partstat: Option<&str>) -> RangeOccurrence {
    RangeOccurrence {
        entry: AgendaEntry {
            event: EventId::new(id),
            calendar: CalendarId::new(1),
            calendar_name: "Work".to_owned(),
            colour: Some("#2f7d5b".to_owned()),
            title: format!("Event {id}"),
            location: "Room 3B".to_owned(),
            start,
            end: start + jiff::SignedDuration::from_mins(minutes),
            all_day: false,
            floating: false,
            recurrence_id: None,
            status: EventStatus::Confirmed,
            my_partstat: partstat.map(str::to_owned),
            queued: false,
            conflict: false,
        },
        uid: format!("uid-{id}@example.com"),
        calendars: vec![CalendarMark {
            calendar: CalendarId::new(1),
            name: "Work".to_owned(),
            colour: Some("#2f7d5b".to_owned()),
            writable: true,
        }],
    }
}

#[test]
fn found_occurrences_are_read_on_the_reader_s_clock() {
    let zone = TimeZone::fixed(Offset::constant(-4));
    let at = |m: i8, d: i8, h: i8, min: i8| {
        jiff::civil::date(2026, m, d)
            .at(h, min, 0, 0)
            .to_zoned_datetime(zone.clone())
            .expect("a time in UTC-4")
            .timestamp()
    };
    let start = at(9, 28, 23, 30);
    let mut all_day = found(2, at(10, 1, 0, 0), 2 * 24 * 60, None);
    all_day.entry.all_day = true;
    let events = occurrences(&[found(1, start, 60, Some("NEEDS-ACTION")), all_day], &zone);

    let late = &events[0];
    assert_eq!(late.reply, Reply::NeedsAction);
    assert_eq!(late.detail, "Room 3B");
    assert_eq!(late.colour, "#2f7d5b");
    assert_eq!(
        late.when,
        postio_ui::calendar::grid::When::Timed {
            start: Moment::new(day(9, 28), 23, 30),
            end: Moment::new(day(9, 29), 0, 30),
        },
        "an evening in UTC-4 stays on the 28th"
    );
    assert_eq!(
        events[1].when,
        postio_ui::calendar::grid::When::AllDay {
            first: day(10, 1),
            last: day(10, 2),
        },
        "the end is exclusive, so a two-day event's last day is the 2nd"
    );
    assert_ne!(events[0].id, events[1].id);
}

#[test]
fn the_sections_name_their_keys_and_which_is_shown() {
    let tabs = sections(&mac(), true);
    let said: Vec<(&str, Option<&str>, bool)> = tabs
        .iter()
        .map(|tab| (tab.label.as_str(), tab.key.as_deref(), tab.selected))
        .collect();
    assert_eq!(
        said,
        [
            ("Mail", Some("cmd+1"), false),
            ("Calendar", Some("cmd+2"), true)
        ]
    );
    assert_eq!(tabs[1].command, CommandId::GoToCalendar);
}

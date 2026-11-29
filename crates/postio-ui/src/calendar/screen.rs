//! The Calendar section as one value: what Plan, Day, Week and Month draw, in strings, day
//! numbers, minutes and points, so a frontend positions rectangles and nothing else.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use postio_core::{CommandId, Keymap};
use postio_model::calendar::{AgendaEntry, RangeOccurrence};

use super::card::{self, CardLine};
use super::grid::{self, Moment, Occurrence, Reply, TimeAxis, When, days_after, days_between};
use super::load::{self, WorkDay};
use super::month;
use crate::hints::{self, Hint};

pub const HOUR_HEIGHT: f32 = 62.0;
pub const DETAIL_PANEL_WIDTH: f32 = 480.0;
/// Week needs seven readable columns; below this it is drawn as Day.
pub const NARROW_BELOW: f32 = 1024.0;
const FIRST_SHOWN_HOUR: u16 = 8;
const ALL_DAY_CHIPS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GridView {
    Day,
    #[default]
    Plan,
    Week,
    Month,
}

impl GridView {
    /// The switcher's order: shortest span first, the default second.
    pub const ALL: [GridView; 4] = [
        GridView::Day,
        GridView::Plan,
        GridView::Week,
        GridView::Month,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GridView::Day => "Day",
            GridView::Plan => "Plan",
            GridView::Week => "Week",
            GridView::Month => "Month",
        }
    }

    pub fn command(self) -> CommandId {
        match self {
            GridView::Day => CommandId::CalendarDay,
            GridView::Plan => CommandId::CalendarPlan,
            GridView::Week => CommandId::CalendarWeek,
            GridView::Month => CommandId::CalendarMonth,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CalendarScreen {
    pub view: GridView,
    /// What is drawn: Week below `NARROW_BELOW` is drawn as Day.
    pub drawn: GridView,
    pub anchor: i32,
    pub title: String,
    pub subtitle: String,
    pub views: Vec<ViewTab>,
    pub today_key: Option<String>,
    pub columns: Vec<DayColumn>,
    pub hours: Vec<HourMark>,
    /// Points from midnight to midnight.
    pub day_height: f32,
    /// The minute the timeline opens scrolled to.
    pub scroll_minute: u16,
    pub now: Option<NowLine>,
    /// Day's detail panel, kept empty until it has content.
    pub panel_width: f32,
    pub month: Option<MonthView>,
    pub day_popover: Option<DayPopover>,
    pub footer: Vec<Hint>,
    pub summary: String,
    pub empty: Option<String>,
    pub loaded: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewTab {
    pub view: GridView,
    pub label: String,
    pub command: CommandId,
    pub key: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SectionTab {
    pub label: String,
    pub command: CommandId,
    pub key: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LoadLine {
    /// Fractions of the working day, 0 to 1.
    pub meeting: f32,
    pub focus: f32,
    pub tooltip: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayColumn {
    pub day: i32,
    pub x: f32,
    pub w: f32,
    pub weekday: String,
    pub date: String,
    pub today: bool,
    /// Plan's anchor day, drawn wider on a faint background.
    pub wide: bool,
    pub weekend: bool,
    pub note: String,
    pub load: LoadLine,
    pub all_day: Vec<AllDayChip>,
    pub all_day_more: Option<String>,
    pub cards: Vec<CardView>,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AllDayChip {
    pub id: String,
    pub title: String,
    pub colour: String,
    pub continues_before: bool,
    pub continues_after: bool,
    pub cursor: bool,
    pub accessible: String,
}

/// `x` and `w` are inside the column; `y` and `h` are points from midnight.
#[derive(Debug, Clone, PartialEq)]
pub struct CardView {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub start_minute: u16,
    pub end_minute: u16,
    pub lane: u8,
    pub lanes: u8,
    pub lines: Vec<CardLine>,
    pub colour: String,
    /// An unanswered invitation.
    pub hatched: bool,
    pub narrow: bool,
    pub cursor: bool,
    pub continues_before: bool,
    pub continues_after: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HourMark {
    pub y: f32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NowLine {
    pub column: usize,
    pub y: f32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonthView {
    pub weekdays: Vec<String>,
    pub weeks: Vec<Vec<MonthCell>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonthCell {
    pub day: i32,
    pub label: String,
    pub in_month: bool,
    pub today: bool,
    pub weekend: bool,
    pub items: Vec<MonthItem>,
    pub more: Option<String>,
    pub load: f32,
    pub cursor: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonthItem {
    pub id: String,
    pub time: String,
    pub title: String,
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayPopover {
    pub day: i32,
    pub title: String,
    pub summary: String,
    pub lines: Vec<PopoverLine>,
    pub keys: Vec<Hint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PopoverLine {
    pub id: String,
    pub time: String,
    pub title: String,
    pub calendar: String,
    pub colour: String,
}

/// What the controller knows; `now` and `anchor` are wall-clock on the reader's zone.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    pub view: GridView,
    pub anchor: Date,
    pub now: Moment,
    /// In time order (`in_time_order`).
    pub events: &'a [Occurrence],
    pub cursor: Option<&'a str>,
    /// The grid's width in points, the hour gutter included.
    pub width: f32,
    pub loaded: bool,
    pub day_popover: bool,
}

fn epoch() -> Date {
    jiff::civil::date(1970, 1, 1)
}

/// Days since 1970-01-01: how a date crosses to a frontend.
pub fn day_number(date: Date) -> i32 {
    i32::try_from(days_between(epoch(), date)).unwrap_or(i32::MAX)
}

pub fn from_day_number(day: i32) -> Date {
    days_after(epoch(), i64::from(day))
}

fn monday_of(date: Date) -> Date {
    days_after(date, -i64::from(date.weekday().to_monday_zero_offset()))
}

/// The dates a view reads, end exclusive. Day reads its week, for the footer's week.
pub fn range(view: GridView, anchor: Date) -> (Date, Date) {
    match view {
        GridView::Plan => (anchor, days_after(anchor, 7)),
        GridView::Day | GridView::Week => {
            let monday = monday_of(anchor);
            (monday, days_after(monday, 7))
        }
        GridView::Month => {
            let first = anchor.first_of_month();
            let origin = monday_of(first);
            let next = days_after(first.last_of_month(), 1);
            let rows = (days_between(origin, next) + 6) / 7;
            (origin, days_after(origin, 7 * rows.max(5)))
        }
    }
}

/// The days a view draws as columns or cells, in order.
pub fn shown_days(view: GridView, anchor: Date) -> Vec<Date> {
    let (from, to) = match view {
        GridView::Day => (anchor, days_after(anchor, 1)),
        other => range(other, anchor),
    };
    days_from(from, to)
}

fn days_from(from: Date, to: Date) -> Vec<Date> {
    from.series(jiff::Span::new().days(1))
        .take_while(|day| *day < to)
        .collect()
}

/// The wall clock `at` shows on `zone`.
pub fn moment(at: jiff::Timestamp, zone: &TimeZone) -> Moment {
    let local = at.to_zoned_datetime(zone.clone());
    Moment {
        date: local.date(),
        minute: u16::try_from(i32::from(local.hour()) * 60 + i32::from(local.minute()))
            .unwrap_or(0),
    }
}

fn reply_of(partstat: Option<&str>) -> Reply {
    match partstat {
        Some("ACCEPTED") => Reply::Accepted,
        Some("TENTATIVE") => Reply::Tentative,
        Some("DECLINED") => Reply::Declined,
        Some("NEEDS-ACTION") => Reply::NeedsAction,
        _ => Reply::None,
    }
}

/// The occurrence's key on the grid and in the controller's cursor: its event and start, since a
/// repeating event has one id for many occurrences.
pub fn occurrence_key(entry: &AgendaEntry) -> String {
    format!("{}@{}", entry.event.get(), entry.start.as_second())
}

/// Wall-clock occurrences on `zone`, in time order.
pub fn occurrences(found: &[RangeOccurrence], zone: &TimeZone) -> Vec<Occurrence> {
    let mut events: Vec<Occurrence> = found
        .iter()
        .map(|found| {
            let entry = &found.entry;
            let mut event = if entry.all_day {
                let first = moment(entry.start, zone).date;
                let last = moment(
                    entry
                        .end
                        .checked_sub(jiff::SignedDuration::from_secs(1))
                        .unwrap_or(entry.end),
                    zone,
                )
                .date;
                Occurrence::all_day(
                    &occurrence_key(&found.entry),
                    &entry.title,
                    first,
                    last.max(first),
                )
            } else {
                Occurrence::timed(
                    &occurrence_key(&found.entry),
                    &entry.title,
                    moment(entry.start, zone),
                    moment(entry.end, zone),
                )
            };
            event.calendar_name = entry.calendar_name.clone();
            event.colour = entry.colour.clone().unwrap_or_default();
            event.reply = reply_of(entry.my_partstat.as_deref());
            event.detail = entry.location.clone();
            event
        })
        .collect();
    in_time_order(&mut events);
    events
}

fn span(event: &Occurrence) -> (Moment, Moment) {
    match &event.when {
        When::Timed { start, end } => (*start, *end),
        When::AllDay { first, last } => (
            Moment::new(*first, 0, 0),
            Moment::new(days_after(*last, 1), 0, 0),
        ),
    }
}

/// `j` order: start, then end, then title.
pub fn in_time_order(events: &mut [Occurrence]) {
    events.sort_by(|a, b| {
        let (a_start, a_end) = span(a);
        let (b_start, b_end) = span(b);
        a_start
            .cmp(&b_start)
            .then(a_end.cmp(&b_end))
            .then(a.title.cmp(&b.title))
            .then(a.id.cmp(&b.id))
    });
}

/// Whether the event is drawn on `day`, as a card or an all-day chip.
pub fn falls_on(event: &Occurrence, day: Date) -> bool {
    let (start, end) = span(event);
    let ends = if end.minute == 0 && end.date > start.date {
        days_after(end.date, -1)
    } else {
        end.date
    };
    start.date <= day && day <= ends
}

pub fn first_day(event: &Occurrence) -> Date {
    span(event).0.date
}

/// Over by `now`: its end is at or before it.
pub fn has_ended(event: &Occurrence, now: Moment) -> bool {
    span(event).1 <= now
}

pub fn is_all_day(event: &Occurrence) -> bool {
    matches!(event.when, When::AllDay { .. })
}

pub fn sections(keymap: &Keymap, calendar: bool) -> Vec<SectionTab> {
    let chord = |id: CommandId| {
        keymap
            .bindings(id)
            .iter()
            .find(|key| !key.contains(' '))
            .cloned()
    };
    vec![
        SectionTab {
            label: "Mail".to_owned(),
            command: CommandId::GoToMail,
            key: chord(CommandId::GoToMail),
            selected: !calendar,
        },
        SectionTab {
            label: "Calendar".to_owned(),
            command: CommandId::GoToCalendar,
            key: chord(CommandId::GoToCalendar),
            selected: calendar,
        },
    ]
}

fn axis() -> TimeAxis {
    TimeAxis {
        first_hour: 0,
        last_hour: 23,
        points_per_hour: HOUR_HEIGHT,
    }
}

fn long_date(date: Date, today: Date) -> String {
    if date.year() == today.year() {
        date.strftime("%A %-d %B").to_string()
    } else {
        date.strftime("%A %-d %B %Y").to_string()
    }
}

fn drawn_view(frame: &Frame<'_>) -> GridView {
    match frame.view {
        GridView::Week if frame.width < NARROW_BELOW => GridView::Day,
        view => view,
    }
}

pub fn screen(frame: &Frame<'_>, keymap: &Keymap) -> CalendarScreen {
    let today = frame.now.date;
    let drawn = drawn_view(frame);
    let work = WorkDay::default();
    let (title, subtitle) = titles(frame, today, &work);
    let views = GridView::ALL
        .into_iter()
        .map(|view| ViewTab {
            view,
            label: view.label().to_owned(),
            command: view.command(),
            key: hints::key(keymap, view.command()),
            selected: view == frame.view,
        })
        .collect();
    let mut screen = CalendarScreen {
        view: frame.view,
        drawn,
        anchor: day_number(frame.anchor),
        title,
        subtitle,
        views,
        today_key: hints::key(keymap, CommandId::CalendarToday),
        day_height: 24.0 * HOUR_HEIGHT,
        scroll_minute: FIRST_SHOWN_HOUR * 60,
        panel_width: if drawn == GridView::Day {
            DETAIL_PANEL_WIDTH
        } else {
            0.0
        },
        footer: footer(drawn, keymap),
        loaded: frame.loaded,
        ..CalendarScreen::default()
    };
    if drawn == GridView::Month {
        let grid = month::month_grid(frame.anchor, Weekday::Monday, today, frame.events, &work);
        screen.summary = grid.summary.clone();
        screen.month = Some(month_view(grid, frame.anchor));
        screen.day_popover = frame
            .day_popover
            .then(|| day_popover(frame.anchor, today, frame.events, &work, keymap));
    } else {
        let days = shown_days(drawn, frame.anchor);
        let width = frame.width - screen.panel_width;
        let view = match drawn {
            GridView::Day => grid::View::Day,
            GridView::Week => grid::View::Week,
            _ => grid::View::Plan,
        };
        let columns = grid::columns(view, width);
        screen.columns = days
            .iter()
            .zip(&columns)
            .map(|(day, column)| day_column(*day, *column, frame, drawn, &work))
            .collect();
        screen.hours = card::hour_marks(&axis())
            .into_iter()
            .map(|mark| HourMark {
                y: mark.y,
                label: mark.label,
            })
            .collect();
        screen.now = card::now_line(frame.now, &days, &columns, &axis()).map(|line| NowLine {
            column: line.column,
            y: line.y,
            label: line.label,
        });
        let (from, to) = range(drawn, frame.anchor);
        let week: Vec<load::DayLoad> = days_from(from, to)
            .into_iter()
            .map(|day| load::day_load(day, frame.events, &work))
            .collect();
        screen.summary = load::week_summary(&week);
        if let Some(cursor) = screen
            .columns
            .iter()
            .flat_map(|column| &column.cards)
            .find(|card| card.cursor)
        {
            let shown = FIRST_SHOWN_HOUR * 60..(FIRST_SHOWN_HOUR + 11) * 60;
            if !shown.contains(&cursor.start_minute) {
                screen.scroll_minute = cursor.start_minute.saturating_sub(30);
            }
        }
    }
    let nothing = frame.events.iter().all(|event| {
        !shown_days(drawn, frame.anchor)
            .iter()
            .any(|day| falls_on(event, *day))
    });
    if frame.loaded && nothing {
        screen.empty = Some(super::empty_line(&period_words(drawn, frame.anchor, today)));
    }
    screen
}

fn titles(frame: &Frame<'_>, today: Date, work: &WorkDay) -> (String, String) {
    let anchor = frame.anchor;
    match frame.view {
        GridView::Plan => {
            let from = if anchor == today {
                "Today".to_owned()
            } else {
                anchor.strftime("%a %-d %b").to_string()
            };
            (
                long_date(anchor, today),
                format!("{from} and the next 6 days"),
            )
        }
        GridView::Day => (
            long_date(anchor, today),
            load::day_load(anchor, frame.events, work).summary(),
        ),
        GridView::Week => {
            let monday = monday_of(anchor);
            let sunday = days_after(monday, 6);
            (
                format!("Week {}", anchor.iso_week_date().week()),
                format!(
                    "{} \u{2013} {}",
                    monday.strftime("%-d %B"),
                    sunday.strftime("%-d %B")
                ),
            )
        }
        GridView::Month => (anchor.strftime("%B %Y").to_string(), String::new()),
    }
}

fn period_words(view: GridView, anchor: Date, today: Date) -> String {
    match view {
        GridView::Day => long_date(anchor, today),
        GridView::Plan => "these seven days".to_owned(),
        GridView::Week => format!("week {}", anchor.iso_week_date().week()),
        GridView::Month => anchor.strftime("%B").to_string(),
    }
}

fn footer(view: GridView, keymap: &Keymap) -> Vec<Hint> {
    use CommandId as C;
    let views = hints::run(
        keymap,
        &[
            C::CalendarDay,
            C::CalendarPlan,
            C::CalendarWeek,
            C::CalendarMonth,
        ],
        "view",
    );
    let days = hints::pair(keymap, C::CalendarPreviousDay, C::CalendarNextDay, "day");
    let hints = match view {
        GridView::Month => vec![
            days,
            hints::pair(keymap, C::NextMessage, C::PrevMessage, "week"),
            hints::hint(keymap, C::OpenMessage, "open day"),
            hints::pair(keymap, C::CalendarPrevious, C::CalendarNext, "month"),
            views,
        ],
        GridView::Day => vec![
            days,
            hints::pair(keymap, C::NextMessage, C::PrevMessage, "item"),
            views,
        ],
        GridView::Plan | GridView::Week => vec![
            days,
            hints::pair(keymap, C::NextMessage, C::PrevMessage, "item"),
            hints::hint(keymap, C::OpenMessage, "open"),
            views,
        ],
    };
    hints.into_iter().flatten().collect()
}

fn day_column(
    day: Date,
    column: grid::Column,
    frame: &Frame<'_>,
    drawn: GridView,
    work: &WorkDay,
) -> DayColumn {
    let load = load::day_load(day, frame.events, work);
    let cursor = frame.cursor;
    let cards = grid::place_day(day, frame.events, column.w, &axis())
        .into_iter()
        .filter_map(|placed| {
            let event = frame.events.iter().find(|event| event.id == placed.id)?;
            let shown = card::card(event, placed.w, placed.h);
            Some(CardView {
                x: placed.x,
                y: placed.y,
                w: placed.w,
                h: placed.h,
                start_minute: placed.start_minute,
                end_minute: placed.end_minute,
                lane: u8::try_from(placed.lane).unwrap_or(u8::MAX),
                lanes: u8::try_from(placed.lanes).unwrap_or(u8::MAX),
                lines: shown.lines,
                colour: event.colour.clone(),
                hatched: shown.hatched,
                narrow: shown.narrow,
                cursor: cursor == Some(placed.id.as_str()),
                continues_before: placed.continues_before,
                continues_after: placed.continues_after,
                accessible: card::accessible_label(event),
                id: placed.id,
            })
        })
        .collect();
    let cell = grid::all_day_cells(&[day], frame.events, ALL_DAY_CHIPS)
        .pop()
        .unwrap_or_default();
    let all_day = cell
        .chips
        .into_iter()
        .filter_map(|chip| {
            let event = frame.events.iter().find(|event| event.id == chip.id)?;
            Some(AllDayChip {
                title: event.title.clone(),
                colour: event.colour.clone(),
                continues_before: chip.continues_before,
                continues_after: chip.continues_after,
                cursor: cursor == Some(chip.id.as_str()),
                accessible: card::accessible_label(event),
                id: chip.id,
            })
        })
        .collect();
    let today = day == frame.now.date;
    DayColumn {
        day: day_number(day),
        x: column.x,
        w: column.w,
        weekday: day.strftime("%a").to_string(),
        date: day.day().to_string(),
        today,
        wide: drawn == GridView::Plan && day == frame.anchor,
        weekend: matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday),
        note: load::header_note(&load, column.w),
        load: LoadLine {
            meeting: load.meeting_fraction(),
            focus: load.focus_fraction(),
            tooltip: load.tooltip(),
        },
        all_day,
        all_day_more: (cell.overflow > 0).then(|| format!("+{}", cell.overflow)),
        cards,
        accessible: format!("{}, {}", long_date(day, frame.now.date), load.tooltip()),
    }
}

fn month_view(grid: month::MonthGrid, anchor: Date) -> MonthView {
    let weekdays = grid
        .weeks
        .first()
        .map(|week| {
            week.iter()
                .map(|cell| cell.date.strftime("%a").to_string())
                .collect()
        })
        .unwrap_or_default();
    let weeks = grid
        .weeks
        .into_iter()
        .map(|week| {
            week.into_iter()
                .map(|cell| MonthCell {
                    day: day_number(cell.date),
                    cursor: cell.date == anchor,
                    label: cell.label,
                    in_month: cell.in_month,
                    today: cell.today,
                    weekend: cell.weekend,
                    items: cell
                        .items
                        .into_iter()
                        .map(|item| MonthItem {
                            id: item.id,
                            time: item.time,
                            title: item.title,
                            colour: item.colour,
                        })
                        .collect(),
                    more: cell.more_label,
                    load: cell.load.meeting_fraction(),
                    accessible: cell.accessible,
                })
                .collect()
        })
        .collect();
    MonthView { weekdays, weeks }
}

fn day_popover(
    day: Date,
    today: Date,
    events: &[Occurrence],
    work: &WorkDay,
    keymap: &Keymap,
) -> DayPopover {
    let lines: Vec<PopoverLine> = events
        .iter()
        .filter(|event| falls_on(event, day))
        .map(|event| PopoverLine {
            id: event.id.clone(),
            time: card::time_range(event),
            title: event.title.clone(),
            calendar: event.calendar_name.clone(),
            colour: event.colour.clone(),
        })
        .collect();
    let count = match lines.len() {
        1 => "1 event".to_owned(),
        n => format!("{n} events"),
    };
    let load = load::day_load(day, events, work);
    let free = match load.free_minutes() {
        0 => "no free time".to_owned(),
        minutes => format!("{} free", load::duration(minutes)),
    };
    DayPopover {
        day: day_number(day),
        title: long_date(day, today),
        summary: format!("{count} \u{b7} {free}"),
        lines,
        keys: hints::hint(keymap, CommandId::OpenMessage, "open day")
            .into_iter()
            .collect(),
    }
}

//! Calendar's section on the Mac: `FocusCalendar` carries the whole screen, laid out by
//! `postio_ui::calendar::screen`. Only strings, ids, day numbers, minutes, lanes, whole points and
//! enums cross, so no time library type reaches Swift (and the move to jiff never does).

use postio_ui::calendar::card::CardLine;
use postio_ui::calendar::screen::{self, CalendarScreen, GridView};

use crate::focus_surfaces::FocusHintFfi;
use crate::session::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CalendarViewFfi {
    Day,
    Plan,
    Week,
    Month,
}

impl From<GridView> for CalendarViewFfi {
    fn from(view: GridView) -> Self {
        match view {
            GridView::Day => CalendarViewFfi::Day,
            GridView::Plan => CalendarViewFfi::Plan,
            GridView::Week => CalendarViewFfi::Week,
            GridView::Month => CalendarViewFfi::Month,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SectionFfi {
    Mail,
    Calendar,
}

impl From<postio_focus::Section> for SectionFfi {
    fn from(section: postio_focus::Section) -> Self {
        match section {
            postio_focus::Section::Mail => SectionFfi::Mail,
            postio_focus::Section::Calendar => SectionFfi::Calendar,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SectionTabFfi {
    /// "Mail", "Calendar".
    pub label: String,
    /// The command a click runs through `invoke`.
    pub command: String,
    /// "cmd+1", as the keymap in force spells it.
    pub key: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarViewTabFfi {
    pub view: CalendarViewFfi,
    pub label: String,
    pub command: String,
    pub key: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CalendarCardLineFfi {
    Title {
        text: String,
    },
    /// "14:00–15:00 · Harbor team".
    Time {
        text: String,
    },
    /// The location or notes.
    Detail {
        text: String,
    },
    Avatars {
        initials: Vec<String>,
    },
}

impl From<CardLine> for CalendarCardLineFfi {
    fn from(line: CardLine) -> Self {
        match line {
            CardLine::Title(text) => CalendarCardLineFfi::Title { text },
            CardLine::Time(text) => CalendarCardLineFfi::Time { text },
            CardLine::Detail(text) => CalendarCardLineFfi::Detail { text },
            CardLine::Avatars(initials) => CalendarCardLineFfi::Avatars { initials },
        }
    }
}

/// `x` and `w` are points inside the column; `y` and `h` points from midnight at
/// `CalendarScreenFfi::hour_height` an hour.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarCardFfi {
    /// The occurrence's key, for `focus_calendar_pick`.
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub start_minute: u16,
    pub end_minute: u16,
    pub lane: u8,
    pub lanes: u8,
    pub lines: Vec<CalendarCardLineFfi>,
    /// The calendar's colour as stored (`#rrggbb`), or empty for none.
    pub colour: String,
    /// An unanswered invitation: hatched, with a thin outline.
    pub hatched: bool,
    pub narrow: bool,
    /// The ring.
    pub cursor: bool,
    pub continues_before: bool,
    pub continues_after: bool,
    /// "Title, time, calendar, your reply".
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarChipFfi {
    pub id: String,
    pub title: String,
    pub colour: String,
    pub continues_before: bool,
    pub continues_after: bool,
    pub cursor: bool,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarColumnFfi {
    /// Days since 1970-01-01.
    pub day: i32,
    pub x: i32,
    pub w: i32,
    /// "Mon".
    pub weekday: String,
    /// "28".
    pub date: String,
    pub today: bool,
    /// Plan's anchor: wider, on a faint background.
    pub wide: bool,
    pub weekend: bool,
    /// "6 meetings · 1h 30m free", or what fits.
    pub note: String,
    /// Meeting and focus time over the working day, in thousandths.
    pub meeting_permille: u16,
    pub focus_permille: u16,
    pub load_tooltip: String,
    pub all_day: Vec<CalendarChipFfi>,
    /// "+2", when the all-day row holds more than fits.
    pub all_day_more: Option<String>,
    pub cards: Vec<CalendarCardFfi>,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarHourFfi {
    pub y: i32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarNowFfi {
    /// Which column is today.
    pub column: u32,
    pub y: i32,
    /// "11:20".
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarMonthItemFfi {
    pub id: String,
    /// "14:00", or empty for an all-day event.
    pub time: String,
    pub title: String,
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarMonthCellFfi {
    pub day: i32,
    /// "28", or "Oct 1" on a month's first day.
    pub label: String,
    pub in_month: bool,
    pub today: bool,
    pub weekend: bool,
    pub items: Vec<CalendarMonthItemFfi>,
    /// "+2 more".
    pub more: Option<String>,
    pub load_permille: u16,
    pub cursor: bool,
    pub accessible: String,
}

/// Seven cells a row, Monday first.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarMonthFfi {
    pub weekdays: Vec<String>,
    pub cells: Vec<CalendarMonthCellFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarPopoverLineFfi {
    pub id: String,
    pub time: String,
    pub title: String,
    pub calendar: String,
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarDayPopoverFfi {
    pub day: i32,
    /// "Thursday 15 October".
    pub title: String,
    /// "3 events · 2h free".
    pub summary: String,
    pub lines: Vec<CalendarPopoverLineFfi>,
    pub keys: Vec<FocusHintFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarScreenFfi {
    pub view: CalendarViewFfi,
    /// What is drawn: Week too narrow for seven columns is drawn as Day.
    pub drawn: CalendarViewFfi,
    pub anchor: i32,
    /// "Monday 28 September", "Week 40", "October 2026".
    pub title: String,
    /// "Today and the next 6 days".
    pub subtitle: String,
    pub views: Vec<CalendarViewTabFfi>,
    pub today_command: String,
    pub today_key: Option<String>,
    /// The bar's arrows: a week back and on, or a month in Month.
    pub earlier_command: String,
    pub later_command: String,
    pub columns: Vec<CalendarColumnFfi>,
    pub hours: Vec<CalendarHourFfi>,
    pub hour_height: i32,
    pub day_height: i32,
    /// Where the timeline opens: 08:00, or the ringed event outside the working hours.
    pub scroll_minute: u16,
    pub now: Option<CalendarNowFfi>,
    /// Day's detail panel, kept empty for now.
    pub panel_width: i32,
    pub month: Option<CalendarMonthFfi>,
    pub day_popover: Option<CalendarDayPopoverFfi>,
    pub footer: Vec<FocusHintFfi>,
    /// "This week: 14h meetings".
    pub summary: String,
    /// "Nothing on week 47.", drawn over the empty grid.
    pub empty: Option<String>,
    pub loaded: bool,
}

fn points(value: f32) -> i32 {
    value.round() as i32
}

fn permille(fraction: f32) -> u16 {
    (fraction.clamp(0.0, 1.0) * 1000.0).round() as u16
}

impl From<CalendarScreen> for CalendarScreenFfi {
    fn from(screen: CalendarScreen) -> Self {
        use postio_core::CommandId;
        CalendarScreenFfi {
            view: screen.view.into(),
            drawn: screen.drawn.into(),
            anchor: screen.anchor,
            title: screen.title,
            subtitle: screen.subtitle,
            views: screen
                .views
                .into_iter()
                .map(|tab| CalendarViewTabFfi {
                    view: tab.view.into(),
                    label: tab.label,
                    command: tab.command.to_string(),
                    key: tab.key,
                    selected: tab.selected,
                })
                .collect(),
            today_command: CommandId::CalendarToday.to_string(),
            today_key: screen.today_key,
            earlier_command: CommandId::CalendarPrevious.to_string(),
            later_command: CommandId::CalendarNext.to_string(),
            columns: screen.columns.into_iter().map(column).collect(),
            hours: screen
                .hours
                .into_iter()
                .map(|mark| CalendarHourFfi {
                    y: points(mark.y),
                    label: mark.label,
                })
                .collect(),
            hour_height: points(screen::HOUR_HEIGHT),
            day_height: points(screen.day_height),
            scroll_minute: screen.scroll_minute,
            now: screen.now.map(|now| CalendarNowFfi {
                column: u32::try_from(now.column).unwrap_or(0),
                y: points(now.y),
                label: now.label,
            }),
            panel_width: points(screen.panel_width),
            month: screen.month.map(|month| CalendarMonthFfi {
                weekdays: month.weekdays,
                cells: month
                    .weeks
                    .into_iter()
                    .flatten()
                    .map(|cell| CalendarMonthCellFfi {
                        day: cell.day,
                        label: cell.label,
                        in_month: cell.in_month,
                        today: cell.today,
                        weekend: cell.weekend,
                        items: cell
                            .items
                            .into_iter()
                            .map(|item| CalendarMonthItemFfi {
                                id: item.id,
                                time: item.time,
                                title: item.title,
                                colour: item.colour,
                            })
                            .collect(),
                        more: cell.more,
                        load_permille: permille(cell.load),
                        cursor: cell.cursor,
                        accessible: cell.accessible,
                    })
                    .collect(),
            }),
            day_popover: screen.day_popover.map(|popover| CalendarDayPopoverFfi {
                day: popover.day,
                title: popover.title,
                summary: popover.summary,
                lines: popover
                    .lines
                    .into_iter()
                    .map(|line| CalendarPopoverLineFfi {
                        id: line.id,
                        time: line.time,
                        title: line.title,
                        calendar: line.calendar,
                        colour: line.colour,
                    })
                    .collect(),
                keys: popover.keys.into_iter().map(Into::into).collect(),
            }),
            footer: screen.footer.into_iter().map(Into::into).collect(),
            summary: screen.summary,
            empty: screen.empty,
            loaded: screen.loaded,
        }
    }
}

fn column(column: screen::DayColumn) -> CalendarColumnFfi {
    CalendarColumnFfi {
        day: column.day,
        x: points(column.x),
        w: points(column.w),
        weekday: column.weekday,
        date: column.date,
        today: column.today,
        wide: column.wide,
        weekend: column.weekend,
        note: column.note,
        meeting_permille: permille(column.load.meeting),
        focus_permille: permille(column.load.focus),
        load_tooltip: column.load.tooltip,
        all_day: column
            .all_day
            .into_iter()
            .map(|chip| CalendarChipFfi {
                id: chip.id,
                title: chip.title,
                colour: chip.colour,
                continues_before: chip.continues_before,
                continues_after: chip.continues_after,
                cursor: chip.cursor,
                accessible: chip.accessible,
            })
            .collect(),
        all_day_more: column.all_day_more,
        cards: column
            .cards
            .into_iter()
            .map(|card| CalendarCardFfi {
                id: card.id,
                x: points(card.x),
                y: points(card.y),
                w: points(card.w),
                h: points(card.h),
                start_minute: card.start_minute,
                end_minute: card.end_minute,
                lane: card.lane,
                lanes: card.lanes,
                lines: card.lines.into_iter().map(Into::into).collect(),
                colour: card.colour,
                hatched: card.hatched,
                narrow: card.narrow,
                cursor: card.cursor,
                continues_before: card.continues_before,
                continues_after: card.continues_after,
                accessible: card.accessible,
            })
            .collect(),
        accessible: column.accessible,
    }
}

#[uniffi::export]
impl Session {
    /// The calendar grid's width in points, the hour gutter included, whenever it changes; the
    /// screen comes back laid out for it.
    pub fn focus_calendar_width(&self, width: f64) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarWidth(width as f32));
    }

    /// A click on an event card or all-day chip: the ring moves there.
    pub fn focus_calendar_pick(&self, id: String) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarPick(id));
    }

    /// A click on a Month day, by its day number.
    pub fn focus_calendar_pick_day(&self, day: i32) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarPickDay(day));
    }

    /// The toolbar's Mail and Calendar control as it stands; `FocusSection` says when to ask again.
    pub fn focus_sections(&self) -> Vec<SectionTabFfi> {
        let driver = self.focus_driver();
        let calendar = driver.section() == postio_focus::Section::Calendar;
        screen::sections(&driver.keymap(), calendar)
            .into_iter()
            .map(|tab| SectionTabFfi {
                label: tab.label,
                command: tab.command.to_string(),
                key: tab.key,
                selected: tab.selected,
            })
            .collect()
    }
}

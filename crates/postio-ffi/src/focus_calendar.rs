use postio_ui::calendar::card::CardLine;
use postio_ui::calendar::screen::{self, CalendarScreen, GridView};

use crate::focus_surfaces::FocusHintFfi;
use crate::session::Session;

ffi_enum! {
    pub enum CalendarViewFfi from GridView {
        Day,
        Plan,
        Week,
        Month,
    }
}

ffi_enum! {
    pub enum WindowFfi <-> postio_focus::Window {
        Main,
        Calendar,
        Composer,
    }
}

ffi_enum! {
    pub enum SectionFfi from postio_focus::Section {
        Mail,
        Calendar,
        Today,
    }
}

ffi_record! {
    pub struct SectionTabFfi from screen::SectionTab {
        pub label: String,
        pub command: String => string,
        pub key: Option<String>,
        pub selected: bool,
    }
}

ffi_record! {
    pub struct CalendarViewTabFfi from screen::ViewTab {
        pub view: CalendarViewFfi => into,
        pub label: String,
        pub command: String => string,
        pub key: Option<String>,
        pub selected: bool,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CalendarCardLineFfi {
    Title { text: String },
    Time { text: String },
    Detail { text: String },
    Avatars { initials: Vec<String> },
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

ffi_record! {
    pub struct CalendarCardFfi from (card: screen::CardView) {
        pub id: String,
        pub x: i32 = points(card.x),
        pub y: i32 = points(card.y),
        pub w: i32 = points(card.w),
        pub h: i32 = points(card.h),
        pub start_minute: u16,
        pub end_minute: u16,
        pub lane: u8,
        pub lanes: u8,
        pub lines: Vec<CalendarCardLineFfi> => vec,
        pub colour: String,
        pub hatched: bool,
        pub narrow: bool,
        pub cursor: bool,
        pub continues_before: bool,
        pub continues_after: bool,
        pub accessible: String,
    }
}

ffi_record! {
    pub struct CalendarChipFfi from screen::AllDayChip {
        pub id: String,
        pub title: String,
        pub colour: String,
        pub continues_before: bool,
        pub continues_after: bool,
        pub cursor: bool,
        pub accessible: String,
    }
}

ffi_record! {
    pub struct CalendarColumnFfi from (column: screen::DayColumn) {
        pub day: i32,
        pub x: i32 = points(column.x),
        pub w: i32 = points(column.w),
        pub weekday: String,
        pub date: String,
        pub today: bool,
        pub wide: bool,
        pub weekend: bool,
        pub note: String,
        pub meeting_permille: u16 = permille(column.load.meeting),
        pub focus_permille: u16 = permille(column.load.focus),
        pub load_tooltip: String = column.load.tooltip,
        pub all_day: Vec<CalendarChipFfi> => vec,
        pub all_day_more: Option<String>,
        pub cards: Vec<CalendarCardFfi> => vec,
        pub accessible: String,
    }
}

ffi_record! {
    pub struct CalendarHourFfi from (mark: screen::HourMark) {
        pub y: i32 = points(mark.y),
        pub label: String,
    }
}

ffi_record! {
    pub struct CalendarNowFfi from (now: screen::NowLine) {
        pub column: u32 = u32::try_from(now.column).unwrap_or(0),
        pub y: i32 = points(now.y),
        pub label: String,
    }
}

ffi_record! {
    pub struct CalendarMonthItemFfi from screen::MonthItem {
        pub id: String,
        pub time: String,
        pub title: String,
        pub colour: String,
    }
}

ffi_record! {
    pub struct CalendarMonthCellFfi from (cell: screen::MonthCell) {
        pub day: i32,
        pub label: String,
        pub in_month: bool,
        pub today: bool,
        pub weekend: bool,
        pub items: Vec<CalendarMonthItemFfi> => vec,
        pub more: Option<String>,
        pub load_permille: u16 = permille(cell.load),
        pub cursor: bool,
        pub accessible: String,
    }
}

ffi_record! {
    pub struct CalendarMonthFfi from (month: screen::MonthView) {
        pub weekdays: Vec<String>,
        pub cells: Vec<CalendarMonthCellFfi> = month.weeks.into_iter().flatten().map(Into::into).collect(),
    }
}

ffi_record! {
    pub struct CalendarPopoverLineFfi from screen::PopoverLine {
        pub id: String,
        pub time: String,
        pub title: String,
        pub calendar: String,
        pub colour: String,
    }
}

ffi_record! {
    pub struct CalendarDayPopoverFfi from screen::DayPopover {
        pub day: i32,
        pub title: String,
        pub summary: String,
        pub lines: Vec<CalendarPopoverLineFfi> => vec,
        pub keys: Vec<FocusHintFfi> => vec,
    }
}

ffi_record! {
    pub struct CalendarScreenFfi from (screen: CalendarScreen) {
        pub view: CalendarViewFfi => into,
        pub drawn: CalendarViewFfi => into,
        pub anchor: i32,
        pub title: String,
        pub subtitle: String,
        pub views: Vec<CalendarViewTabFfi> => vec,
        pub today_command: String = postio_core::CommandId::CalendarToday.to_string(),
        pub today_key: Option<String>,
        pub earlier_command: String = postio_core::CommandId::CalendarPrevious.to_string(),
        pub later_command: String = postio_core::CommandId::CalendarNext.to_string(),
        pub columns: Vec<CalendarColumnFfi> => vec,
        pub hours: Vec<CalendarHourFfi> => vec,
        pub hour_height: i32 = points(screen::HOUR_HEIGHT),
        pub day_height: i32 = points(screen.day_height),
        pub scroll_minute: u16,
        pub now: Option<CalendarNowFfi> => opt,
        pub panel_width: i32 = points(screen.panel_width),
        pub month: Option<CalendarMonthFfi> => opt,
        pub day_popover: Option<CalendarDayPopoverFfi> => opt,
        pub footer: Vec<FocusHintFfi> => vec,
        pub summary: String,
        pub empty: Option<String>,
        pub loaded: bool,
    }
}

fn points(value: f32) -> i32 {
    value.round() as i32
}

fn permille(fraction: f32) -> u16 {
    (fraction.clamp(0.0, 1.0) * 1000.0).round() as u16
}

#[uniffi::export]
impl Session {
    pub fn focus_restore_calendar_window(&self) {
        self.focus_driver().restore_calendar_window();
    }

    pub fn focus_window_focused(&self, window: WindowFfi) {
        self.focus_driver()
            .input(postio_focus::Input::WindowFocused(window.into()));
    }

    pub fn focus_calendar_width(&self, width: f64) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarWidth(width as f32));
    }

    pub fn focus_calendar_pick(&self, id: String) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarPick(id));
    }

    pub fn focus_reminder_open(&self, event: i64, starts_ms: i64) {
        let Ok(starts) = jiff::Timestamp::from_millisecond(starts_ms) else {
            return;
        };
        self.focus_driver()
            .input(postio_focus::Input::ReminderOpened {
                event: postio_model::ids::EventId::new(event),
                starts,
            });
    }

    pub fn focus_reminder_snooze(&self, event: i64, starts_ms: i64, due_ms: i64) {
        let (Ok(starts), Ok(due)) = (
            jiff::Timestamp::from_millisecond(starts_ms),
            jiff::Timestamp::from_millisecond(due_ms),
        ) else {
            return;
        };
        self.focus_driver()
            .input(postio_focus::Input::ReminderSnoozed {
                event: postio_model::ids::EventId::new(event),
                starts,
                due,
            });
    }

    pub fn focus_calendars_turn_off(&self, account: i64) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarsTurnOff(
                postio_model::ids::AccountId::new(account),
            ));
    }

    pub fn focus_today_point(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::TodayPoint(index));
    }

    pub fn focus_calendar_pick_day(&self, day: i32) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarPickDay(day));
    }

    pub fn focus_sections(&self) -> Vec<SectionTabFfi> {
        let driver = self.focus_driver();
        let selected = match driver.section() {
            postio_focus::Section::Mail => postio_core::CommandId::GoToMail,
            postio_focus::Section::Calendar => postio_core::CommandId::GoToCalendar,
            postio_focus::Section::Today => postio_core::CommandId::GoToToday,
        };
        screen::all_sections(&driver.keymap(), selected)
            .into_iter()
            .map(Into::into)
            .collect()
    }
}

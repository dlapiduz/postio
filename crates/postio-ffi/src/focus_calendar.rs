use postio_ui::calendar::card::CardLine;
use postio_ui::calendar::screen::{self, CalendarScreen, GridView};
use postio_ui::calendar::{conflict, detail, popover};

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
    pub struct CalendarVerbFfi from (verb: detail::Verb) {
        pub command: String = verb.command.to_string(),
        pub label: String = verb.label,
        pub key: Option<String> = verb.key,
        pub primary: bool = verb.primary,
    }
}

ffi_record! {
    pub struct CalendarPersonFfi from detail::PersonRow {
        pub initials: String,
        pub name: String,
        pub note: String,
        pub answer: String,
        pub tentative: bool,
    }
}

ffi_record! {
    pub struct CalendarWhereFfi from detail::WhereRow {
        pub call: bool,
        pub text: String,
        pub note: String,
    }
}

ffi_record! {
    pub struct CalendarRelatedFfi from (row: detail::RelatedRow) {
        pub message: i64 = row.message.get(),
        pub subject: String = row.subject,
        pub detail: String = row.detail,
    }
}

ffi_record! {
    pub struct CalendarPrivateNoteFfi from detail::PrivateNote {
        pub heading: String,
        pub text: String,
        pub said: String,
    }
}

ffi_record! {
    /// Day's panel for the event under the cursor (screens 02 and 10).
    pub struct CalendarDetailFfi from detail::DetailPanel {
        pub event: String,
        pub colour: String,
        pub calendar_line: String,
        pub title: String,
        pub when: String,
        pub countdown: Option<String>,
        pub verbs: Vec<CalendarVerbFfi> => vec,
        pub people_heading: Option<String>,
        pub people: Vec<CalendarPersonFfi> => vec,
        pub where_rows: Vec<CalendarWhereFfi> => vec,
        pub notes: String,
        pub related_heading: Option<String>,
        pub related: Vec<CalendarRelatedFfi> => vec,
        pub empty: Option<String>,
        pub banner: Option<String>,
        #[uniffi(default = None)]
        pub private_note: Option<CalendarPrivateNoteFfi> => opt,
    }
}

ffi_record! {
    pub struct CalendarOverlapFfi from detail::Overlap {
        pub event: String,
        pub title: String,
        pub time: String,
        pub colour: String,
        pub mine: bool,
    }
}

ffi_record! {
    /// Anchored to the unanswered invitation `event` (screen 06).
    pub struct CalendarInvitationFfi from detail::InvitationPopover {
        pub event: String,
        pub colour: String,
        pub calendar_line: String,
        pub title: String,
        pub when: String,
        pub overlaps_heading: Option<String>,
        pub overlaps: Vec<CalendarOverlapFfi> => vec,
        pub people_heading: Option<String>,
        pub people: Vec<CalendarPersonFfi> => vec,
        pub verbs: Vec<CalendarVerbFfi> => vec,
        pub move_key: Option<FocusHintFfi> => opt,
        pub mail: Option<CalendarRelatedFfi> => opt,
        pub keys: Vec<FocusHintFfi> => vec,
    }
}

ffi_record! {
    pub struct CalendarsRowFfi from (row: popover::PopoverRow) {
        pub id: i64 = row.id.get(),
        pub key: Option<String> = row.key,
        pub name: String = row.name,
        pub colour: String = row.colour,
        pub shown: bool = row.shown,
        pub note: String = row.note,
    }
}

ffi_record! {
    pub struct CalendarsGroupFfi from popover::PopoverGroup {
        pub heading: String,
        pub rows: Vec<CalendarsRowFfi> => vec,
    }
}

ffi_record! {
    /// The Calendars popover under "Calendars N of M" (screen 07).
    pub struct CalendarsPopoverFfi from popover::CalendarsPopover {
        pub title: String,
        pub groups: Vec<CalendarsGroupFfi> => vec,
        pub keys: Vec<FocusHintFfi> => vec,
    }
}

ffi_enum! {
    pub enum ConflictSideFfi <-> postio_model::calendar::ConflictSide {
        Mine,
        Theirs,
    }
}

ffi_record! {
    pub struct ConflictRowFfi from (row: conflict::ConflictTableRow) {
        pub label: String = row.label,
        pub mine: String = row.mine,
        pub theirs: String = row.theirs,
        pub differs: bool = row.differs,
        pub chosen: Option<ConflictSideFfi> = row.chosen.map(Into::into),
        pub here: bool = row.here,
    }
}

ffi_record! {
    /// The per-field conflict (screen 12); a button's hint carries the command it runs.
    pub struct ConflictTableFfi from (table: conflict::ConflictTable) {
        pub title: String = table.title,
        pub line: String = table.line,
        pub mine_heading: String = table.mine_heading,
        pub theirs_heading: String = table.theirs_heading,
        pub rows: Vec<ConflictRowFfi> = table.rows.into_iter().map(Into::into).collect(),
        pub foot: String = table.foot,
        pub buttons: Vec<FocusHintFfi> = table
            .buttons
            .into_iter()
            .map(|(command, hint)| {
                FocusHintFfi::from(postio_ui::hints::Hint {
                    command: Some(command),
                    ..hint
                })
            })
            .collect(),
        pub keys: Vec<FocusHintFfi> = table.keys.into_iter().map(Into::into).collect(),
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
        #[uniffi(default = None)]
        pub detail: Option<CalendarDetailFfi> => opt,
        #[uniffi(default = None)]
        pub invitation: Option<CalendarInvitationFfi> => opt,
        /// "Calendars 6 of 7", the bar's chip; `calendars_command` opens its popover.
        #[uniffi(default = None)]
        pub calendars: Option<String>,
        #[uniffi(default = None)]
        pub calendars_key: Option<String>,
        #[uniffi(default = "calendars_popover")]
        pub calendars_command: String = postio_core::CommandId::CalendarsPopover.to_string(),
        #[uniffi(default = None)]
        pub popover: Option<CalendarsPopoverFfi> => opt,
        #[uniffi(default = None)]
        pub conflict: Option<ConflictTableFfi> => opt,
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

    /// A card let go of over `minute` of `day`: the move card opens with that time written.
    pub fn focus_calendar_event_dropped(&self, id: String, day: i32, minute: u16) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarEventDropped {
                event: id,
                day,
                minute,
            });
    }

    /// A card's lower edge dragged until it lasts `minutes`: its editor opens with that length.
    pub fn focus_calendar_event_stretched(&self, id: String, minutes: u16) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarEventStretched { event: id, minutes });
    }

    /// A related-mail row of Day's panel was chosen: it opens in Mail.
    pub fn focus_calendar_open_mail(&self, message: i64) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarOpenMail(
                postio_model::ids::MessageId::new(message),
            ));
    }

    /// A click on one side of a conflict's row chooses it for the mix.
    pub fn focus_conflict_pick(&self, row: u32, side: ConflictSideFfi) {
        self.focus_driver()
            .input(postio_focus::Input::ConflictPick(row as usize, side.into()));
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

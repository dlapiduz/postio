use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone, Timelike};
use postio_core::CommandId;
use postio_ui::calendar::grid::{Moment, Occurrence, When};
use postio_ui::calendar::screen::{self, Frame, GridView};

use crate::cursor::Rows;
use crate::feed::Step;
use crate::{FocusController, Intent, Reply, Request};

/// `Input::Timer` with this token moves the now line; apart from the composer's small counts and
/// the higher bits the list and reader use.
pub(crate) const NOW_TIMER: u64 = 1 << 61;
const DESIGN_WIDTH: f32 = 1440.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Mail,
    Calendar,
}

/// Where the ring goes once the events it is chosen from are known.
#[derive(Debug, Clone)]
enum Aim {
    NextNotOver,
    FirstOn(NaiveDate),
    After(Order),
    Before(Order),
    Keep(String),
}

type Order = (Moment, Moment, String, String);

fn order(event: &Occurrence) -> Order {
    let (start, end) = match &event.when {
        When::Timed { start, end } => (*start, *end),
        When::AllDay { first, last } => (
            Moment::new(*first, 0, 0),
            Moment::new(*last + Duration::days(1), 0, 0),
        ),
    };
    (start, end, event.title.clone(), event.id.clone())
}

#[derive(Debug)]
pub(crate) struct Grid {
    view: GridView,
    anchor: NaiveDate,
    cursor: Option<String>,
    events: Vec<Occurrence>,
    read: Option<(NaiveDate, NaiveDate)>,
    loaded: bool,
    stamp: u64,
    aim: Option<Aim>,
    came_from: Option<(GridView, NaiveDate)>,
    day_popover: bool,
}

impl Grid {
    fn new(today: NaiveDate) -> Self {
        Grid {
            view: GridView::Plan,
            anchor: today,
            cursor: None,
            events: Vec::new(),
            read: None,
            loaded: false,
            stamp: 0,
            aim: Some(Aim::NextNotOver),
            came_from: None,
            day_popover: false,
        }
    }

    fn visible(&self) -> Vec<&Occurrence> {
        let days = screen::shown_days(self.view, self.anchor);
        self.events
            .iter()
            .filter(|event| days.iter().any(|day| screen::falls_on(event, *day)))
            .collect()
    }

    fn ringed(&self) -> Option<&Occurrence> {
        let key = self.cursor.as_deref()?;
        self.events.iter().find(|event| event.id == key)
    }

    fn aim_at(&mut self, now: Moment) {
        let Some(aim) = self.aim.take() else {
            return;
        };
        if self.view == GridView::Month {
            return;
        }
        let anchor = self.anchor;
        let visible = self.visible();
        let kept = self
            .cursor
            .as_deref()
            .filter(|key| visible.iter().any(|event| event.id == *key))
            .map(str::to_owned);
        let first_on = |day: NaiveDate| {
            let on: Vec<&&Occurrence> = visible
                .iter()
                .filter(|event| screen::falls_on(event, day))
                .collect();
            on.iter()
                .find(|event| !screen::is_all_day(event))
                .or(on.first())
                .map(|event| event.id.clone())
        };
        let pick = match aim {
            Aim::NextNotOver => visible
                .iter()
                .find(|event| !screen::is_all_day(event) && !screen::has_ended(event, now))
                .or_else(|| visible.iter().find(|event| !screen::has_ended(event, now)))
                .or_else(|| visible.last())
                .map(|event| event.id.clone()),
            Aim::FirstOn(day) => first_on(day).or(kept),
            Aim::After(from) => visible
                .iter()
                .find(|event| order(event) > from)
                .map(|event| event.id.clone())
                .or(kept),
            Aim::Before(from) => visible
                .iter()
                .rev()
                .find(|event| order(event) < from)
                .map(|event| event.id.clone())
                .or(kept),
            Aim::Keep(key) => visible
                .iter()
                .any(|event| event.id == key)
                .then_some(key)
                .or_else(|| first_on(anchor)),
        };
        self.cursor = pick;
    }
}

#[derive(Debug)]
pub(crate) struct Grids {
    state: Option<Grid>,
    width: f32,
    ticking: bool,
}

impl Default for Grids {
    fn default() -> Self {
        Grids {
            state: None,
            width: DESIGN_WIDTH,
            ticking: false,
        }
    }
}

fn day_start(day: NaiveDate) -> chrono::DateTime<chrono::Utc> {
    let midnight = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .map_or_else(|| midnight.and_utc(), |at| at.to_utc())
}

fn moment(at: chrono::DateTime<Local>) -> Moment {
    Moment {
        date: at.date_naive(),
        minute: u16::try_from(at.hour() * 60 + at.minute()).unwrap_or(0),
    }
}

fn months_on(day: NaiveDate, months: i32) -> NaiveDate {
    let by = chrono::Months::new(months.unsigned_abs());
    let shifted = if months >= 0 {
        day.checked_add_months(by)
    } else {
        day.checked_sub_months(by)
    };
    shifted.unwrap_or(day)
}

fn step_of(view: GridView) -> Duration {
    match view {
        GridView::Week => Duration::days(7),
        _ => Duration::days(1),
    }
}

impl FocusController {
    pub fn section(&self) -> Section {
        if self.grid_shown() {
            Section::Calendar
        } else {
            Section::Mail
        }
    }

    fn grid_shown(&self) -> bool {
        self.policy.caps.calendar_grids && self.calendar.is_some() && self.grids.state.is_some()
    }

    /// `at` opens Day on an event found elsewhere; otherwise Calendar comes back as it was left,
    /// or on Plan and today the first time.
    pub(crate) fn open_grid(&mut self, at: Option<(NaiveDate, String)>) -> Vec<Step> {
        let shown = self.calendar.is_some();
        let mut steps = self.calendar_up();
        let today = self.now().date_naive();
        let grid = self.grids.state.get_or_insert_with(|| Grid::new(today));
        if let Some((day, key)) = at {
            grid.view = GridView::Day;
            grid.anchor = day;
            grid.came_from = None;
            grid.day_popover = false;
            grid.cursor = Some(key.clone());
            grid.aim = Some(Aim::Keep(key));
        } else if shown {
            return steps;
        } else if let Some(key) = grid.cursor.clone() {
            grid.aim = Some(Aim::Keep(key));
        }
        if !shown {
            steps.push(Step::Show(Intent::Section(Section::Calendar)));
        }
        steps.extend(self.grid_read(true));
        steps.extend(self.draw_grid());
        steps.extend(self.arm_tick());
        steps
    }

    /// Reads the view's range when it is not the one held, or always when `again`; otherwise
    /// aims the ring at what is held.
    fn grid_read(&mut self, again: bool) -> Vec<Step> {
        let now = moment(self.now());
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        let range = screen::range(grid.view, grid.anchor);
        if !again && grid.read == Some(range) && grid.loaded {
            grid.aim_at(now);
            return Vec::new();
        }
        grid.stamp += 1;
        grid.read = Some(range);
        vec![Step::Ask(Request::CalendarRange {
            from: day_start(range.0),
            to: day_start(range.1),
            stamp: grid.stamp,
        })]
    }

    fn arm_tick(&mut self) -> Vec<Step> {
        if self.grids.ticking {
            return Vec::new();
        }
        self.grids.ticking = true;
        let second = u64::from(self.now().second()).min(59);
        vec![Step::Timer {
            token: NOW_TIMER,
            after: std::time::Duration::from_secs(60 - second),
        }]
    }

    pub(crate) fn grid_tick(&mut self) -> Vec<Step> {
        self.grids.ticking = false;
        if !self.grid_shown() {
            return Vec::new();
        }
        let mut steps = self.draw_grid();
        steps.extend(self.arm_tick());
        steps
    }

    pub(crate) fn grid_width(&mut self, width: f32) -> Vec<Step> {
        self.grids.width = width;
        self.draw_grid()
    }

    pub(crate) fn grid_pick(&mut self, key: String) -> Vec<Step> {
        if !self.grid_shown() {
            return Vec::new();
        }
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        if !grid.events.iter().any(|event| event.id == key) {
            return Vec::new();
        }
        grid.cursor = Some(key);
        self.draw_grid()
    }

    pub(crate) fn grid_pick_day(&mut self, day: i32) -> Vec<Step> {
        if !self.grid_shown() {
            return Vec::new();
        }
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        grid.anchor = screen::from_day_number(day);
        grid.day_popover = false;
        self.grid_moved()
    }

    fn grid_moved(&mut self) -> Vec<Step> {
        let mut steps = self.grid_read(false);
        steps.extend(self.draw_grid());
        steps
    }

    pub(crate) fn grid_reply(&mut self, reply: Reply) -> Vec<Step> {
        let Reply::CalendarRange { stamp, answer } = reply else {
            return Vec::new();
        };
        let now = moment(self.now());
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        if stamp != grid.stamp {
            return Vec::new();
        }
        match answer {
            Ok(found) => grid.events = screen::occurrences(&found, &Local),
            Err(error) => tracing::warn!(%error, "the calendar's range was not read"),
        }
        grid.loaded = true;
        grid.aim_at(now);
        self.draw_grid()
    }

    pub(crate) fn grid_heard(&mut self) -> Vec<Step> {
        let shown = self.grid_shown();
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        grid.aim = grid.cursor.clone().map(Aim::Keep);
        if shown {
            self.grid_read(true)
        } else {
            grid.read = None;
            Vec::new()
        }
    }

    pub(crate) fn grid_at_root(&self) -> bool {
        self.grids
            .state
            .as_ref()
            .is_none_or(|grid| grid.came_from.is_none() && !grid.day_popover)
    }

    pub(crate) fn grid_command(&mut self, id: CommandId, rows: &dyn Rows) -> Option<Vec<Step>> {
        use CommandId as C;
        if matches!(id, C::Search | C::CommandPalette) {
            return self.going(id, rows);
        }
        let today = self.now().date_naive();
        let grid = self.grids.state.as_mut()?;
        let month = grid.view == GridView::Month;
        match id {
            C::CalendarDay | C::CalendarPlan | C::CalendarWeek | C::CalendarMonth => {
                grid.view = match id {
                    C::CalendarDay => GridView::Day,
                    C::CalendarWeek => GridView::Week,
                    C::CalendarMonth => GridView::Month,
                    _ => GridView::Plan,
                };
                grid.came_from = None;
                grid.day_popover = false;
                grid.aim = Some(match grid.cursor.clone() {
                    Some(key) => Aim::Keep(key),
                    None => Aim::FirstOn(grid.anchor),
                });
                Some(self.grid_moved())
            }
            C::CalendarPreviousDay | C::CalendarNextDay => {
                let by = if id == C::CalendarNextDay { 1 } else { -1 };
                grid.anchor += Duration::days(by);
                grid.day_popover = false;
                grid.aim = Some(Aim::FirstOn(grid.anchor));
                Some(self.grid_moved())
            }
            C::CalendarPrevious | C::CalendarNext => {
                let by = if id == C::CalendarNext { 1 } else { -1 };
                grid.anchor = if month {
                    months_on(grid.anchor, by)
                } else {
                    grid.anchor + Duration::days(7 * i64::from(by))
                };
                grid.day_popover = false;
                grid.aim = Some(Aim::FirstOn(grid.anchor));
                Some(self.grid_moved())
            }
            C::CalendarToday => {
                grid.anchor = today;
                grid.day_popover = false;
                grid.aim = Some(Aim::NextNotOver);
                Some(self.grid_moved())
            }
            C::NextMessage | C::PrevMessage if month => {
                let by = if id == C::NextMessage { 7 } else { -7 };
                grid.anchor += Duration::days(by);
                grid.day_popover = false;
                Some(self.grid_moved())
            }
            C::NextMessage => Some(self.grid_step(true)),
            C::PrevMessage => Some(self.grid_step(false)),
            C::FirstMessage | C::LastMessage => {
                let first = id == C::FirstMessage;
                if month {
                    let start = grid.anchor.with_day(1).unwrap_or(grid.anchor);
                    grid.anchor = if first {
                        start
                    } else {
                        months_on(start, 1) - Duration::days(1)
                    };
                } else {
                    let visible = grid.visible();
                    let end = if first {
                        visible.first()
                    } else {
                        visible.last()
                    };
                    if let Some(key) = end.map(|event| event.id.clone()) {
                        grid.cursor = Some(key);
                    }
                }
                Some(self.draw_grid())
            }
            C::OpenMessage => Some(self.grid_open()),
            C::Back => {
                if grid.day_popover {
                    grid.day_popover = false;
                    return Some(self.draw_grid());
                }
                if let Some((view, anchor)) = grid.came_from.take() {
                    grid.view = view;
                    grid.anchor = anchor;
                    grid.aim = grid.cursor.clone().map(Aim::Keep);
                    return Some(self.grid_moved());
                }
                Some(self.close_calendar())
            }
            C::GoToMail => Some(self.close_calendar()),
            C::GoToCalendar => Some(Vec::new()),
            C::CheatSheet => None,
            id if crate::bar::goes(id) || crate::calendar::is_destination(id) => {
                let mut steps = self.close_calendar();
                steps.extend(self.list_steps(id, rows));
                Some(steps)
            }
            _ => Some(Vec::new()),
        }
    }

    fn grid_step(&mut self, forward: bool) -> Vec<Step> {
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        let visible = grid.visible();
        let at = grid
            .cursor
            .as_deref()
            .and_then(|key| visible.iter().position(|event| event.id == key));
        let next = match (at, forward) {
            (None, true) => visible.first(),
            (None, false) => visible.last(),
            (Some(at), true) => visible.get(at + 1),
            (Some(at), false) => at.checked_sub(1).and_then(|at| visible.get(at)),
        }
        .map(|event| event.id.clone());
        let from = at.and_then(|at| visible.get(at)).map(|event| order(event));
        if let Some(key) = next {
            grid.cursor = Some(key);
            return self.draw_grid();
        }
        let Some(from) = from else {
            return Vec::new();
        };
        let step = step_of(grid.view);
        if forward {
            grid.anchor += step;
            grid.aim = Some(Aim::After(from));
        } else {
            grid.anchor -= step;
            grid.aim = Some(Aim::Before(from));
        }
        self.grid_moved()
    }

    fn grid_open(&mut self) -> Vec<Step> {
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        match grid.view {
            GridView::Month if grid.day_popover => {
                grid.day_popover = false;
                grid.came_from = Some((GridView::Month, grid.anchor));
                grid.view = GridView::Day;
                grid.aim = Some(Aim::FirstOn(grid.anchor));
                self.grid_moved()
            }
            GridView::Month => {
                grid.day_popover = true;
                self.draw_grid()
            }
            GridView::Plan | GridView::Week => {
                let Some(event) = grid.ringed() else {
                    return Vec::new();
                };
                let key = event.id.clone();
                let day = screen::shown_days(grid.view, grid.anchor)
                    .into_iter()
                    .find(|day| screen::falls_on(event, *day))
                    .unwrap_or(grid.anchor);
                grid.came_from = Some((grid.view, grid.anchor));
                grid.view = GridView::Day;
                grid.anchor = day;
                grid.aim = Some(Aim::Keep(key));
                self.grid_moved()
            }
            GridView::Day => Vec::new(),
        }
    }

    pub(crate) fn draw_grid(&self) -> Vec<Step> {
        if !self.grid_shown() {
            return Vec::new();
        }
        let Some(grid) = self.grids.state.as_ref() else {
            return Vec::new();
        };
        let frame = Frame {
            view: grid.view,
            anchor: grid.anchor,
            now: moment(self.now()),
            events: &grid.events,
            cursor: grid.cursor.as_deref(),
            width: self.grids.width,
            loaded: grid.loaded,
            day_popover: grid.day_popover,
        };
        let drawn = screen::screen(&frame, self.bar.keymap());
        vec![Step::Show(Intent::CalendarScreen(Box::new(drawn)))]
    }
}

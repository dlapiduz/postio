use jiff::civil::Date;
use jiff::tz::TimeZone;
use postio_core::CommandId;
use postio_model::calendar::EventDetail;
use postio_ui::calendar::conflict::Choosing;
use postio_ui::calendar::grid::{Moment, Occurrence, Reply as Answered, When, days_after};
use postio_ui::calendar::screen::{self, Frame, GridView};

use crate::cursor::Rows;
use crate::feed::Step;
use crate::{FocusController, Intent, Reply, Request, SurfaceKind};

pub(crate) const NOW_TIMER: u64 = 1 << 61;
pub(crate) const DETAIL_STAMP: u64 = 1 << 60;
const DESIGN_WIDTH: f32 = 1440.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Mail,
    Calendar,
    Today,
}

#[derive(Debug, Clone)]
enum Aim {
    NextNotOver,
    FirstOn(Date),
    After(Order),
    Before(Order),
    Keep(String),
    StartsAt(jiff::Timestamp),
    Near(String, Order),
}

type Order = (Moment, Moment, String, String);

fn order(event: &Occurrence) -> Order {
    let (start, end) = match &event.when {
        When::Timed { start, end } => (*start, *end),
        When::AllDay { first, last } => (
            Moment::new(*first, 0, 0),
            Moment::new(days_after(*last, 1), 0, 0),
        ),
    };
    (start, end, event.title.clone(), event.id.clone())
}

#[derive(Debug)]
pub(crate) struct Grid {
    view: GridView,
    anchor: Date,
    cursor: Option<String>,
    events: Vec<Occurrence>,
    found: Vec<postio_model::calendar::AgendaEntry>,
    read: Option<(Date, Date)>,
    loaded: bool,
    stamp: u64,
    aim: Option<Aim>,
    came_from: Option<(GridView, Date)>,
    day_popover: bool,
    invitation: bool,
    detail: Option<(String, EventDetail)>,
    asked_detail: Option<String>,
    detail_stamp: u64,
    answer_when_read: Option<CommandId>,
}

impl Grid {
    fn new(today: Date) -> Self {
        Grid {
            view: GridView::Plan,
            anchor: today,
            cursor: None,
            events: Vec::new(),
            found: Vec::new(),
            read: None,
            loaded: false,
            stamp: 0,
            aim: Some(Aim::NextNotOver),
            came_from: None,
            day_popover: false,
            invitation: false,
            detail: None,
            asked_detail: None,
            detail_stamp: 0,
            answer_when_read: None,
        }
    }

    fn detail_of_ring(&self) -> Option<&EventDetail> {
        let key = self.cursor.as_deref()?;
        self.detail
            .as_ref()
            .filter(|(shown, _)| shown == key)
            .map(|(_, detail)| detail)
    }

    fn overlap_of_mine(&self) -> Option<postio_model::calendar::AgendaEntry> {
        let ringed = self.ringed()?;
        let When::Timed { start, end } = &ringed.when else {
            return None;
        };
        let mine = self.events.iter().find(|other| {
            other.id != ringed.id
                && other.reply == Answered::None
                && matches!(&other.when, When::Timed { start: from, end: to } if from < end && start < to)
        })?;
        self.found
            .iter()
            .find(|entry| screen::occurrence_key(entry) == mine.id)
            .cloned()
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
        let first_on = |day: Date| {
            let on: Vec<&&Occurrence> = visible
                .iter()
                .filter(|event| screen::falls_on(event, day))
                .collect();
            on.iter()
                .find(|event| !screen::is_all_day(event))
                .or(on.first())
                .map(|event| event.id.clone())
        };
        let aim = match aim {
            Aim::StartsAt(at) => self
                .found
                .iter()
                .find(|entry| entry.start == at)
                .map(screen::occurrence_key)
                .map_or_else(|| Aim::FirstOn(anchor), Aim::Keep),
            aim => aim,
        };
        let pick = match aim {
            Aim::NextNotOver => visible
                .iter()
                .find(|event| !screen::is_all_day(event) && !screen::has_ended(event, now))
                .or_else(|| visible.iter().find(|event| !screen::has_ended(event, now)))
                .or_else(|| visible.last())
                .map(|event| event.id.clone()),
            Aim::FirstOn(day) => first_on(day).or(kept).or_else(|| {
                visible
                    .iter()
                    .find(|event| screen::first_day(event) >= day)
                    .or(visible.first())
                    .map(|event| event.id.clone())
            }),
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
            Aim::StartsAt(_) => kept,
            Aim::Near(key, from) => visible
                .iter()
                .any(|event| event.id == key)
                .then_some(key)
                .or_else(|| {
                    visible
                        .iter()
                        .find(|event| order(event) > from)
                        .or_else(|| visible.iter().rev().find(|event| order(event) < from))
                        .map(|event| event.id.clone())
                })
                .or_else(|| first_on(anchor)),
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
    pub(crate) calendars: crate::quick_add::Calendars,
    popover: bool,
    conflict: Option<(postio_model::calendar::EventConflict, Choosing)>,
    left_standing: Option<(postio_model::calendar::EventConflict, Choosing)>,
}

impl Default for Grids {
    fn default() -> Self {
        Grids {
            state: None,
            width: DESIGN_WIDTH,
            ticking: false,
            calendars: crate::quick_add::Calendars::default(),
            popover: false,
            conflict: None,
            left_standing: None,
        }
    }
}

fn first_instant_of(day: Date) -> jiff::Timestamp {
    day.to_zoned_datetime(TimeZone::system())
        .map_or(jiff::Timestamp::UNIX_EPOCH, |at| at.timestamp())
}

fn months_on(day: Date, months: i32) -> Date {
    day.checked_add(jiff::Span::new().months(months))
        .unwrap_or(day)
}

fn days_of(view: GridView) -> i64 {
    match view {
        GridView::Week => 7,
        _ => 1,
    }
}

impl FocusController {
    fn zoned_now(&self) -> jiff::ZonedDateTime {
        self.now()
    }

    fn now_moment(&self) -> Moment {
        screen::moment(self.zoned_now().timestamp(), &TimeZone::system())
    }

    pub fn section(&self) -> Section {
        if self.surfaces.has(SurfaceKind::Today) {
            Section::Today
        } else if self.grid_shown() && !self.calendar_popped() {
            Section::Calendar
        } else {
            Section::Mail
        }
    }

    pub(crate) fn grid_nearby(
        &self,
    ) -> (Vec<postio_model::calendar::AgendaEntry>, (Date, Date), Date) {
        let today = self.zoned_now().date();
        match self.grids.state.as_ref() {
            Some(grid) => (
                grid.found.clone(),
                grid.read.unwrap_or((today, today)),
                grid.anchor,
            ),
            None => (Vec::new(), (today, today), today),
        }
    }

    pub(crate) fn grid_conflict_open(&self) -> bool {
        self.grids.conflict.is_some() && self.grid_shown()
    }

    pub(crate) fn conflict_pick(
        &mut self,
        row: usize,
        side: postio_model::calendar::ConflictSide,
    ) -> Vec<Step> {
        let Some((conflict, choosing)) = self.grids.conflict.as_mut() else {
            return Vec::new();
        };
        choosing.pick(conflict, row, side);
        self.draw_grid()
    }

    fn conflict_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        use CommandId as C;
        use postio_model::calendar::{ConflictResolution, ConflictSide};
        let (conflict, choosing) = self.grids.conflict.as_mut()?;
        let resolution = match id {
            C::ConflictNextField | C::ConflictPreviousField => {
                choosing.step(conflict, id == C::ConflictNextField);
                return Some(self.draw_grid());
            }
            C::ConflictChooseMine | C::ConflictChooseTheirs => {
                let side = if id == C::ConflictChooseMine {
                    ConflictSide::Mine
                } else {
                    ConflictSide::Theirs
                };
                choosing.choose(conflict, side);
                return Some(self.draw_grid());
            }
            C::KeepMine => ConflictResolution::KeepMine,
            C::KeepTheirs => ConflictResolution::KeepTheirs,
            C::SaveMix => ConflictResolution::Mix(choosing.mix(conflict)),
            C::Back => {
                self.grids.left_standing = self.grids.conflict.take();
                return Some(self.draw_grid());
            }
            C::CheatSheet => return None,
            _ => return Some(Vec::new()),
        };
        let event = conflict.event;
        self.grids.conflict = None;
        self.grids.left_standing = None;
        if let Some(grid) = self.grids.state.as_mut() {
            grid.aim = grid
                .ringed()
                .map(|event| Aim::Near(event.id.clone(), order(event)));
        }
        let mut steps = vec![Step::Ask(Request::ResolveConflict { event, resolution })];
        steps.extend(self.draw_grid());
        Some(steps)
    }

    fn open_conflict(&mut self) -> Option<Vec<Step>> {
        let grid = self.grids.state.as_ref()?;
        // Month's cursor is a day; the event ringed in the view before it is not under it.
        if grid.view == GridView::Month {
            return None;
        }
        let key = grid.cursor.as_deref()?;
        let entry = grid
            .found
            .iter()
            .find(|entry| entry.conflict && screen::occurrence_key(entry) == key)?;
        Some(vec![Step::Ask(Request::EventConflict(entry.event))])
    }

    pub(crate) fn grid_popover_open(&self) -> bool {
        self.grids.popover && self.grid_shown()
    }

    pub(crate) fn grid_reread(&mut self) -> Vec<Step> {
        if self.grid_shown() {
            self.grid_read(true)
        } else {
            Vec::new()
        }
    }

    fn popover_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        use CommandId as C;
        if !self.grids.popover {
            return None;
        }
        let calendars = &self.grids.calendars;
        let order = postio_ui::calendar::popover::order(&calendars.list, &calendars.addresses);
        let shown = |id: postio_model::ids::CalendarId| {
            calendars
                .list
                .iter()
                .any(|calendar| calendar.id == id && calendar.shown)
        };
        let toggled = postio_ui::calendar::popover::TOGGLES
            .iter()
            .position(|toggle| *toggle == id);
        Some(match (id, toggled) {
            (_, Some(at)) => match order.get(at).copied() {
                Some(calendar) => vec![Step::Ask(Request::SetCalendarShown {
                    calendar,
                    shown: !shown(calendar),
                })],
                None => Vec::new(),
            },
            (C::ShowAllCalendars, _) => order
                .into_iter()
                .filter(|calendar| !shown(*calendar))
                .map(|calendar| {
                    Step::Ask(Request::SetCalendarShown {
                        calendar,
                        shown: true,
                    })
                })
                .collect(),
            (C::Back | C::CalendarsPopover, _) => {
                self.grids.popover = false;
                self.draw_grid()
            }
            (C::CheatSheet, _) => return None,
            _ => Vec::new(),
        })
    }

    pub(crate) fn grid_shown(&self) -> bool {
        self.policy.caps.calendar_grids && self.calendar.is_some() && self.grids.state.is_some()
    }

    pub(crate) fn open_grid(&mut self, at: Option<(Date, String)>) -> Vec<Step> {
        let shown = self.calendar.is_some();
        let mut steps = self.calendar_up();
        let today = self.zoned_now().date();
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
        if !self.grids.calendars.read {
            steps.extend(self.read_calendars());
        }
        steps.extend(self.grid_read(true));
        steps.extend(self.draw_grid());
        steps.extend(self.want_detail());
        steps.extend(self.arm_tick());
        steps
    }

    fn grid_read(&mut self, again: bool) -> Vec<Step> {
        let now = self.now_moment();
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
            from: first_instant_of(range.0),
            to: first_instant_of(range.1),
            stamp: grid.stamp,
        })]
    }

    fn arm_tick(&mut self) -> Vec<Step> {
        if self.grids.ticking {
            return Vec::new();
        }
        self.grids.ticking = true;
        let second = u64::try_from(self.zoned_now().second())
            .unwrap_or(0)
            .min(59);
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
        let mut steps = self.draw_grid();
        steps.extend(self.want_detail());
        steps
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
        grid.invitation = false;
        let mut steps = self.draw_grid();
        steps.extend(self.want_detail());
        steps
    }

    fn dragged(&mut self, key: &str) -> Option<postio_model::calendar::AgendaEntry> {
        let busy = self
            .calendar
            .as_ref()
            .is_none_or(|calendar| calendar.editor.is_some() || calendar.quick.is_some());
        if busy || !self.grid_shown() {
            return None;
        }
        let entry = self
            .grids
            .state
            .as_ref()?
            .found
            .iter()
            .find(|entry| !entry.all_day && screen::occurrence_key(entry) == key)
            .cloned()?;
        // The verbs act on the open event before the ringed one, and this is the ringed one.
        if let Some(calendar) = self.calendar.as_mut() {
            calendar.open = None;
        }
        Some(entry)
    }

    /// A drag is `v` with the time already written: the card says where the event would go and
    /// asks what a move asks, so letting go by accident moves nothing.
    pub(crate) fn grid_dropped(&mut self, key: String, day: i32, minute: u16) -> Vec<Step> {
        let Some(entry) = self.dragged(&key) else {
            return Vec::new();
        };
        let day = screen::from_day_number(day);
        let minute = minute.min(23 * 60 + 59);
        let at = jiff::civil::time((minute / 60) as i8, (minute % 60) as i8, 0, 0);
        let lands = day
            .to_datetime(at)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .map(|at| at.timestamp());
        if lands.is_ok_and(|lands| lands == entry.start) {
            return Vec::new();
        }
        let mut steps = self.grid_pick(key);
        let Some(asked) = self.grid_verb(CommandId::MoveEvent) else {
            return steps;
        };
        steps.extend(asked);
        steps.extend(self.editor_typed(
            postio_ui::calendar::editor::EditorField::Starts,
            format!(
                "{} {}",
                day.strftime("%-d %b %Y"),
                postio_ui::times::time(at)
            ),
        ));
        steps
    }

    /// A new length is the editor with it written: the event's other fields are the store's to
    /// say, and a series or its guests still get their question.
    pub(crate) fn grid_stretched(&mut self, key: String, minutes: u16) -> Vec<Step> {
        let Some(entry) = self.dragged(&key) else {
            return Vec::new();
        };
        let length = jiff::SignedDuration::from_mins(i64::from(minutes.max(15)));
        if length == entry.end.duration_since(entry.start) {
            return Vec::new();
        }
        let mut steps = self.grid_pick(key);
        if let Some(calendar) = self.calendar.as_mut() {
            calendar.stretched = Some(postio_ui::calendar::editor::length_text(length));
        }
        steps.extend(self.grid_verb(CommandId::EditEvent).unwrap_or_default());
        steps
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

    /// Only a row the panel shows: the mail the ringed event came by, or one of its related.
    pub(crate) fn grid_open_mail(&mut self, message: postio_model::ids::MessageId) -> Vec<Step> {
        let shown = self.grid_shown()
            && self
                .grids
                .state
                .as_ref()
                .and_then(Grid::detail_of_ring)
                .is_some_and(|detail| {
                    detail.invitation == Some(message)
                        || detail.related.iter().any(|mail| mail.message == message)
                });
        if !shown {
            return Vec::new();
        }
        let mut steps = self.close_calendar();
        steps.push(Step::Ask(Request::FindMessage(message)));
        steps
    }

    fn grid_moved(&mut self) -> Vec<Step> {
        let mut steps = self.grid_read(false);
        steps.extend(self.draw_grid());
        steps
    }

    pub(crate) fn grid_reply(&mut self, reply: Reply) -> Vec<Step> {
        let (stamp, answer) = match reply {
            Reply::CalendarRange { stamp, answer } => (stamp, answer),
            Reply::EventConflict(Ok(Some(conflict))) if self.grid_shown() => {
                let choosing = match self.grids.left_standing.take() {
                    Some((before, choosing)) if before == *conflict => choosing,
                    _ => Choosing::new(&conflict),
                };
                self.grids.conflict = Some((*conflict, choosing));
                return self.draw_grid();
            }
            Reply::EventConflict(Ok(_)) => return Vec::new(),
            Reply::EventConflict(Err(error)) => {
                tracing::warn!(%error, "an event's conflict was not read");
                return Vec::new();
            }
            Reply::ConflictResolved(answer) => {
                if let Err(error) = answer {
                    tracing::warn!(%error, "an event's conflict was not settled");
                }
                return self.grid_reread();
            }
            _ => return Vec::new(),
        };
        let now = self.now_moment();
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        if stamp != grid.stamp {
            return Vec::new();
        }
        match answer {
            Ok(found) => {
                grid.events = screen::occurrences(&found, &TimeZone::system());
                grid.found = found.into_iter().map(|found| found.entry).collect();
            }
            Err(error) => tracing::warn!(%error, "the calendar's range was not read"),
        }
        grid.loaded = true;
        grid.aim_at(now);
        let mut steps = self.draw_grid();
        steps.extend(self.want_detail());
        steps
    }

    pub(crate) fn grid_heard(&mut self) -> Vec<Step> {
        let shown = self.grid_shown();
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        let follow = self
            .calendar
            .as_mut()
            .and_then(|calendar| calendar.follow.take());
        if let Some(at) = follow {
            let day = screen::moment(at, &TimeZone::system()).date;
            if !screen::shown_days(grid.view, grid.anchor).contains(&day) {
                grid.anchor = day;
            }
        }
        grid.detail = None;
        grid.asked_detail = None;
        grid.detail_stamp += 1;
        let near = grid
            .ringed()
            .map(|event| Aim::Near(event.id.clone(), order(event)));
        grid.aim = follow.map(Aim::StartsAt).or(near);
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
            .is_none_or(|grid| grid.came_from.is_none() && !grid.day_popover && !grid.invitation)
    }

    pub(crate) fn grid_command(&mut self, id: CommandId, rows: &dyn Rows) -> Option<Vec<Step>> {
        let mut steps = self.grid_command_on(id, rows)?;
        steps.extend(self.want_detail());
        Some(steps)
    }

    fn grid_command_on(&mut self, id: CommandId, rows: &dyn Rows) -> Option<Vec<Step>> {
        use CommandId as C;
        if matches!(id, C::Search | C::CommandPalette) {
            return self.going(id, rows);
        }
        if id == C::Undo {
            if let Some(calendar) = self.calendar.as_mut() {
                calendar.follow = calendar.undo_follows.take();
            }
            return None;
        }
        if let Some(steps) = self.conflict_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.adding_command(id) {
            return Some(steps);
        }
        if id == C::AddAccount {
            self.grids.popover = false;
            let mut steps = self.draw_grid();
            steps.extend(self.calendar_accounts_opened(None));
            return Some(steps);
        }
        if let Some(steps) = self.popover_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.invitation_command(id) {
            return Some(steps);
        }
        if let Some(steps) = self.grid_verb(id) {
            return Some(steps);
        }
        let today = self.zoned_now().date();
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
                grid.anchor = days_after(grid.anchor, by);
                grid.day_popover = false;
                grid.aim = Some(Aim::FirstOn(grid.anchor));
                Some(self.grid_moved())
            }
            C::CalendarPrevious | C::CalendarNext => {
                let by = if id == C::CalendarNext { 1 } else { -1 };
                grid.anchor = if month {
                    months_on(grid.anchor, by)
                } else {
                    days_after(grid.anchor, 7 * i64::from(by))
                };
                grid.day_popover = false;
                let first_shown = screen::shown_days(grid.view, grid.anchor)
                    .first()
                    .copied()
                    .unwrap_or(grid.anchor);
                grid.aim = Some(Aim::FirstOn(first_shown));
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
                grid.anchor = days_after(grid.anchor, by);
                grid.day_popover = false;
                Some(self.grid_moved())
            }
            C::NextMessage => Some(self.grid_step(true)),
            C::PrevMessage => Some(self.grid_step(false)),
            C::FirstMessage | C::LastMessage => {
                let first = id == C::FirstMessage;
                if month {
                    grid.anchor = if first {
                        grid.anchor.first_of_month()
                    } else {
                        grid.anchor.last_of_month()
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
            C::OpenMessage => Some(self.open_conflict().unwrap_or_else(|| self.grid_open())),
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
            C::GoToToday => {
                let mut steps = self.close_calendar();
                steps.extend(self.open_today());
                Some(steps)
            }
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

    fn grid_verb(&mut self, id: CommandId) -> Option<Vec<Step>> {
        use CommandId as C;
        let calendar = self.calendar.as_mut()?;
        if calendar.quick.is_some() {
            return self.quick_command(id);
        }
        if calendar.editor.is_some() {
            return self.editor_command(id);
        }
        if id == C::NewEvent {
            return Some(self.quick_open());
        }
        if id == C::RescheduleEvent {
            return Some(self.reschedule(None));
        }
        if id == C::ProposeTime {
            return Some(self.propose());
        }
        if id == C::CalendarsPopover {
            self.grids.popover = true;
            let mut steps = self.read_calendars();
            steps.extend(self.draw_grid());
            return Some(steps);
        }
        if calendar.open.is_some() && matches!(id, C::Back | C::OpenMessage) {
            calendar.open = None;
            return Some(self.draw_calendar());
        }
        if !matches!(
            id,
            C::NewEvent
                | C::EditEvent
                | C::Delete
                | C::MoveEvent
                | C::DuplicateEvent
                | C::EmailAttendees
                | C::JoinCall
        ) {
            return None;
        }
        let acted_on = match &calendar.open {
            Some(detail) => Some(detail.entry.clone()),
            None => self.grids.state.as_ref().and_then(|grid| {
                let key = grid.cursor.as_deref()?;
                grid.found
                    .iter()
                    .find(|entry| screen::occurrence_key(entry) == key)
                    .cloned()
            }),
        };
        self.calendar_verb(id, acted_on)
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
        let step = days_of(grid.view);
        if forward {
            grid.anchor = days_after(grid.anchor, step);
            grid.aim = Some(Aim::After(from));
        } else {
            grid.anchor = days_after(grid.anchor, -step);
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
            _ if grid.invitation => Vec::new(),
            _ if grid
                .ringed()
                .is_some_and(|event| event.reply == Answered::NeedsAction) =>
            {
                grid.invitation = true;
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

    fn invitation_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        use CommandId as C;
        let calendar = self.calendar.as_ref()?;
        if calendar.quick.is_some() || calendar.editor.is_some() {
            return None;
        }
        if matches!(id, C::AcceptInvite | C::TentativeInvite | C::DeclineInvite) {
            return Some(self.grid_answer(id));
        }
        let grid = self.grids.state.as_mut()?;
        if !grid.invitation {
            return None;
        }
        match id {
            C::Back => {
                grid.invitation = false;
                Some(self.draw_grid())
            }
            C::MoveEvent => {
                grid.invitation = false;
                let Some(mine) = grid.overlap_of_mine() else {
                    return Some(self.draw_grid());
                };
                self.calendar_verb(id, Some(mine))
            }
            C::OpenMessage => {
                let message = grid.detail_of_ring().and_then(|detail| detail.invitation)?;
                grid.invitation = false;
                let mut steps = self.close_calendar();
                steps.push(Step::Ask(Request::FindMessage(message)));
                Some(steps)
            }
            C::CheatSheet => None,
            _ => {
                grid.invitation = false;
                None
            }
        }
    }

    fn grid_answer(&mut self, id: CommandId) -> Vec<Step> {
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        let Some(event) = grid.ringed() else {
            return Vec::new();
        };
        if event.reply == Answered::None {
            let text = format!(
                "{} is not an invitation, so there is nothing to answer",
                event.title
            );
            return vec![notice(text)];
        }
        let Some(detail) = grid.detail_of_ring() else {
            grid.answer_when_read = Some(id);
            return self.want_detail();
        };
        let answer = match detail.invitation {
            Some(message) => postio_core::command::answer_invite(id, Some(message)),
            None => {
                let event = postio_model::calendar::EventTarget {
                    occurrence: detail.entry.cursor(),
                    recurrence_id: detail.entry.recurrence_id.clone(),
                };
                match id {
                    CommandId::AcceptInvite => Some(postio_core::Command::AcceptEvent { event }),
                    CommandId::DeclineInvite => Some(postio_core::Command::DeclineEvent { event }),
                    CommandId::TentativeInvite => {
                        Some(postio_core::Command::TentativeEvent { event })
                    }
                    _ => None,
                }
            }
        };
        let Some(answer) = answer else {
            return Vec::new();
        };
        grid.invitation = false;
        let mut steps = self.verbs.post(answer);
        steps.extend(self.draw_grid());
        steps
    }

    fn want_detail(&mut self) -> Vec<Step> {
        if !self.grid_shown() {
            return Vec::new();
        }
        let narrow = self.grids.width < screen::NARROW_BELOW;
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        let day = grid.view == GridView::Day || (grid.view == GridView::Week && narrow);
        if !(day || grid.invitation || grid.answer_when_read.is_some()) {
            return Vec::new();
        }
        let Some(key) = grid.cursor.clone() else {
            return Vec::new();
        };
        if grid.detail_of_ring().is_some() || grid.asked_detail.as_ref() == Some(&key) {
            return Vec::new();
        }
        let Some(cursor) = grid
            .found
            .iter()
            .find(|entry| screen::occurrence_key(entry) == key)
            .map(postio_model::calendar::AgendaEntry::cursor)
        else {
            return Vec::new();
        };
        grid.detail_stamp += 1;
        grid.asked_detail = Some(key);
        vec![Step::Ask(Request::EventDetail {
            cursor,
            stamp: DETAIL_STAMP | grid.detail_stamp,
        })]
    }

    pub(crate) fn grid_detail_reply(&mut self, reply: Reply) -> Vec<Step> {
        let Reply::EventDetail { stamp, answer } = reply else {
            return Vec::new();
        };
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        if stamp != DETAIL_STAMP | grid.detail_stamp {
            return Vec::new();
        }
        let key = grid.asked_detail.take();
        match answer {
            Ok(detail) => grid.detail = key.zip(detail.map(|detail| *detail)),
            Err(error) => tracing::warn!(%error, "the ringed event's detail was not read"),
        }
        let mut steps = Vec::new();
        match grid.answer_when_read.take() {
            Some(CommandId::ProposeTime) => steps.extend(self.propose()),
            Some(id) => steps.extend(self.grid_answer(id)),
            None => {}
        }
        steps.extend(self.draw_grid());
        steps
    }

    fn describe_ring(&self, grid: &Grid, drawn: &mut screen::CalendarScreen) {
        use postio_ui::calendar::detail;
        let (Some(event), Some(about)) = (grid.ringed(), grid.detail_of_ring()) else {
            return;
        };
        let calendars = &self.grids.calendars;
        let me: Vec<String> = calendars
            .addresses
            .iter()
            .map(|(_, address)| address.clone())
            .collect();
        let account = calendars
            .list
            .iter()
            .find(|calendar| calendar.id == about.entry.calendar)
            .and_then(|calendar| calendar.account)
            .and_then(|account| calendars.addresses.iter().find(|(id, _)| *id == account))
            .map(|(_, address)| address.as_str());
        let now = self.zoned_now();
        let about = detail::About {
            event,
            detail: about,
            account,
            me: &me,
            now: now.timestamp(),
            today: now.date(),
            zone: now.time_zone(),
        };
        let keymap = self.bar.keymap();
        if drawn.drawn == GridView::Day {
            drawn.detail = Some(detail::panel(&about, keymap));
        }
        if grid.invitation {
            let popover = detail::invitation(&about, &grid.events, keymap);
            drawn.footer = popover.keys.clone();
            drawn.invitation = Some(popover);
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
            now: self.now_moment(),
            events: &grid.events,
            cursor: grid.cursor.as_deref(),
            width: self.grids.width,
            loaded: grid.loaded,
            day_popover: grid.day_popover,
        };
        let mut drawn = screen::screen(&frame, self.bar.keymap());
        let calendars = &self.grids.calendars;
        if calendars.read {
            drawn.calendars = Some(postio_ui::calendar::popover::label(&calendars.list));
        }
        self.describe_ring(grid, &mut drawn);
        drawn.conflict = self.grids.conflict.as_ref().map(|(conflict, choosing)| {
            postio_ui::calendar::conflict::table(
                conflict,
                choosing,
                self.bar.keymap(),
                &TimeZone::system(),
            )
        });
        if let Some(table) = &drawn.conflict {
            drawn.footer = table.keys.clone();
        }
        drawn.popover = self.grids.popover.then(|| {
            postio_ui::calendar::popover::popover(
                &calendars.list,
                &calendars.addresses,
                calendars.hours(),
                self.bar.keymap(),
            )
        });
        vec![Step::Show(Intent::CalendarScreen(Box::new(drawn)))]
    }
}

fn notice(text: String) -> Step {
    Step::Show(Intent::Toast {
        text,
        kind: crate::ToastKind::Notice,
    })
}

impl FocusController {
    fn propose(&mut self) -> Vec<Step> {
        let Some(grid) = self.grids.state.as_mut() else {
            return Vec::new();
        };
        let Some(detail) = grid.detail_of_ring() else {
            grid.answer_when_read = Some(CommandId::ProposeTime);
            return self.want_detail();
        };
        match &detail.role {
            postio_model::calendar::EventRole::Guest { organiser } => {
                let to = organiser
                    .name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| organiser.address.clone());
                self.reschedule(Some(to))
            }
            _ => vec![Step::Show(Intent::Toast {
                text: "This event is yours, so move it with v instead".to_owned(),
                kind: crate::ToastKind::Notice,
            })],
        }
    }

    fn reschedule(&mut self, proposing_to: Option<String>) -> Vec<Step> {
        self.reschedule_knowing(proposing_to, None)
    }

    pub(crate) fn reschedule_knowing(
        &mut self,
        proposing_to: Option<String>,
        known: Option<postio_model::calendar::EventRole>,
    ) -> Vec<Step> {
        let Some(grid) = self.grids.state.as_ref() else {
            return Vec::new();
        };
        let Some(entry) = grid.cursor.as_deref().and_then(|key| {
            grid.found
                .iter()
                .find(|entry| screen::occurrence_key(entry) == key)
                .cloned()
        }) else {
            return Vec::new();
        };
        let busy: Vec<_> = grid
            .found
            .iter()
            .filter(|other| other.event != entry.event && !other.all_day)
            .map(|other| (other.start, other.end))
            .collect();
        let Some((first_day, past_the_end)) = grid.read else {
            return Vec::new();
        };
        let (read_from, read_to) = (first_instant_of(first_day), first_instant_of(past_the_end));
        let length = entry.end.duration_since(entry.start);
        let marks = postio_ui::calendar::quick_add::Marks::of(
            &self.grids.calendars.list,
            self.grids.calendars.hours(),
        );
        let slots = postio_ui::calendar::slots::free_slots(
            &busy,
            length,
            self.zoned_now().timestamp().max(read_from),
            marks.work_hours,
            &jiff::tz::TimeZone::system(),
            usize::MAX,
        )
        .into_iter()
        .filter(|start| *start != entry.start && *start + length <= read_to)
        .take(RESCHEDULE_OFFERS)
        .collect::<Vec<_>>();
        if slots.is_empty() {
            return vec![Step::Show(Intent::Toast {
                text: "No free time of that length in the next two weeks".to_owned(),
                kind: crate::ToastKind::Notice,
            })];
        }
        let mut steps = if known.is_some() {
            Vec::new()
        } else {
            let Some(steps) = self.calendar_verb(CommandId::MoveEvent, Some(entry.clone())) else {
                return Vec::new();
            };
            steps
        };
        if let Some(calendar) = self.calendar.as_mut() {
            let mut mover = if let Some(to) = &proposing_to {
                crate::event_editor::Editor::proposing(&entry, &slots, to)
            } else {
                crate::event_editor::Editor::rescheduling(&entry, &slots)
            };
            if let Some(role) = known.as_ref() {
                mover.knowing(role);
            } else if let Some(detail) = calendar.open.as_ref() {
                mover.knowing(&detail.role);
            }
            calendar.editor = Some(mover);
        }
        steps.extend(self.draw_calendar());
        steps
    }
}

const RESCHEDULE_OFFERS: usize = 3;

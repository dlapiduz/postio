//! Pure geometry for the calendar grids: columns, placed events, all-day chips.
//! Sizes are points; times are wall-clock minutes, so a DST day lays out like any other.

use jiff::civil::Date;

pub const GUTTER: f32 = 44.0;
pub const PLAN_TODAY_WIDTH: f32 = 380.0;
pub const MIN_PLAN_COLUMN: f32 = 110.0;
pub const MIN_CARD_HEIGHT: f32 = 16.0;
const CARD_INSET: f32 = 3.0;
const CARD_TOP_GAP: f32 = 1.0;
const CARD_BOTTOM_GAP: f32 = 3.0;
const DAY_MINUTES: u16 = 1440;

/// Wall-clock time: a local date and the minute of that day (0..=1440).
/// Whole days from `from` to `to`; negative when `to` is earlier.
pub fn days_between(from: Date, to: Date) -> i64 {
    to.since(from).map_or(0, |span| i64::from(span.get_days()))
}

/// `date` moved by `days`, held at the calendar's ends rather than failing.
pub fn days_after(date: Date, days: i64) -> Date {
    date.checked_add(jiff::Span::new().days(days))
        .unwrap_or(if days < 0 { Date::MIN } else { Date::MAX })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment {
    pub date: Date,
    pub minute: u16,
}

impl Moment {
    pub fn new(date: Date, hour: u16, minute: u16) -> Self {
        Self {
            date,
            minute: hour * 60 + minute,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reply {
    #[default]
    None,
    Accepted,
    Tentative,
    Declined,
    NeedsAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    Timed { start: Moment, end: Moment },
    AllDay { first: Date, last: Date },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub id: String,
    pub title: String,
    pub when: When,
    pub calendar_name: String,
    pub colour: String,
    pub reply: Reply,
    pub detail: String,
    pub people: Vec<String>,
}

impl Occurrence {
    fn with(id: &str, title: &str, when: When) -> Self {
        Self {
            id: id.to_owned(),
            title: title.to_owned(),
            when,
            calendar_name: String::new(),
            colour: String::new(),
            reply: Reply::None,
            detail: String::new(),
            people: Vec::new(),
        }
    }

    pub fn timed(id: &str, title: &str, start: Moment, end: Moment) -> Self {
        Self::with(id, title, When::Timed { start, end })
    }

    /// `last` is the final day, inclusive.
    pub fn all_day(id: &str, title: &str, first: Date, last: Date) -> Self {
        Self::with(id, title, When::AllDay { first, last })
    }

    pub fn unanswered_invitation(&self) -> bool {
        self.reply == Reply::NeedsAction
    }

    /// Dates an all-day event covers; a timed event of 24 hours or more counts as all-day.
    pub(crate) fn banner_span(&self) -> Option<(Date, Date)> {
        match &self.when {
            When::AllDay { first, last } => Some((*first, (*last).max(*first))),
            When::Timed { start, end } => {
                let minutes = days_between(start.date, end.date) * i64::from(DAY_MINUTES)
                    + i64::from(end.minute)
                    - i64::from(start.minute);
                (minutes >= i64::from(DAY_MINUTES)).then(|| (start.date, last_day(start, end)))
            }
        }
    }

    pub(crate) fn segment_on(&self, date: Date) -> Option<Segment> {
        let When::Timed { start, end } = &self.when else {
            return None;
        };
        if self.banner_span().is_some() {
            return None;
        }
        let last = last_day(start, end);
        if date < start.date || date > last {
            return None;
        }
        let from = if start.date < date { 0 } else { start.minute };
        let to = if end.date > date {
            DAY_MINUTES
        } else {
            end.minute
        };
        Some(Segment {
            start: from,
            end: to.max(from),
            continues_before: start.date < date,
            continues_after: last > date,
        })
    }
}

// An event ending exactly at midnight belongs to the day before.
fn last_day(start: &Moment, end: &Moment) -> Date {
    if end.date > start.date && end.minute == 0 {
        end.date.yesterday().unwrap_or(end.date)
    } else {
        end.date.max(start.date)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Segment {
    pub start: u16,
    pub end: u16,
    pub continues_before: bool,
    pub continues_after: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Plan,
    Day,
    Week,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    pub x: f32,
    pub w: f32,
}

/// Plan: today 380 wide and six narrower days; once those would drop under
/// `MIN_PLAN_COLUMN` today shrinks, and below 814 wide all seven are equal.
/// `width` includes the 44 gutter; Day takes one column, Week seven.
pub fn columns(view: View, width: f32) -> Vec<Column> {
    let avail = (width - GUTTER).max(0.0);
    let widths: Vec<f32> = match view {
        View::Day => vec![avail],
        View::Week => vec![avail / 7.0; 7],
        View::Plan => {
            let rest = (avail - PLAN_TODAY_WIDTH) / 6.0;
            if rest >= MIN_PLAN_COLUMN {
                std::iter::once(PLAN_TODAY_WIDTH)
                    .chain(std::iter::repeat_n(rest, 6))
                    .collect()
            } else if avail >= 7.0 * MIN_PLAN_COLUMN {
                std::iter::once(avail - 6.0 * MIN_PLAN_COLUMN)
                    .chain(std::iter::repeat_n(MIN_PLAN_COLUMN, 6))
                    .collect()
            } else {
                vec![avail / 7.0; 7]
            }
        }
    };
    tile(GUTTER, &widths)
}

fn tile(origin: f32, widths: &[f32]) -> Vec<Column> {
    let mut edge = origin;
    let mut running = origin;
    widths
        .iter()
        .map(|w| {
            running += w;
            let next = running.round();
            let column = Column {
                x: edge,
                w: next - edge,
            };
            edge = next;
            column
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeAxis {
    pub first_hour: u16,
    pub last_hour: u16,
    pub points_per_hour: f32,
}

impl Default for TimeAxis {
    fn default() -> Self {
        Self {
            first_hour: 8,
            last_hour: 19,
            points_per_hour: 62.0,
        }
    }
}

impl TimeAxis {
    /// Points below the top of the first visible hour; negative above it.
    pub fn y_of(&self, minute: i32) -> f32 {
        (minute - i32::from(self.first_hour) * 60) as f32 * self.points_per_hour / 60.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ItemKind {
    Event,
}

/// `x` and `w` are inside the column; `y` and `h` are points from the top of the
/// first visible hour, so an early or late event has `y` below 0 or past the window.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub id: String,
    pub kind: ItemKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub start_minute: u16,
    pub end_minute: u16,
    pub lane: usize,
    pub lanes: usize,
    pub continues_before: bool,
    pub continues_after: bool,
}

struct Slot {
    index: usize,
    seg: Segment,
    top: f32,
    bottom: f32,
    h: f32,
}

pub fn place_day(
    date: Date,
    events: &[Occurrence],
    column_width: f32,
    axis: &TimeAxis,
) -> Vec<Placed> {
    let mut slots: Vec<Slot> = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| {
            let seg = event.segment_on(date)?;
            let top = axis.y_of(i32::from(seg.start));
            let drawn =
                (axis.y_of(i32::from(seg.end)) - top - CARD_BOTTOM_GAP).max(MIN_CARD_HEIGHT);
            Some(Slot {
                index,
                seg,
                top,
                bottom: top + drawn + CARD_BOTTOM_GAP,
                h: drawn,
            })
        })
        .collect();
    slots.sort_by(|a, b| {
        a.top
            .total_cmp(&b.top)
            .then(b.bottom.total_cmp(&a.bottom))
            .then(events[a.index].id.cmp(&events[b.index].id))
    });

    let mut placed = Vec::with_capacity(slots.len());
    let mut start = 0;
    while start < slots.len() {
        let mut end = start + 1;
        let mut reach = slots[start].bottom;
        while end < slots.len() && slots[end].top < reach {
            reach = reach.max(slots[end].bottom);
            end += 1;
        }
        place_cluster(&slots[start..end], events, column_width, &mut placed);
        start = end;
    }
    placed
}

fn place_cluster(cluster: &[Slot], events: &[Occurrence], width: f32, out: &mut Vec<Placed>) {
    let mut lane_ends: Vec<f32> = Vec::new();
    let mut lane_of = Vec::with_capacity(cluster.len());
    for slot in cluster {
        let lane = lane_ends.iter().position(|end| *end <= slot.top);
        let lane = lane.unwrap_or_else(|| {
            lane_ends.push(0.0);
            lane_ends.len() - 1
        });
        lane_ends[lane] = slot.bottom;
        lane_of.push(lane);
    }
    let lanes = lane_ends.len();
    let usable = (width - 2.0 * CARD_INSET).max(0.0);
    for (i, slot) in cluster.iter().enumerate() {
        let lane = lane_of[i];
        let mut span = 1;
        while lane + span < lanes
            && !cluster.iter().enumerate().any(|(j, other)| {
                j != i
                    && lane_of[j] == lane + span
                    && other.top < slot.bottom
                    && slot.top < other.bottom
            })
        {
            span += 1;
        }
        out.push(Placed {
            id: events[slot.index].id.clone(),
            kind: ItemKind::Event,
            x: CARD_INSET + usable * lane as f32 / lanes as f32,
            y: slot.top + CARD_TOP_GAP,
            w: usable * span as f32 / lanes as f32,
            h: slot.h,
            start_minute: slot.seg.start,
            end_minute: slot.seg.end,
            lane,
            lanes,
            continues_before: slot.seg.continues_before,
            continues_after: slot.seg.continues_after,
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllDayChip {
    pub id: String,
    pub continues_before: bool,
    pub continues_after: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AllDayCell {
    pub chips: Vec<AllDayChip>,
    pub overflow: usize,
}

/// One cell per date. Longer events come first so a multi-day chip keeps its row
/// across columns; `max_chips` is how many fit the cell, the rest become `overflow`.
pub fn all_day_cells(dates: &[Date], events: &[Occurrence], max_chips: usize) -> Vec<AllDayCell> {
    dates
        .iter()
        .map(|date| {
            let mut here: Vec<(Date, Date, &Occurrence)> = events
                .iter()
                .filter_map(|e| {
                    let (first, last) = e.banner_span()?;
                    (first <= *date && *date <= last).then_some((first, last, e))
                })
                .collect();
            here.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.id.cmp(&b.2.id)));
            let overflow = here.len().saturating_sub(max_chips);
            let chips = here
                .into_iter()
                .take(max_chips)
                .map(|(first, last, e)| AllDayChip {
                    id: e.id.clone(),
                    continues_before: first < *date,
                    continues_after: last > *date,
                })
                .collect();
            AllDayCell { chips, overflow }
        })
        .collect()
}

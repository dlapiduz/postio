use jiff::civil::Date;

use super::grid::{Column, Moment, Occurrence, Reply, TimeAxis, When};

pub const NARROW_BELOW: f32 = 160.0;
const TIME_FROM: f32 = 34.0;
const DETAIL_FROM: f32 = 56.0;
const PEOPLE_FROM: f32 = 84.0;
const NOW_LABEL_RISE: f32 = 7.0;
pub const CHANGED_TOO: &str = "Changed elsewhere too";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardLine {
    Title(String),
    Time(String),
    Detail(String),
    Avatars(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub narrow: bool,
    pub hatched: bool,
    pub lines: Vec<CardLine>,
}

pub fn card(event: &Occurrence, width: f32, height: f32) -> Card {
    let narrow = width < NARROW_BELOW;
    let hatched = event.unanswered_invitation();
    let title = if hatched {
        format!("{} ?", event.title)
    } else {
        event.title.clone()
    };
    let mut lines = vec![CardLine::Title(title)];
    if height >= TIME_FROM {
        let mut time = time_range(event);
        if event.conflict {
            time = format!("{time} \u{b7} {CHANGED_TOO}");
        } else if !narrow && !event.calendar_name.is_empty() {
            time = format!("{time} \u{b7} {}", event.calendar_name);
        }
        lines.push(CardLine::Time(time));
    }
    if !narrow && height >= DETAIL_FROM && !event.detail.is_empty() {
        lines.push(CardLine::Detail(event.detail.clone()));
    }
    if !narrow && height >= PEOPLE_FROM && !event.people.is_empty() {
        lines.push(CardLine::Avatars(event.people.clone()));
    }
    Card {
        narrow,
        hatched,
        lines,
    }
}

pub fn clock(minute: u16) -> String {
    crate::times::time(
        jiff::civil::Time::midnight() + jiff::SignedDuration::from_mins(i64::from(minute)),
    )
}

pub fn time_range(event: &Occurrence) -> String {
    match &event.when {
        When::AllDay { .. } => "All day".to_owned(),
        When::Timed { start, end } => {
            format!("{}\u{2013}{}", clock(start.minute), clock(end.minute))
        }
    }
}

pub fn accessible_label(event: &Occurrence) -> String {
    let when = match &event.when {
        When::AllDay { .. } => "all day".to_owned(),
        When::Timed { .. } => time_range(event),
    };
    let mut parts = vec![event.title.clone(), when];
    if !event.calendar_name.is_empty() {
        parts.push(super::calendar_words(&event.calendar_name));
    }
    if event.conflict {
        parts.push("changed elsewhere too, open it to choose".to_owned());
    }
    match event.reply {
        Reply::None => {}
        Reply::Accepted => parts.push("you accepted".to_owned()),
        Reply::Tentative => parts.push("you said maybe".to_owned()),
        Reply::Declined => parts.push("you declined".to_owned()),
        Reply::NeedsAction => parts.push("you have not answered".to_owned()),
    }
    parts.join(", ")
}

#[derive(Debug, Clone, PartialEq)]
pub struct NowLine {
    pub column: usize,
    pub x: f32,
    pub w: f32,
    pub y: f32,
    pub label: String,
    pub label_y: f32,
}

pub fn now_line(
    now: Moment,
    dates: &[Date],
    columns: &[Column],
    axis: &TimeAxis,
) -> Option<NowLine> {
    let column = dates.iter().position(|d| *d == now.date)?;
    let col = columns.get(column)?;
    let y = axis.y_of(i32::from(now.minute));
    Some(NowLine {
        column,
        x: col.x,
        w: col.w,
        y,
        label: clock(now.minute),
        label_y: y - NOW_LABEL_RISE,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct HourMark {
    pub y: f32,
    pub label: String,
}

pub fn hour_marks(axis: &TimeAxis) -> Vec<HourMark> {
    (axis.first_hour..=axis.last_hour)
        .map(|hour| HourMark {
            y: axis.y_of(i32::from(hour) * 60),
            label: clock(hour * 60),
        })
        .collect()
}

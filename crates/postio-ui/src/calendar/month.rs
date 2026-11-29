//! The month grid: dates, up to three events a cell, "+N more" and the load line.

use jiff::civil::{Date, Weekday};

use super::grid::When;
use super::grid::{Occurrence, days_after};
use super::load::{DayLoad, WorkDay, day_load, month_summary};

pub const MAX_CELL_ITEMS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthItem {
    pub id: String,
    pub time: String,
    pub title: String,
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthCell {
    pub date: Date,
    pub label: String,
    pub in_month: bool,
    pub today: bool,
    pub weekend: bool,
    pub items: Vec<MonthItem>,
    pub more: usize,
    pub more_label: Option<String>,
    pub load: DayLoad,
    pub accessible: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthGrid {
    pub weeks: Vec<Vec<MonthCell>>,
    pub summary: String,
}

/// Weeks of `week_start` that cover the month containing `month`: five rows, six
/// when the month needs them. Loads are summed for the month's own days only.
pub fn month_grid(
    month: Date,
    week_start: Weekday,
    today: Date,
    events: &[Occurrence],
    work: &WorkDay,
) -> MonthGrid {
    let first = month.first_of_month();
    let lead =
        (7 + first.weekday().to_monday_zero_offset() - week_start.to_monday_zero_offset()) % 7;
    let origin = days_after(first, -i64::from(lead));
    let days_in_month = first.days_in_month();
    let rows = usize::from((lead + days_in_month).unsigned_abs().div_ceil(7)).max(5);

    let mut month_loads = Vec::new();
    let weeks = (0..rows)
        .map(|row| {
            (0..7)
                .map(|col| {
                    let date = days_after(origin, (row * 7 + col) as i64);
                    let cell = cell(date, first, today, events, work);
                    if cell.in_month {
                        month_loads.push(cell.load);
                    }
                    cell
                })
                .collect()
        })
        .collect();
    MonthGrid {
        weeks,
        summary: month_summary(first, &month_loads),
    }
}

fn cell(date: Date, month: Date, today: Date, events: &[Occurrence], work: &WorkDay) -> MonthCell {
    let mut here: Vec<(u16, &Occurrence)> = events
        .iter()
        .filter_map(|e| {
            if let Some((first, last)) = e.banner_span() {
                return (first <= date && date <= last).then_some((0, e));
            }
            e.segment_on(date).map(|s| (s.start + 1, e))
        })
        .collect();
    here.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.id.cmp(&b.1.id)));

    let total = here.len();
    let items = here
        .iter()
        .take(MAX_CELL_ITEMS)
        .map(|(rank, e)| MonthItem {
            id: e.id.clone(),
            time: match (&e.when, rank) {
                (When::Timed { start, .. }, 1..) if start.date == date => {
                    super::card::clock(start.minute)
                }
                _ => String::new(),
            },
            title: e.title.clone(),
            colour: e.colour.clone(),
        })
        .collect();
    let more = total.saturating_sub(MAX_CELL_ITEMS);
    let events_word = match total {
        0 => "no events".to_owned(),
        1 => "1 event".to_owned(),
        n => format!("{n} events"),
    };
    MonthCell {
        date,
        label: if date.day() == 1 {
            date.strftime("%b %-d").to_string()
        } else {
            date.day().to_string()
        },
        in_month: date.first_of_month() == month.first_of_month(),
        today: date == today,
        weekend: matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday),
        items,
        more,
        more_label: (more > 0).then(|| format!("+{more} more")),
        load: day_load(date, events, work),
        accessible: format!("{}, {events_word}", date.strftime("%A %-d %B")),
    }
}

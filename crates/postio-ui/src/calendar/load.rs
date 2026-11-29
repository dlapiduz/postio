//! How booked a day is: the header summary, the load bar and their spoken forms.
//! Focus time comes from tasks, which have no slice yet, so `focus_minutes` stays 0.

use chrono::{Datelike, NaiveDate};

use super::grid::{Occurrence, Reply};

const FULL_SUMMARY_FROM: f32 = 300.0;
const HOURS_FROM: f32 = 150.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkDay {
    pub start_minute: u16,
    pub minutes: u16,
}

impl Default for WorkDay {
    fn default() -> Self {
        Self {
            start_minute: 9 * 60,
            minutes: 9 * 60,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DayLoad {
    pub meetings: usize,
    pub meeting_minutes: u32,
    pub focus_minutes: u32,
    pub work_minutes: u32,
}

/// Timed, answered-or-pending events with minutes inside the working day count
/// as meetings; overlaps count once.
pub fn day_load(date: NaiveDate, events: &[Occurrence], work: &WorkDay) -> DayLoad {
    let from = work.start_minute;
    let to = work.start_minute + work.minutes;
    let mut spans: Vec<(u16, u16)> = events
        .iter()
        .filter(|e| e.reply != Reply::Declined)
        .filter_map(|e| e.segment_on(date))
        .map(|s| (s.start.max(from), s.end.min(to)))
        .filter(|(a, b)| a < b)
        .collect();
    let meetings = spans.len();
    spans.sort_unstable();
    let mut minutes = 0u32;
    let mut reach = 0u16;
    for (a, b) in spans {
        let a = a.max(reach);
        if b > a {
            minutes += u32::from(b - a);
            reach = b;
        }
    }
    DayLoad {
        meetings,
        meeting_minutes: minutes,
        focus_minutes: 0,
        work_minutes: u32::from(work.minutes),
    }
}

pub fn duration(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

fn meetings_word(count: usize) -> String {
    match count {
        0 => "No meetings".to_owned(),
        1 => "1 meeting".to_owned(),
        n => format!("{n} meetings"),
    }
}

impl DayLoad {
    pub fn free_minutes(&self) -> u32 {
        self.work_minutes
            .saturating_sub(self.meeting_minutes + self.focus_minutes)
    }

    pub fn meeting_fraction(&self) -> f32 {
        self.fraction(self.meeting_minutes)
    }

    /// Whatever the meetings leave of the track.
    pub fn focus_fraction(&self) -> f32 {
        let room = self.work_minutes.saturating_sub(self.meeting_minutes);
        self.fraction(self.focus_minutes.min(room))
    }

    fn fraction(&self, minutes: u32) -> f32 {
        if self.work_minutes == 0 {
            return 0.0;
        }
        (minutes as f32 / self.work_minutes as f32).min(1.0)
    }

    fn free_words(&self) -> String {
        match self.free_minutes() {
            0 => "no free time".to_owned(),
            free => format!("{} free", duration(free)),
        }
    }

    pub fn summary(&self) -> String {
        let mut parts = vec![meetings_word(self.meetings)];
        if self.focus_minutes > 0 {
            parts.push(format!("{} focus", duration(self.focus_minutes)));
        }
        parts.push(self.free_words());
        parts.join(" \u{b7} ")
    }

    pub fn tooltip(&self) -> String {
        let mut parts = vec![
            meetings_word(self.meetings).to_lowercase(),
            format!(
                "{} booked of {}",
                duration(self.meeting_minutes),
                duration(self.work_minutes)
            ),
        ];
        if self.focus_minutes > 0 {
            parts.push(format!("{} focus", duration(self.focus_minutes)));
        }
        parts.push(self.free_words());
        parts.join(", ")
    }
}

/// The full summary over 300 wide, the meeting hours over 150, nothing below.
pub fn header_note(load: &DayLoad, column_width: f32) -> String {
    if column_width > FULL_SUMMARY_FROM {
        load.summary()
    } else if column_width > HOURS_FROM {
        match load.meeting_minutes {
            0 => meetings_word(0),
            m => format!("{} meetings", duration(m)),
        }
    } else {
        String::new()
    }
}

fn period_summary(label: &str, loads: &[DayLoad]) -> String {
    let meetings: u32 = loads.iter().map(|l| l.meeting_minutes).sum();
    let focus: u32 = loads.iter().map(|l| l.focus_minutes).sum();
    let mut text = match meetings {
        0 => format!("{label}: no meetings"),
        m => format!("{label}: {} meetings", duration(m)),
    };
    if focus > 0 {
        text.push_str(&format!(" \u{b7} {} focus blocked", duration(focus)));
    }
    text
}

pub fn week_summary(loads: &[DayLoad]) -> String {
    period_summary("This week", loads)
}

pub fn month_summary(month: NaiveDate, loads: &[DayLoad]) -> String {
    let name = month.with_day(1).unwrap_or(month).format("%B").to_string();
    period_summary(&name, loads)
}

use std::sync::LazyLock;

use jiff::civil::{Date, Time};
use postio_model::today::ComingKind;
use serde::Deserialize;

static SHIPPED: LazyLock<Coming> = LazyLock::new(|| {
    Coming::parse(include_str!("../data/coming.toml")).expect("data/coming.toml is a coming table")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComingReading {
    pub kind: ComingKind,
    pub title: String,
    pub day: Date,
    pub start: Time,
    pub place: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComingError(String);

impl std::fmt::Display for ComingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "coming table: {}", self.0)
    }
}

impl std::error::Error for ComingError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    subject_words: Vec<String>,
    sender_words: Vec<String>,
}

/// Mail that may carry something dated to attend; rules read explicit dates and the model fills in
/// what rules miss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coming {
    subject: Vec<String>,
    sender: Vec<String>,
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

impl Coming {
    pub fn shipped() -> &'static Coming {
        &SHIPPED
    }

    pub fn parse(text: &str) -> Result<Coming, ComingError> {
        let file: File = toml::from_str(text).map_err(|error| ComingError(error.to_string()))?;
        if file.subject_words.is_empty() {
            return Err(ComingError("`subject_words` cannot be empty".to_owned()));
        }
        let fold = |list: Vec<String>| list.into_iter().map(|word| word.to_lowercase()).collect();
        Ok(Coming {
            subject: fold(file.subject_words),
            sender: fold(file.sender_words),
        })
    }

    pub fn is_candidate(&self, subject: &str, from: &str) -> bool {
        let lowered = subject.to_lowercase();
        let heard: Vec<String> = words(subject).collect();
        let in_subject = self.subject.iter().any(|phrase| {
            if phrase.contains(' ') {
                lowered.contains(phrase.as_str())
            } else {
                heard.iter().any(|word| word == phrase)
            }
        });
        let local = from.split('@').next().unwrap_or_default().to_lowercase();
        in_subject || self.sender.contains(&local)
    }

    /// Rule-based extraction of flights, check-ins, bookings and appointments with an explicit
    /// calendar date. Returns `None` when the mail gives no concrete date so vague prose falls
    /// through to the optional local model.
    pub fn read(
        &self,
        subject: &str,
        text: &str,
        from: &str,
        reference: Date,
    ) -> Option<ComingReading> {
        if !self.is_candidate(subject, from) {
            return None;
        }
        let body = crate::first_lines(text);
        let combined = format!("{subject}\n{body}");
        let day = find_date(subject, reference).or_else(|| find_date(body, reference))?;
        let start = find_time(subject)
            .or_else(|| find_time(body))
            .unwrap_or_else(|| Time::constant(9, 0, 0, 0));
        let kind = classify_kind(&combined);
        let flight_code = if kind == ComingKind::Flight {
            find_flight_code(&combined)
        } else {
            None
        };
        let route = if kind == ComingKind::Flight {
            find_route(&combined)
        } else {
            None
        };
        let detail = match (flight_code.as_deref(), route.as_deref()) {
            (Some(code), Some(route)) => format!("{code} \u{b7} {route}"),
            (Some(code), None) => code.to_owned(),
            (None, Some(route)) => route.to_owned(),
            (None, None) => String::new(),
        };
        let place = find_place(body)
            .or_else(|| find_place(subject))
            .unwrap_or_default();
        let title = clean_title(subject, kind, flight_code.as_deref(), route.as_deref());
        Some(ComingReading {
            kind,
            title,
            day,
            start,
            place,
            detail,
        })
    }
}

fn classify_kind(text: &str) -> ComingKind {
    let lowered = text.to_lowercase();
    if [
        "flight",
        "boarding pass",
        "e-ticket",
        "airline",
        "gate ",
        "terminal ",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
    {
        ComingKind::Flight
    } else if [
        "hotel",
        "check-in",
        "check in",
        "stay at",
        "nights at",
        "room ",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
    {
        ComingKind::Hotel
    } else if [
        "train",
        "rail",
        "ferry",
        "car rental",
        "itinerary",
        "your trip",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
    {
        ComingKind::Travel
    } else if ["appointment", "dentist", "doctor", "clinic", "visit"]
        .iter()
        .any(|needle| lowered.contains(needle))
    {
        ComingKind::Appointment
    } else {
        ComingKind::Event
    }
}

fn clean_title(
    subject: &str,
    kind: ComingKind,
    flight_code: Option<&str>,
    route: Option<&str>,
) -> String {
    if kind == ComingKind::Flight {
        match (flight_code, route) {
            (Some(code), Some(route)) => return format!("Flight {code} ({route})"),
            (Some(code), None) => return format!("Flight {code}"),
            _ => {}
        }
    }
    let trimmed = subject.trim();
    if trimmed.is_empty() {
        match kind {
            ComingKind::Flight => "Upcoming flight".to_owned(),
            ComingKind::Hotel => "Hotel check-in".to_owned(),
            ComingKind::Travel => "Upcoming trip".to_owned(),
            ComingKind::Appointment => "Appointment".to_owned(),
            ComingKind::Event => "Upcoming booking".to_owned(),
        }
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn find_flight_code(text: &str) -> Option<String> {
    let tokens: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    for (idx, token) in tokens.iter().enumerate() {
        let lower = token.to_ascii_lowercase();
        if lower == "flight" {
            if let Some(next) = tokens.get(idx + 1) {
                if is_carrier_code(next)
                    && let Some(num) = tokens.get(idx + 2)
                    && is_flight_number(num)
                {
                    return Some(format!("{} {num}", next.to_ascii_uppercase()));
                }
                if let Some((carrier, num)) = split_combined_flight(next) {
                    return Some(format!("{carrier} {num}"));
                }
            }
        }
    }
    None
}

fn is_carrier_code(token: &str) -> bool {
    token.len() == 2 && token.bytes().all(|b| b.is_ascii_uppercase())
}

fn is_flight_number(token: &str) -> bool {
    (2..=4).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_digit())
}

fn split_combined_flight(token: &str) -> Option<(String, String)> {
    if !(4..=6).contains(&token.len()) || !token.is_ascii() {
        return None;
    }
    let (prefix, suffix) = token.split_at(2);
    if is_carrier_code(prefix) && is_flight_number(suffix) {
        Some((prefix.to_owned(), suffix.to_owned()))
    } else {
        None
    }
}

fn find_route(text: &str) -> Option<String> {
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | '.' | ';'))
        .filter(|t| !t.is_empty())
        .collect();
    for window in tokens.windows(3) {
        let sep = window[1].to_ascii_lowercase();
        if matches!(sep.as_str(), "to" | "->" | "-" | "—" | "–" | "→")
            && is_iata(window[0])
            && is_iata(window[2])
            && window[0] != window[2]
        {
            return Some(format!("{} \u{2192} {}", window[0], window[2]));
        }
    }
    for token in &tokens {
        for sep in ["→", "->", "-"] {
            if let Some((from, to)) = token.split_once(sep)
                && is_iata(from)
                && is_iata(to)
                && from != to
            {
                return Some(format!("{from} \u{2192} {to}"));
            }
        }
    }
    None
}

fn is_iata(token: &str) -> bool {
    token.len() == 3
        && token.bytes().all(|b| b.is_ascii_uppercase())
        && !matches!(
            token,
            "THE"
                | "AND"
                | "FOR"
                | "YOU"
                | "ARE"
                | "ALL"
                | "NEW"
                | "DAY"
                | "MON"
                | "TUE"
                | "WED"
                | "THU"
                | "FRI"
                | "SAT"
                | "SUN"
                | "JAN"
                | "FEB"
                | "MAR"
                | "APR"
                | "MAY"
                | "JUN"
                | "JUL"
                | "AUG"
                | "SEP"
                | "OCT"
                | "NOV"
                | "DEC"
                | "EST"
                | "PST"
                | "UTC"
                | "GMT"
                | "AM"
                | "PM"
        )
}

fn find_place(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        for prefix in ["terminal ", "gate ", "location:", "address:", "at "] {
            if let Some(pos) = lower.find(prefix) {
                let slice = &trimmed[pos..];
                let end = slice.find(['.', '\n', ';']).unwrap_or(slice.len()).min(60);
                let found = slice[..end]
                    .trim_start_matches("location:")
                    .trim_start_matches("Location:")
                    .trim_start_matches("address:")
                    .trim_start_matches("Address:")
                    .trim_start_matches("at ")
                    .trim();
                if found.len() >= 3 && (prefix != "at " || found.chars().any(char::is_uppercase)) {
                    return Some(found.to_owned());
                }
            }
        }
    }
    None
}

const MONTHS: [&[&str]; 12] = [
    &["january", "jan"],
    &["february", "feb"],
    &["march", "mar"],
    &["april", "apr"],
    &["may"],
    &["june", "jun"],
    &["july", "jul"],
    &["august", "aug"],
    &["september", "sep", "sept"],
    &["october", "oct"],
    &["november", "nov"],
    &["december", "dec"],
];

fn month_number(word: &str) -> Option<i8> {
    let clean = word.trim_end_matches('.').to_ascii_lowercase();
    MONTHS
        .iter()
        .position(|names| names.iter().any(|name| *name == clean))
        .map(|idx| (idx + 1) as i8)
}

fn find_date(text: &str, reference: Date) -> Option<Date> {
    // ISO YYYY-MM-DD
    for token in text.split(|c: char| !c.is_ascii_digit() && c != '-') {
        if token.len() == 10 {
            let parts: Vec<&str> = token.split('-').collect();
            if parts.len() == 3
                && let (Ok(y), Ok(m), Ok(d)) = (
                    parts[0].parse::<i16>(),
                    parts[1].parse::<i8>(),
                    parts[2].parse::<i8>(),
                )
                && let Ok(date) = Date::new(y, m, d)
            {
                return Some(date);
            }
        }
    }
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | ':'))
        .filter(|t| !t.is_empty())
        .collect();
    for i in 0..tokens.len() {
        // Month D [YYYY]
        if let Some(month) = month_number(tokens[i])
            && let Some(day) = tokens.get(i + 1).and_then(|t| parse_day(t))
        {
            let year = tokens
                .get(i + 2)
                .and_then(|t| parse_year(t))
                .unwrap_or_else(|| infer_year(month, day, reference));
            if let Ok(date) = Date::new(year, month, day) {
                return Some(date);
            }
        }
        // D Month [YYYY]
        if let Some(day) = parse_day(tokens[i])
            && let Some(month) = tokens.get(i + 1).and_then(|t| month_number(t))
        {
            let year = tokens
                .get(i + 2)
                .and_then(|t| parse_year(t))
                .unwrap_or_else(|| infer_year(month, day, reference));
            if let Ok(date) = Date::new(year, month, day) {
                return Some(date);
            }
        }
    }
    None
}

fn infer_year(month: i8, day: i8, reference: Date) -> i16 {
    if let Ok(candidate) = Date::new(reference.year(), month, day)
        && candidate >= reference
    {
        return reference.year();
    }
    // Month earlier than reference by > 6 months wraps into next year (e.g. Dec reading Jan flight).
    if reference.month() - month > 6 {
        reference.year() + 1
    } else {
        reference.year()
    }
}

fn parse_day(token: &str) -> Option<i8> {
    let stripped = token
        .trim_end_matches("st")
        .trim_end_matches("nd")
        .trim_end_matches("rd")
        .trim_end_matches("th")
        .trim_end_matches('.');
    if stripped.is_empty() || stripped.len() > 2 || !stripped.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let day: i8 = stripped.parse().ok()?;
    (1..=31).contains(&day).then_some(day)
}

fn parse_year(token: &str) -> Option<i16> {
    let stripped = token.trim_end_matches('.');
    if stripped.len() == 4 && stripped.bytes().all(|b| b.is_ascii_digit()) {
        stripped.parse().ok()
    } else {
        None
    }
}

fn find_time(text: &str) -> Option<Time> {
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')'))
        .filter(|t| !t.is_empty())
        .collect();
    for (idx, token) in tokens.iter().enumerate() {
        let lower = token.trim_end_matches('.').to_ascii_lowercase();
        let (time_part, inline_meridiem) = if let Some(prefix) = lower.strip_suffix("am") {
            (prefix, Some(false))
        } else if let Some(prefix) = lower.strip_suffix("pm") {
            (prefix, Some(true))
        } else {
            (lower.as_str(), None)
        };
        let Some((h_str, m_str)) = time_part.split_once(':') else {
            continue;
        };
        if !(1..=2).contains(&h_str.len())
            || m_str.len() != 2
            || !h_str.bytes().all(|b| b.is_ascii_digit())
            || !m_str.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let Ok(mut hour) = h_str.parse::<i8>() else {
            continue;
        };
        let Ok(minute) = m_str.parse::<i8>() else {
            continue;
        };
        let next_meridiem = if inline_meridiem.is_some() {
            inline_meridiem
        } else {
            match tokens
                .get(idx + 1)
                .map(|t| t.trim_end_matches('.').to_ascii_lowercase())
                .as_deref()
            {
                Some("am" | "a.m") => Some(false),
                Some("pm" | "p.m") => Some(true),
                _ => None,
            }
        };
        match next_meridiem {
            Some(true) if (1..=11).contains(&hour) => hour += 12,
            Some(false) if hour == 12 => hour = 0,
            _ => {}
        }
        if let Ok(time) = Time::new(hour, minute, 0, 0) {
            return Some(time);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_flight_with_code_route_date_time_and_gate() {
        let reading = Coming::shipped()
            .read(
                "Boarding pass: Flight AA 142 JFK to SFO",
                "Departure: Dec 11, 2026 at 8:15 AM. Terminal 4, Gate B12.",
                "reservations@meridian-air.example.test",
                Date::constant(2026, 12, 10),
            )
            .expect("flight");
        assert_eq!(reading.kind, ComingKind::Flight);
        assert_eq!(reading.title, "Flight AA 142 (JFK \u{2192} SFO)");
        assert_eq!(reading.detail, "AA 142 \u{b7} JFK \u{2192} SFO");
        assert_eq!(reading.day, Date::constant(2026, 12, 11));
        assert_eq!(reading.start, Time::constant(8, 15, 0, 0));
        assert_eq!(reading.place, "Terminal 4, Gate B12");
    }

    #[test]
    fn ignores_vague_weekday_prose_without_calendar_date() {
        assert_eq!(
            Coming::shipped().read(
                "Your flight to Lisbon",
                "Check-in for your flight opens Thursday at 9.",
                "tove@example.test",
                Date::constant(2026, 12, 10),
            ),
            None
        );
    }

    #[test]
    fn reads_a_hotel_checkin_with_iso_date() {
        let reading = Coming::shipped()
            .read(
                "Hotel reservation confirmed: Harbor Inn",
                "Check-in: 2026-12-12 15:00. Address: 200 Pier Way.",
                "bookings@harbor-inn.example.test",
                Date::constant(2026, 12, 10),
            )
            .expect("hotel");
        assert_eq!(reading.kind, ComingKind::Hotel);
        assert_eq!(reading.day, Date::constant(2026, 12, 12));
        assert_eq!(reading.start, Time::constant(15, 0, 0, 0));
        assert_eq!(reading.place, "200 Pier Way");
    }
}

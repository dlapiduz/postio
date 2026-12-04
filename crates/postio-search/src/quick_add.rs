use jiff::civil::{Date, Time};
use jiff::{SignedDuration, ZonedDateTime};

use crate::date::{names_a_time, parse_end, parse_when, resolve_local};
use crate::query::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defaults {
    pub length: SignedDuration,
    pub lengths: Vec<(String, SignedDuration)>,
    pub calendars: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<T> {
    pub value: T,
    pub from: Vec<Span>,
}

impl<T> Found<T> {
    pub fn words(&self, line: &str) -> String {
        self.from
            .iter()
            .map(|span| &line[span.start..span.end])
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Length {
    Typed,
    Keyword(String),
    Default,
}

#[derive(Debug, Clone, PartialEq)]
pub enum When {
    At {
        start: ZonedDateTime,
        end: ZonedDateTime,
        length: Length,
    },
    AllDay(Date),
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuickAdd {
    pub what: Found<String>,
    pub when: Option<Found<When>>,
    pub place: Option<Found<String>>,
    pub invitees: Vec<Found<String>>,
    pub calendar: Option<Found<String>>,
    pub reminder: Option<Found<SignedDuration>>,
}

pub fn parse(line: &str, now: ZonedDateTime, defaults: &Defaults) -> QuickAdd {
    let words = words(line);
    let mut roles = vec![Role::Title; words.len()];
    let reminder = reminder(&words, &mut roles, &now);
    let length = length(&words, &mut roles, &now);
    let calendar = hashed(&words, &mut roles, &defaults.calendars)
        .or_else(|| on_calendar(&words, &mut roles, &defaults.calendars));
    let reading = when(&words, &mut roles, &now);
    let timed = matches!(
        &reading,
        Some((
            Reading {
                start: Start::At(_),
                ..
            },
            _
        ))
    );
    if !timed {
        for role in roles.iter_mut().filter(|role| **role == Role::Length) {
            *role = Role::Title;
        }
    }
    let place = place(&words, &mut roles);
    let invitees = invitees(&words, &roles);
    let when = reading.map(|(reading, used)| Found {
        value: match reading.start {
            Start::Day(day) => When::AllDay(day),
            Start::At(start) => {
                let (end, length) = match (reading.end, &length) {
                    (Some(end), _) => (end, Length::Typed),
                    (None, Some(length)) => (later(&start, length.value), Length::Typed),
                    (None, None) => match keyword(&words, &roles, &defaults.lengths) {
                        Some((keyword, length)) => {
                            (later(&start, length), Length::Keyword(keyword))
                        }
                        None => (later(&start, defaults.length), Length::Default),
                    },
                };
                When::At { start, end, length }
            }
        },
        from: spans(&words, &used),
    });
    QuickAdd {
        what: title(&words, &roles),
        when,
        place,
        invitees,
        calendar,
        reminder,
    }
}

fn later(start: &ZonedDateTime, by: SignedDuration) -> ZonedDateTime {
    start.checked_add(by).unwrap_or_else(|_| start.clone())
}

const MAX_RUN: usize = 8;
const FILLERS: &[&str] = &["at", "on", "by", "this", "next"];
const PARTS: &[&str] = &["morning", "afternoon", "evening"];
const SEPARATORS: &[&str] = &["-", "\u{2013}", "to", "until", "till"];
const NAME_STOPS: &[&str] = &["at", "about", "for", "re", "to", "on", "in", "and", "&"];
const ARTICLES: &[&str] = &["the", "a", "an", "my", "our", "your", "his", "her", "their"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Title,
    When,
    Reminder,
    Length,
    Tag,
    Place,
}

struct Word<'a> {
    text: &'a str,
    lower: String,
    span: Span,
}

fn words(line: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut start = None;
    for (at, c) in line.char_indices().chain([(line.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                let text = &line[from..at];
                out.push(Word {
                    text,
                    lower: trimmed(text).to_lowercase(),
                    span: Span::new(from, at),
                });
                start = None;
            }
            _ => {}
        }
    }
    out
}

fn trimmed(text: &str) -> &str {
    text.trim_end_matches([',', '.', ';', ':', '!', '?'])
}

fn free(roles: &[Role], range: std::ops::Range<usize>) -> bool {
    range.end <= roles.len() && roles[range].iter().all(|role| *role == Role::Title)
}

fn mark(roles: &mut [Role], range: std::ops::Range<usize>, role: Role) {
    roles[range].iter_mut().for_each(|slot| *slot = role);
}

fn spans(words: &[Word], used: &[usize]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut last = None;
    for &i in used {
        let span = words[i].span;
        match out.last_mut() {
            Some(run) if last == Some(i.wrapping_sub(1)) => run.end = span.end,
            _ => out.push(span),
        }
        last = Some(i);
    }
    out
}

fn found(words: &[Word], range: std::ops::Range<usize>, value: String) -> Found<String> {
    Found {
        value,
        from: spans(words, &range.collect::<Vec<_>>()),
    }
}

fn amount(words: &[Word], range: std::ops::Range<usize>) -> Option<String> {
    let lowers: Vec<&str> = words
        .get(range)?
        .iter()
        .map(|word| word.lower.as_str())
        .collect();
    let first = lowers.first()?;
    let counted = first.starts_with(|c: char| c.is_ascii_digit()) || matches!(*first, "a" | "an");
    counted.then(|| {
        lowers
            .iter()
            .map(|word| {
                if matches!(*word, "a" | "an") {
                    "1"
                } else {
                    word
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    })
}

fn span_of(text: &str, now: &ZonedDateTime) -> Option<SignedDuration> {
    let end = parse_end(text, now.clone())?;
    Some(end.timestamp().duration_since(now.timestamp()))
}

fn reminder(
    words: &[Word],
    roles: &mut [Role],
    now: &ZonedDateTime,
) -> Option<Found<SignedDuration>> {
    for at in 0..words.len() {
        let asked =
            words[at].lower == "remind" && words.get(at + 1).is_some_and(|w| w.lower == "me");
        let from = if asked { at + 2 } else { at };
        for take in 1..=2 {
            let before = from + take;
            let ends = words
                .get(before)
                .is_some_and(|w| matches!(w.lower.as_str(), "before" | "early" | "ahead"));
            if !ends || !free(roles, at..before + 1) {
                continue;
            }
            if let Some(value) = amount(words, from..before).and_then(|text| span_of(&text, now)) {
                mark(roles, at..before + 1, Role::Reminder);
                return Some(Found {
                    value,
                    from: spans(words, &(at..before + 1).collect::<Vec<_>>()),
                });
            }
        }
    }
    None
}

fn length(
    words: &[Word],
    roles: &mut [Role],
    now: &ZonedDateTime,
) -> Option<Found<SignedDuration>> {
    for at in (0..words.len()).filter(|&at| words[at].lower == "for") {
        for take in (1..=4).rev() {
            let end = at + 1 + take;
            if !free(roles, at..end) {
                continue;
            }
            if let Some(value) = amount(words, at + 1..end).and_then(|text| span_of(&text, now)) {
                mark(roles, at..end, Role::Length);
                return Some(Found {
                    value,
                    from: spans(words, &(at..end).collect::<Vec<_>>()),
                });
            }
        }
    }
    None
}

fn squashed(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn hashed(words: &[Word], roles: &mut [Role], names: &[String]) -> Option<Found<String>> {
    words.iter().enumerate().find_map(|(at, word)| {
        let tag = word.lower.strip_prefix('#')?;
        let name = names.iter().find(|name| squashed(name) == tag)?;
        mark(roles, at..at + 1, Role::Tag);
        Some(found(words, at..at + 1, name.clone()))
    })
}

fn on_calendar(words: &[Word], roles: &mut [Role], names: &[String]) -> Option<Found<String>> {
    let mut names: Vec<&String> = names.iter().collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.split_whitespace().count()));
    for at in (0..words.len()).filter(|&at| words[at].lower == "on") {
        for name in &names {
            let wanted: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
            let mut end = at + 1 + wanted.len();
            let typed = words
                .get(at + 1..end)
                .is_some_and(|typed| typed.iter().map(|word| &word.lower).eq(wanted.iter()));
            if !typed {
                continue;
            }
            if words.get(end).is_some_and(|word| word.lower == "calendar") {
                end += 1;
            }
            if free(roles, at..end) {
                mark(roles, at..end, Role::Tag);
                return Some(found(words, at..end, (*name).clone()));
            }
        }
    }
    None
}

enum Start {
    At(ZonedDateTime),
    Day(Date),
}

struct Reading {
    start: Start,
    end: Option<ZonedDateTime>,
}

fn when(words: &[Word], roles: &mut [Role], now: &ZonedDateTime) -> Option<(Reading, Vec<usize>)> {
    let lowers = |range: std::ops::Range<usize>| -> Vec<String> {
        words[range].iter().map(|word| word.lower.clone()).collect()
    };
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let longest = (at + 1..=words.len().min(at + MAX_RUN)).rev().find(|&end| {
            free(roles, at..end)
                && !FILLERS.contains(&words[end - 1].lower.as_str())
                && read(&lowers(at..end), now).is_some()
        });
        match longest {
            Some(end) => {
                runs.push(at..end);
                at = end;
            }
            None => at += 1,
        }
    }
    let first = runs.first()?.clone();
    let every: Vec<usize> = runs.iter().flat_map(Clone::clone).collect();
    let together = (runs.len() > 1)
        .then(|| {
            let typed: Vec<String> = every.iter().map(|&i| words[i].lower.clone()).collect();
            read(&typed, now)
        })
        .flatten();
    let (reading, used) = match together {
        Some(reading) => (reading, every),
        None => (read(&lowers(first.clone()), now)?, first.collect()),
    };
    for &i in &used {
        roles[i] = Role::When;
    }
    Some((reading, used))
}

fn meridiem(token: &str) -> Option<&'static str> {
    if token.ends_with("am") {
        Some("am")
    } else if token.ends_with("pm") {
        Some("pm")
    } else {
        None
    }
}

fn timeish(token: &str) -> bool {
    let bare = token.trim_end_matches("am").trim_end_matches("pm");
    let (hour, minute) = bare.split_once(':').unwrap_or((bare, "00"));
    (1..=2).contains(&hour.len())
        && minute.len() == 2
        && hour
            .chars()
            .chain(minute.chars())
            .all(|c| c.is_ascii_digit())
}

fn expand(tokens: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for token in tokens {
        let split = token
            .split_once('-')
            .or_else(|| token.split_once('\u{2013}'))
            .filter(|(left, right)| timeish(left) && timeish(right));
        match split {
            Some((left, right)) => out.extend([left.to_owned(), "-".to_owned(), right.to_owned()]),
            None => out.push(token.clone()),
        }
    }
    out
}

fn accepted(tokens: &[String]) -> bool {
    let said: Vec<&str> = tokens
        .iter()
        .map(String::as_str)
        .filter(|token| !FILLERS.contains(token))
        .collect();
    let bare_hour = matches!(said.as_slice(), [one] if one.chars().all(|c| c.is_ascii_digit()))
        && tokens.first().is_none_or(|token| token != "at");
    !said.is_empty() && !said.iter().all(|token| PARTS.contains(token)) && !bare_hour
}

fn start(tokens: &[String], now: &ZonedDateTime) -> Option<Start> {
    if !accepted(tokens) {
        return None;
    }
    let text = tokens.join(" ");
    if names_a_time(&text)? {
        return parse_when(&text, now.clone()).map(Start::At);
    }
    let today = now.date().to_datetime(Time::MIN);
    let midnight = resolve_local(now.time_zone(), today, now)?;
    parse_when(&text, midnight).map(|day| Start::Day(day.date()))
}

fn read(tokens: &[String], now: &ZonedDateTime) -> Option<Reading> {
    let tokens = expand(tokens);
    let Some(sep) = (1..tokens.len().saturating_sub(1)).find(|&k| {
        SEPARATORS.contains(&tokens[k].as_str())
            && (timeish(&tokens[k - 1]) || matches!(tokens[k - 1].as_str(), "am" | "pm"))
            && timeish(&tokens[k + 1])
    }) else {
        return start(&tokens, now).map(|start| Reading { start, end: None });
    };
    let close = sep + 1 + usize::from(tokens.get(sep + 2).is_some_and(|t| t == "am" || t == "pm"));
    let end_text = tokens[sep + 1..=close].join(" ");
    let end_meridiem = meridiem(&tokens[close]);
    let left = sep - 1;
    let mut variants = Vec::new();
    match end_meridiem {
        Some(said)
            if meridiem(&tokens[left]).is_none()
                && tokens[left] != "am"
                && tokens[left] != "pm" =>
        {
            let other = if said == "am" { "pm" } else { "am" };
            variants.push(format!("{}{said}", tokens[left]));
            variants.push(format!("{}{other}", tokens[left]));
        }
        _ => variants.push(tokens[left].clone()),
    }
    variants.into_iter().find_map(|left_token| {
        let mut typed: Vec<String> = tokens[..left].to_vec();
        typed.push(left_token);
        typed.extend(tokens[close + 1..].iter().cloned());
        let Start::At(start) = start(&typed, now)? else {
            return None;
        };
        let end = parse_end(&format!("until {end_text}"), start.clone())?;
        Some(Reading {
            start: Start::At(start),
            end: Some(end),
        })
    })
}

fn place(words: &[Word], roles: &mut [Role]) -> Option<Found<String>> {
    for at in 0..words.len() {
        if roles[at] != Role::Title {
            continue;
        }
        let word = &words[at];
        let first = match word.text {
            "@" => at + 1,
            text if text.starts_with('@') && text.len() > 1 => at,
            _ if word.lower == "at"
                && words
                    .get(at + 1)
                    .is_some_and(|next| next.text.starts_with(char::is_uppercase)) =>
            {
                at + 1
            }
            _ => continue,
        };
        let end = (first..words.len())
            .find(|&i| roles[i] != Role::Title || words[i].lower == "with")
            .unwrap_or(words.len());
        if end <= first {
            continue;
        }
        let typed = (first..end)
            .map(|i| words[i].text)
            .collect::<Vec<_>>()
            .join(" ");
        let value = trimmed(typed.trim_start_matches('@')).to_owned();
        mark(roles, at..end, Role::Place);
        return Some(found(words, at..end, value));
    }
    None
}

fn invitees(words: &[Word], roles: &[Role]) -> Vec<Found<String>> {
    let Some(with) =
        (0..words.len()).find(|&i| roles[i] == Role::Title && words[i].lower == "with")
    else {
        return Vec::new();
    };
    let takes = |i: usize| {
        words.get(i).is_some_and(|word| {
            roles[i] == Role::Title
                && !NAME_STOPS.contains(&word.lower.as_str())
                && !word.text.starts_with('@')
        })
    };
    let mut names = Vec::new();
    let mut at = with + 1;
    while takes(at) && !ARTICLES.contains(&words[at].lower.as_str()) {
        let mut end = at + 1;
        if !words[at].text.ends_with(',')
            && takes(end)
            && words[end].text.starts_with(char::is_uppercase)
        {
            end += 1;
        }
        let value = (at..end)
            .map(|i| trimmed(words[i].text))
            .collect::<Vec<_>>()
            .join(" ");
        names.push(found(words, at..end, value));
        at = if words[end - 1].text.ends_with(',') {
            end
        } else if words
            .get(end)
            .is_some_and(|w| w.lower == "and" || w.lower == "&")
        {
            end + 1
        } else {
            break;
        };
    }
    names
}

fn keyword(
    words: &[Word],
    roles: &[Role],
    lengths: &[(String, SignedDuration)],
) -> Option<(String, SignedDuration)> {
    words
        .iter()
        .zip(roles)
        .filter(|(_, role)| **role == Role::Title)
        .find_map(|(word, _)| lengths.iter().find(|(keyword, _)| *keyword == word.lower))
        .cloned()
}

fn title(words: &[Word], roles: &[Role]) -> Found<String> {
    let kept: Vec<usize> = (0..words.len())
        .filter(|&i| roles[i] == Role::Title)
        .collect();
    let joined = kept
        .iter()
        .map(|&i| words[i].text)
        .collect::<Vec<_>>()
        .join(" ");
    Found {
        value: joined.trim_end_matches([',', ';', ':', '-']).to_owned(),
        from: spans(words, &kept),
    }
}

//! Digest rules read in the one query language: `postio-config` stores queries as text, so
//! whether each reads in full is checked here.

use postio_config::DigestRule;
use postio_search::query::TokenKind;

/// Each query that does not read in full (blank, or an operator it could not read), as a
/// sentence naming the rule. A rule with one is not applied: it would hold mail it never meant.
pub fn unreadable_queries(rule: &DigestRule, today: jiff::civil::Date) -> Vec<String> {
    let name = rule.name.trim();
    rule.queries
        .iter()
        .enumerate()
        .filter_map(|(place, query)| {
            let place = place + 1;
            if query.trim().is_empty() {
                return Some(format!("query {place} of digest rule `{name}` is empty"));
            }
            let parsed = postio_search::parse(query, today);
            let unread: Vec<String> = parsed
                .tokens()
                .iter()
                .filter(|token| matches!(token.kind, TokenKind::Partial(_)))
                .map(|token| format!("`{}`", token.raw))
                .collect();
            (!unread.is_empty()).then(|| {
                format!(
                    "query {place} of digest rule `{name}` has what the query \
                     language cannot read: {}",
                    unread.join(", ")
                )
            })
        })
        .collect()
}

/// "Weekly, Sunday 09:00"; `None` for a rule whose cadence, day or time names no time.
pub fn rule_when(rule: &DigestRule) -> Option<String> {
    use postio_config::Due;
    Some(match rule.due().ok()? {
        Due::Daily { at } => format!("Daily, {}", crate::times::time(at)),
        Due::Weekly { day, at } => {
            let day = jiff::civil::date(2025, 12, 29)
                .checked_add(jiff::Span::new().days(i64::from(day.to_monday_zero_offset())))
                .ok()?
                .strftime("%A");
            format!("Weekly, {day} {}", crate::times::time(at))
        }
        Due::Monthly { day, at } => format!("Monthly, day {day} {}", crate::times::time(at)),
    })
}

pub fn window_subtitle(
    count: u32,
    senders: usize,
    at: jiff::ZonedDateTime,
    now: jiff::ZonedDateTime,
) -> String {
    let messages = if count == 1 { "message" } else { "messages" };
    let people = if senders == 1 { "sender" } else { "senders" };
    let when = if at.date() == now.date() {
        format!("today {}", crate::times::time(at.time()))
    } else {
        crate::times::day_time(at.datetime())
    };
    format!("{count} {messages} from {senders} {people} \u{b7} came due {when}")
}

pub fn preview_heading(count: u32) -> String {
    let messages = if count == 1 { "message" } else { "messages" };
    format!("Would have caught {count} {messages} in the last 90 days")
}

pub fn preview_more(count: u32, shown: usize) -> Option<String> {
    let rest = (count as usize).saturating_sub(shown);
    (rest > 0).then(|| format!("and {rest} more"))
}

pub fn rule_note(senders: usize) -> &'static str {
    if senders > 1 {
        "Mail from these senders with an invite, question or to-do still comes straight to the inbox."
    } else {
        "Mail from this sender with an invite, question or to-do still comes straight to the inbox."
    }
}

pub fn rule_name(names: &[String]) -> String {
    match names {
        [] => "Digest".to_owned(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, two, rest @ ..] => {
            let others = if rest.len() == 1 { "other" } else { "others" };
            format!("{one}, {two} and {} {others}", rest.len())
        }
    }
}

pub fn preview_day(at: jiff::ZonedDateTime, now: jiff::ZonedDateTime) -> String {
    let (day, today) = (at.date(), now.date());
    if day == today {
        "Today".to_owned()
    } else if (today - day).get_days() < 7 && day < today {
        at.strftime("%a").to_string()
    } else {
        at.strftime("%-d %b").to_string()
    }
}

pub fn held_place(rule: &str, delivered: bool) -> String {
    if delivered {
        format!("digest \u{b7} {rule}")
    } else {
        format!("held \u{b7} {rule}")
    }
}

pub const RULES_TITLE: &str = "Digest rules";

pub const RULES_SUBTITLE: &str =
    "Held mail skips the inbox until its digest comes \u{b7} search still finds it";

pub const RULES_EMPTY: &str = "No digest rules yet";

pub fn rules_empty_hint(keymap: &postio_core::Keymap) -> String {
    match crate::hints::key(keymap, postio_core::CommandId::DigestRule) {
        Some(key) => format!("Press {key} on a message to digest its sender"),
        None => "Digest a sender from a message".to_owned(),
    }
}

pub fn holds(count: u32) -> String {
    format!("holds {count}")
}

pub fn next_delivery(at: jiff::ZonedDateTime) -> String {
    format!("next {}", crate::times::day_time(at.datetime()))
}

pub fn rules_footer(keymap: &postio_core::Keymap) -> Vec<crate::hints::Hint> {
    use postio_core::CommandId;
    let mut said = Vec::new();
    said.extend(crate::hints::hint(keymap, CommandId::OpenMessage, "edit"));
    said.extend(crate::hints::hint(
        keymap,
        CommandId::Delete,
        "remove and release",
    ));
    said.extend(crate::hints::hint(keymap, CommandId::Back, "inbox"));
    said
}

pub fn remove_body(holds: u32) -> String {
    let messages = if holds == 1 { "message" } else { "messages" };
    format!(
        "What it holds now \u{2014} {holds} {messages} \u{2014} comes to the inbox, and its \
         senders\u{2019} mail is no longer held."
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Summary,
    List,
    Email,
}

impl Page {
    pub fn opening(has_summary: bool) -> Page {
        if has_summary {
            Page::Summary
        } else {
            Page::List
        }
    }

    pub fn toggled(self, has_summary: bool) -> Option<Page> {
        match (self, has_summary) {
            (_, false) | (Page::Email, _) => None,
            (Page::Summary, true) => Some(Page::List),
            (Page::List, true) => Some(Page::Summary),
        }
    }

    pub fn back(self) -> Option<Page> {
        (self == Page::Email).then_some(Page::Summary)
    }

    pub fn shows_header(self) -> bool {
        self != Page::Email
    }
}

pub fn step_reference(current: Option<usize>, by: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let next = (current.unwrap_or(0) as i32 + by).clamp(0, len as i32 - 1);
    Some(next as usize)
}

pub fn window_title(cadence: Option<postio_model::listing::Cadence>, rule: &str) -> String {
    match crate::focus_row::digest_title(cadence).split_once(" \u{b7} ") {
        Some((cadence, _)) => format!("{cadence} \u{b7} {rule}"),
        None => rule.to_owned(),
    }
}

pub fn archive_all(count: u32) -> String {
    format!("Archive all {count}")
}

pub fn rule_line(when: Option<&str>) -> String {
    match when {
        Some(when) => format!("{when} \u{b7} Edit rule and cadence"),
        None => "Edit rule and cadence".to_owned(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Topic<'a> {
    pub name: &'a str,
    pub start: usize,
    pub statements: &'a [postio_model::summary::SummaryStatement],
}

pub fn topics(statements: &[postio_model::summary::SummaryStatement]) -> Vec<Topic<'_>> {
    let mut runs: Vec<Topic<'_>> = Vec::new();
    for (index, statement) in statements.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if run.name == statement.topic => {
                run.statements = &statements[run.start..=index];
            }
            _ => runs.push(Topic {
                name: &statement.topic,
                start: index,
                statements: &statements[index..=index],
            }),
        }
    }
    runs
}

pub fn topic_heading(topic: &Topic<'_>) -> String {
    let statements = topic.statements.len();
    let messages = topic
        .statements
        .iter()
        .map(|statement| statement.reference.message)
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    format!(
        "{} \u{b7} {statements} {} from {messages} {}",
        topic.name,
        if statements == 1 {
            "statement"
        } else {
            "statements"
        },
        if messages == 1 { "message" } else { "messages" },
    )
}

/// `Reference 3 · Ada Moreno · The rate decision`; a subject alone read as a third heading under
/// the last group.
pub fn reference_title(number: u32, sender: Option<&str>, subject: Option<&str>) -> String {
    let mut said = format!("Reference {number}");
    for part in [sender, subject].into_iter().flatten() {
        if !part.is_empty() {
            said.push_str(" \u{b7} ");
            said.push_str(part);
        }
    }
    said
}

pub fn summary_footer(messages: u32) -> String {
    format!(
        "Written on this computer by the local model from these {messages} messages only. \
         Every statement links to the email it came from."
    )
}

pub const OPEN_FULL_EMAIL: &str = "open the full email";

pub fn cited_banner(number: u32) -> String {
    format!(
        "Cited as {number} in the summary; the passage is highlighted. \
         Esc goes back to the summary in this same window."
    )
}

pub fn source_line(at: Option<usize>, total: usize) -> String {
    format!("Source {} of {total}", at.map_or(0, |index| index + 1))
}

pub const PREVIEW_DAYS: i64 = 90;

pub const CADENCES: [(postio_model::listing::Cadence, &str); 3] = [
    (postio_model::listing::Cadence::Daily, "Daily"),
    (postio_model::listing::Cadence::Weekly, "Weekly"),
    (postio_model::listing::Cadence::Monthly, "Monthly"),
];

pub const WEEKDAYS: [jiff::civil::Weekday; 7] = [
    jiff::civil::Weekday::Monday,
    jiff::civil::Weekday::Tuesday,
    jiff::civil::Weekday::Wednesday,
    jiff::civil::Weekday::Thursday,
    jiff::civil::Weekday::Friday,
    jiff::civil::Weekday::Saturday,
    jiff::civil::Weekday::Sunday,
];

/// A new rule starts weekly, Sunday, 09:00 (indices into `CADENCES` and `WEEKDAYS`).
pub const DEFAULT_CADENCE: usize = 1;
pub const DEFAULT_WEEKDAY: usize = 6;
pub const DEFAULT_MONTH_DAY: usize = 0;
pub const DEFAULT_TIME: &str = "09:00";

pub const TIME_ERROR: &str = "Give the time as 24-hour HH:MM, such as 09:00";

pub const LIKE_THIS_NEEDS_A_MODEL: &str =
    "Digest mail like this needs a model: turn like_this on under [focus.model] in config.toml";

pub const NOTHING_ALIKE: &str = "The model found nothing alike to digest";

pub const QUERY_PLACEHOLDER: &str = "list:weekly.example.org or a search";

pub fn new_rule_heading(senders: usize) -> &'static str {
    if senders > 1 {
        "Digest these senders"
    } else {
        "Digest this sender"
    }
}

pub fn edit_rule_heading(name: &str) -> String {
    format!("Digest rule \u{b7} {name}")
}

pub fn sender_queries(senders: &[postio_model::EmailAddress]) -> Vec<String> {
    senders
        .iter()
        .map(|sender| format!("from:{}", sender.address.to_lowercase()))
        .collect()
}

pub fn sender_line(senders: &[postio_model::EmailAddress]) -> String {
    senders
        .iter()
        .map(|sender| sender.address.to_lowercase())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn is_sender_rule(queries: &[String]) -> bool {
    queries
        .iter()
        .all(|query| query.trim().to_lowercase().starts_with("from:"))
}

pub fn split_queries(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn create_words(editing: bool) -> &'static str {
    if editing { "Save" } else { "Create" }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub cadence: usize,
    pub weekday: usize,
    pub month_day: usize,
    pub at: String,
}

impl Schedule {
    pub fn new_rule() -> Self {
        Schedule {
            cadence: DEFAULT_CADENCE,
            weekday: DEFAULT_WEEKDAY,
            month_day: DEFAULT_MONTH_DAY,
            at: DEFAULT_TIME.to_owned(),
        }
    }

    pub fn of(due: &postio_config::Due) -> Self {
        use postio_config::Due;
        let mut shown = Schedule::new_rule();
        match due {
            Due::Daily { at } => {
                shown.cadence = 0;
                shown.at = crate::times::typed_hh_mm(*at);
            }
            Due::Weekly { day, at } => {
                shown.cadence = 1;
                shown.weekday = WEEKDAYS.iter().position(|each| *each == *day).unwrap_or(6);
                shown.at = crate::times::typed_hh_mm(*at);
            }
            Due::Monthly { day, at } => {
                shown.cadence = 2;
                shown.month_day = day.saturating_sub(1) as usize;
                shown.at = crate::times::typed_hh_mm(*at);
            }
        }
        shown
    }

    pub fn of_rule(rule: &DigestRule) -> Self {
        rule.due()
            .map_or_else(|_| Schedule::new_rule(), |due| Schedule::of(&due))
    }

    pub fn cadence_kind(&self) -> postio_model::listing::Cadence {
        CADENCES[self.cadence.min(2)].0
    }

    pub fn due(&self) -> Result<postio_config::Due, String> {
        use postio_config::Due;
        let at = crate::times::parse_typed_hh_mm(&self.at).ok_or_else(|| TIME_ERROR.to_owned())?;
        Ok(match self.cadence_kind() {
            postio_model::listing::Cadence::Daily => Due::Daily { at },
            postio_model::listing::Cadence::Weekly => Due::Weekly {
                day: WEEKDAYS[self.weekday.min(6)],
                at,
            },
            postio_model::listing::Cadence::Monthly => Due::Monthly {
                day: self.month_day.min(27) as u32 + 1,
                at,
            },
        })
    }
}

pub fn rule_count(count: usize) -> String {
    if count == 1 {
        "1 rule".to_owned()
    } else {
        format!("{count} rules")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleRow {
    pub name: String,
    pub matches: String,
    pub when: Option<String>,
    pub next: Option<String>,
    pub holds: String,
    pub held: u32,
}

pub fn rule_rows(rules: &[DigestRule], held: &[u32], now: &jiff::ZonedDateTime) -> Vec<RuleRow> {
    rules
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            let count = held.get(index).copied().unwrap_or(0);
            RuleRow {
                name: rule.name.clone(),
                matches: rule.queries.join(", "),
                when: rule_when(rule),
                next: rule
                    .due()
                    .ok()
                    .and_then(|due| crate::schedule::next_due(&due, now))
                    .map(next_delivery),
                holds: holds(count),
                held: count,
            }
        })
        .collect()
}

pub const RULE_ROW_BUTTONS: [(postio_core::CommandId, &str); 2] = [
    (postio_core::CommandId::OpenMessage, "Edit"),
    (postio_core::CommandId::Delete, "Remove"),
];

pub fn list_tab(count: usize) -> String {
    if count == 1 {
        "1 message".to_owned()
    } else {
        format!("{count} messages")
    }
}

pub const FROM: &str = "From";

pub const DELIVER: &str = "Deliver";

pub const MATCH_INSTEAD: &str = "Match a list or a search instead\u{2026}";

pub const LIKE_THIS: &str = "Digest mail like this";

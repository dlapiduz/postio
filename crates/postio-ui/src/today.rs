use jiff::tz::TimeZone;
use postio_model::calendar::AgendaEntry;
use postio_model::ids::{EventId, MessageId};
use postio_model::listing::MarkerKind;
use postio_model::today::{ComingUp, FollowUp, NeedsYou};
use postio_model::{Bill, Order, OrderId, OrderStatus};

use crate::times;

pub const NEEDS_YOU_SHOWN: usize = 20;
pub const BRIEF_SHOWN: usize = 5;

pub const TITLE: &str = "Today";

pub const NEEDS_YOU_EMPTY: &str = "Nothing is waiting on you.";
pub const CALENDAR_EMPTY: &str = "Nothing else today.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    CatchUp,
    NeedsYou,
    Calendar,
    OnTheWay,
    BillsDue,
    FollowUps,
    ComingUp,
}

impl PartKind {
    pub fn title(self) -> &'static str {
        match self {
            PartKind::CatchUp => "Catch me up",
            PartKind::NeedsYou => "Needs you",
            PartKind::Calendar => "Calendar",
            PartKind::OnTheWay => "On the way",
            PartKind::BillsDue => "Bills due",
            PartKind::FollowUps => "Follow-ups",
            PartKind::ComingUp => "Coming up",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKey {
    Message(MessageId),
    Event(EventId, jiff::Timestamp),
    Order(OrderId, MessageId),
    /// A line of the brief: its message, and the passage it quotes.
    Brief(MessageId, String),
    BriefMore,
    Bill(MessageId),
    FollowUp(MessageId),
    Coming(MessageId),
    More,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodayRow {
    pub key: RowKey,
    pub title: String,
    pub detail: String,
    /// What the row asks (a question, a to-do) or is (an invitation); empty on an event.
    pub mark: String,
    pub why: Option<String>,
    pub cursor: bool,
}

impl TodayRow {
    /// The second line: the mark, then the detail.
    pub fn detail_line(&self) -> String {
        if self.mark.is_empty() {
            self.detail.clone()
        } else {
            format!("{} \u{b7} {}", self.mark, self.detail)
        }
    }

    pub fn accessible(&self) -> String {
        format!(
            "{}, {}",
            self.title,
            self.why.clone().unwrap_or_else(|| self.detail_line())
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodayPart {
    pub kind: PartKind,
    /// A line under the heading; empty on every part but the brief's.
    pub note: String,
    pub rows: Vec<TodayRow>,
    pub empty: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodayScreen {
    pub parts: Vec<TodayPart>,
    pub loaded: bool,
    pub footer: Vec<crate::hints::Hint>,
}

pub fn footer(keymap: &postio_core::Keymap, on: Option<&RowKey>) -> Vec<crate::hints::Hint> {
    use crate::hints::{hint, pair};
    use postio_core::CommandId;
    let message_verbs = matches!(on, Some(RowKey::Message(_)));
    let done = match on {
        Some(RowKey::Message(_)) => Some(CommandId::Archive),
        Some(RowKey::Bill(_)) => Some(CommandId::DismissBill),
        Some(RowKey::Order(..)) => Some(CommandId::DismissOrder),
        _ => None,
    };
    let done_hint = done.and_then(|command| {
        let label = postio_core::registry::get(command).title.to_lowercase();
        hint(keymap, CommandId::Archive, &label)
    });
    [
        pair(
            keymap,
            CommandId::NextMessage,
            CommandId::PrevMessage,
            "move",
        ),
        hint(
            keymap,
            CommandId::OpenMessage,
            if matches!(on, Some(RowKey::Coming(_))) {
                "open to add to calendar"
            } else {
                "open"
            },
        ),
        hint(keymap, CommandId::Reply, "reply").filter(|_| message_verbs),
        done_hint,
        hint(keymap, CommandId::Snooze, "snooze").filter(|_| message_verbs),
        hint(keymap, CommandId::Back, "back"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief {
    pub title: String,
    pub lines: Vec<BriefLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefLine {
    pub message: MessageId,
    pub group: &'static str,
    pub text: String,
    pub excerpt: String,
}

pub struct Inputs<'a> {
    pub needs: &'a [NeedsYou],
    pub events: &'a [AgendaEntry],
    pub now: jiff::Timestamp,
    pub zone: &'a TimeZone,
    pub cursor: Option<usize>,
    pub loaded: bool,
    pub whys: &'a std::collections::HashMap<MessageId, String>,
    pub orders: &'a [Order],
    pub bills: &'a [Bill],
    pub follow_ups: &'a [FollowUp],
    pub coming: &'a [ComingUp],
    /// What the model read in an order's mail about its arrival.
    pub readings: &'a std::collections::HashMap<OrderId, String>,
    pub brief: Option<&'a Brief>,
}

#[allow(clippy::too_many_arguments)]
pub fn row_count(
    needs: &[NeedsYou],
    events: &[AgendaEntry],
    orders: &[Order],
    bills: &[Bill],
    follow_ups: &[FollowUp],
    coming: &[ComingUp],
    brief: Option<&Brief>,
    now: jiff::Timestamp,
    zone: &TimeZone,
) -> usize {
    let brief_count = brief.map_or(0, |brief| {
        if brief.lines.len() > BRIEF_SHOWN {
            BRIEF_SHOWN + 1
        } else {
            brief.lines.len()
        }
    });
    let needs_count = if needs.len() > NEEDS_YOU_SHOWN {
        NEEDS_YOU_SHOWN + 1
    } else {
        needs.len()
    };
    let (tomorrow_start, after_start) = event_bounds(now, zone);
    let events_count = events
        .iter()
        .filter(|entry| entry.start < tomorrow_start && entry.end > now)
        .count()
        + usize::from(
            events
                .iter()
                .any(|entry| entry.start >= tomorrow_start && entry.start < after_start),
        );
    let coming_end = now + jiff::SignedDuration::from_hours(24 * COMING_UP_DAYS);
    let coming_count = coming
        .iter()
        .filter(|item| item.start >= now && item.start < coming_end)
        .count();
    brief_count
        + needs_count
        + events_count
        + orders.len()
        + bills.len()
        + follow_ups.len()
        + coming_count
}

pub fn screen(inputs: &Inputs) -> TodayScreen {
    let mut needs = needs_rows(inputs.needs, inputs.whys, inputs.now, inputs.zone);
    let mut events = event_rows(inputs.events, inputs.now, inputs.zone);
    let mut on_the_way = order_rows(inputs.orders, inputs.readings);
    let mut brief = inputs.brief.map(brief_rows).unwrap_or_default();
    let mut owed = bill_rows(inputs.bills, inputs.now, inputs.zone);
    let mut waiting = follow_up_rows(inputs.follow_ups, inputs.now, inputs.zone);
    let mut ahead = coming_rows(inputs.coming, inputs.now, inputs.zone);
    if let Some(at) = inputs.cursor {
        for (place, row) in brief
            .iter_mut()
            .chain(needs.iter_mut())
            .chain(events.iter_mut())
            .chain(on_the_way.iter_mut())
            .chain(owed.iter_mut())
            .chain(waiting.iter_mut())
            .chain(ahead.iter_mut())
            .enumerate()
        {
            row.cursor = place == at;
        }
    }
    let mut parts = Vec::new();
    if let Some(shown) = inputs.brief.filter(|brief| !brief.lines.is_empty()) {
        parts.push(TodayPart {
            kind: PartKind::CatchUp,
            note: shown.title.clone(),
            rows: brief,
            empty: "",
        });
    }
    parts.extend([
        TodayPart {
            kind: PartKind::NeedsYou,
            note: String::new(),
            rows: needs,
            empty: NEEDS_YOU_EMPTY,
        },
        TodayPart {
            kind: PartKind::Calendar,
            note: String::new(),
            rows: events,
            empty: CALENDAR_EMPTY,
        },
    ]);
    if !on_the_way.is_empty() {
        parts.push(TodayPart {
            kind: PartKind::OnTheWay,
            note: String::new(),
            rows: on_the_way,
            empty: "",
        });
    }
    if !owed.is_empty() {
        parts.push(TodayPart {
            kind: PartKind::BillsDue,
            note: String::new(),
            rows: owed,
            empty: "",
        });
    }
    if !waiting.is_empty() {
        parts.push(TodayPart {
            kind: PartKind::FollowUps,
            note: String::new(),
            rows: waiting,
            empty: "",
        });
    }
    if !ahead.is_empty() {
        parts.push(TodayPart {
            kind: PartKind::ComingUp,
            note: String::new(),
            rows: ahead,
            empty: "",
        });
    }
    TodayScreen {
        parts,
        loaded: inputs.loaded,
        footer: Vec::new(),
    }
}

fn brief_rows(brief: &Brief) -> Vec<TodayRow> {
    let mut rows: Vec<TodayRow> = brief
        .lines
        .iter()
        .take(BRIEF_SHOWN)
        .map(|line| TodayRow {
            key: RowKey::Brief(line.message, line.excerpt.clone()),
            title: line.text.clone(),
            detail: line.group.to_owned(),
            mark: String::new(),
            why: None,
            cursor: false,
        })
        .collect();
    if brief.lines.len() > BRIEF_SHOWN {
        rows.push(TodayRow {
            key: RowKey::BriefMore,
            title: format!("{} more lines", brief.lines.len() - BRIEF_SHOWN),
            detail: "Open the whole brief".to_owned(),
            mark: String::new(),
            why: None,
            cursor: false,
        });
    }
    rows
}

fn order_rows(
    orders: &[Order],
    readings: &std::collections::HashMap<OrderId, String>,
) -> Vec<TodayRow> {
    orders
        .iter()
        .map(|order| TodayRow {
            key: RowKey::Order(order.id, order.latest),
            title: match &order.number {
                Some(number) => format!("{} \u{b7} order {number}", order.domain),
                None => order.domain.clone(),
            },
            detail: match readings.get(&order.id) {
                Some(arrival) => format!("{} \u{b7} {arrival}", status_words(order.status)),
                None => status_words(order.status).to_owned(),
            },
            mark: String::new(),
            why: None,
            cursor: false,
        })
        .collect()
}

pub const COMING_UP_DAYS: i64 = 7;

fn coming_up(coming: &[ComingUp], now: jiff::Timestamp) -> Vec<&ComingUp> {
    let end = now + jiff::SignedDuration::from_hours(24 * COMING_UP_DAYS);
    let mut shown: Vec<&ComingUp> = coming
        .iter()
        .filter(|item| item.start >= now && item.start < end)
        .collect();
    shown.sort_by_key(|item| (item.start, item.message));
    shown
}

fn coming_rows(coming: &[ComingUp], now: jiff::Timestamp, zone: &TimeZone) -> Vec<TodayRow> {
    coming_up(coming, now)
        .into_iter()
        .map(|item| {
            let at = item.start.to_zoned_datetime(zone.clone());
            let when = format!("{} {}", at.strftime("%a %-d %b"), times::time(at.time()));
            TodayRow {
                key: RowKey::Coming(item.message),
                title: item.title.clone(),
                detail: if item.place.is_empty() {
                    when
                } else {
                    format!("{when} \u{b7} {}", item.place)
                },
                mark: crate::offer::ADD_EVENT.to_owned(),
                why: None,
                cursor: false,
            }
        })
        .collect()
}

fn follow_up_rows(follow_ups: &[FollowUp], now: jiff::Timestamp, zone: &TimeZone) -> Vec<TodayRow> {
    let at = now.to_zoned_datetime(zone.clone());
    follow_ups
        .iter()
        .map(|wait| TodayRow {
            key: RowKey::FollowUp(wait.message),
            title: wait
                .subject
                .clone()
                .unwrap_or_else(|| "(no subject)".to_owned()),
            detail: format!("To {} \u{b7} sent {}", wait.to, sent_on(wait.sent_at, &at)),
            mark: String::new(),
            why: None,
            cursor: false,
        })
        .collect()
}

fn sent_on(sent: jiff::Timestamp, now: &jiff::ZonedDateTime) -> String {
    let day = sent.to_zoned_datetime(now.time_zone().clone());
    let form = if day.year() == now.year() {
        "%a %-d %b"
    } else {
        "%a %-d %b %Y"
    };
    day.strftime(form).to_string()
}

fn bill_rows(bills: &[Bill], now: jiff::Timestamp, zone: &TimeZone) -> Vec<TodayRow> {
    let today = now.to_zoned_datetime(zone.clone()).date();
    bills
        .iter()
        .map(|bill| TodayRow {
            key: RowKey::Bill(bill.message),
            title: bill.domain.clone(),
            detail: due_words(bill.due, today),
            mark: String::new(),
            why: None,
            cursor: false,
        })
        .collect()
}

fn due_words(due: jiff::civil::Date, today: jiff::civil::Date) -> String {
    if due < today {
        format!("Overdue \u{b7} was due {}", due.strftime("%-d %b"))
    } else if due == today {
        "Due today".to_owned()
    } else if Some(due) == today.tomorrow().ok() {
        "Due tomorrow".to_owned()
    } else {
        format!("Due {}", due.strftime("%a %-d %b"))
    }
}

fn status_words(status: OrderStatus) -> &'static str {
    match status {
        OrderStatus::Ordered => "Ordered",
        OrderStatus::Shipped => "Shipped",
        OrderStatus::OutForDelivery => "Out for delivery",
        OrderStatus::Delivered => "Delivered",
        OrderStatus::Cancelled => "Cancelled",
        OrderStatus::Returned => "Returned",
    }
}

fn needs_rows(
    needs: &[NeedsYou],
    whys: &std::collections::HashMap<MessageId, String>,
    now: jiff::Timestamp,
    zone: &TimeZone,
) -> Vec<TodayRow> {
    let mut rows: Vec<TodayRow> = needs
        .iter()
        .take(NEEDS_YOU_SHOWN)
        .map(|row| TodayRow {
            key: RowKey::Message(row.message),
            title: row
                .subject
                .clone()
                .unwrap_or_else(|| "(no subject)".to_owned()),
            detail: needs_detail(row, now, zone),
            mark: mark_of(row.kind).to_owned(),
            why: whys.get(&row.message).cloned(),
            cursor: false,
        })
        .collect();
    if needs.len() > NEEDS_YOU_SHOWN {
        rows.push(TodayRow {
            key: RowKey::More,
            title: format!("{} more are waiting on you", needs.len() - NEEDS_YOU_SHOWN),
            detail: "Show all".to_owned(),
            mark: String::new(),
            why: None,
            cursor: false,
        });
    }
    rows
}

fn mark_of(kind: MarkerKind) -> &'static str {
    match kind {
        MarkerKind::Question => "Question",
        MarkerKind::Todo => "To-do",
        MarkerKind::Invite => "Invitation",
        MarkerKind::NoReply => "No reply yet",
    }
}

fn needs_detail(row: &NeedsYou, now: jiff::Timestamp, zone: &TimeZone) -> String {
    let who = row
        .sender
        .as_deref()
        .or(row.sender_address.as_deref())
        .unwrap_or_default();
    let Some(due) = row.due_at else {
        return who.to_owned();
    };
    let due_words = if due < now {
        "overdue".to_owned()
    } else {
        let day = due.to_zoned_datetime(zone.clone());
        let today = now.to_zoned_datetime(zone.clone()).date();
        let when = if day.date() == today {
            "today".to_owned()
        } else if day.date() == today.tomorrow().unwrap_or(today) {
            "tomorrow".to_owned()
        } else {
            day.strftime("%a %-d %b").to_string()
        };
        format!("due {when} {}", times::time(day.time()))
    };
    if who.is_empty() {
        due_words
    } else {
        format!("{who} · {due_words}")
    }
}

fn event_bounds(now: jiff::Timestamp, zone: &TimeZone) -> (jiff::Timestamp, jiff::Timestamp) {
    let today = now.to_zoned_datetime(zone.clone()).date();
    let start_of = |date: jiff::civil::Date| {
        date.to_zoned_datetime(zone.clone())
            .map_or(jiff::Timestamp::MAX, |at| at.timestamp())
    };
    let tomorrow = today.tomorrow().unwrap_or(today);
    (
        start_of(tomorrow),
        start_of(tomorrow.tomorrow().unwrap_or(tomorrow)),
    )
}

fn todays_events<'a>(
    events: &'a [AgendaEntry],
    now: jiff::Timestamp,
    zone: &TimeZone,
) -> Vec<&'a AgendaEntry> {
    let (tomorrow_start, after_start) = event_bounds(now, zone);
    let mut sorted: Vec<&AgendaEntry> = events.iter().collect();
    sorted.sort_by_key(|entry| (entry.start, entry.event));
    let mut shown: Vec<&AgendaEntry> = sorted
        .iter()
        .copied()
        .filter(|entry| entry.start < tomorrow_start && entry.end > now)
        .collect();
    shown.extend(
        sorted
            .into_iter()
            .find(|entry| entry.start >= tomorrow_start && entry.start < after_start),
    );
    shown
}

fn event_rows(events: &[AgendaEntry], now: jiff::Timestamp, zone: &TimeZone) -> Vec<TodayRow> {
    todays_events(events, now, zone)
        .into_iter()
        .map(|entry| {
            let when = if entry.all_day {
                "All day".to_owned()
            } else {
                let clock = |at: jiff::Timestamp| at.to_zoned_datetime(zone.clone()).time();
                times::span(clock(entry.start), clock(entry.end))
            };
            let later = entry.start.to_zoned_datetime(zone.clone()).date()
                > now.to_zoned_datetime(zone.clone()).date();
            let when = if later {
                format!("Tomorrow {when}")
            } else {
                when
            };
            TodayRow {
                key: RowKey::Event(entry.event, entry.start),
                title: entry.title.clone(),
                detail: if entry.conflict {
                    format!("{when} · overlaps another")
                } else {
                    when
                },
                mark: String::new(),
                why: None,
                cursor: false,
            }
        })
        .collect()
}

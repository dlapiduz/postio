use jiff::tz::TimeZone;
use postio_model::calendar::AgendaEntry;
use postio_model::ids::{EventId, MessageId};
use postio_model::listing::MarkerKind;
use postio_model::today::{ComingKind, ComingUp, FollowUp, NeedsYou};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartColumn {
    /// Schedule, flights/travel, packages, and bills — the day's logistics.
    Primary,
    /// Mail waiting on you, replies awaited, and the catch-up brief.
    Secondary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowBadge {
    pub label: String,
    pub tone: BadgeTone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlanceKind {
    Calendar,
    Flight,
    Package,
    Bill,
    NeedsYou,
    FollowUp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlanceChip {
    pub kind: GlanceKind,
    pub label: String,
    pub tone: BadgeTone,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TodayHeader {
    pub date_line: String,
    pub summary: String,
    pub glance: Vec<GlanceChip>,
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

    pub fn column(self) -> PartColumn {
        match self {
            PartKind::Calendar | PartKind::ComingUp | PartKind::OnTheWay | PartKind::BillsDue => {
                PartColumn::Primary
            }
            PartKind::NeedsYou | PartKind::FollowUps | PartKind::CatchUp => PartColumn::Secondary,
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
    pub badge: Option<RowBadge>,
    /// Right-aligned compact metadata (time span, order number, bill amount).
    pub meta: String,
    /// Optional hex colour for calendar dots.
    pub accent_color: Option<String>,
    /// Delivery stage 1..=4 for packages (`Ordered` -> `Delivered`).
    pub progress: Option<u8>,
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
        let mut parts = vec![self.title.clone()];
        if let Some(badge) = &self.badge
            && !self.detail_line().contains(&badge.label)
        {
            parts.push(badge.label.clone());
        }
        parts.push(self.why.clone().unwrap_or_else(|| self.detail_line()));
        if !self.meta.is_empty() && !self.detail.contains(&self.meta) {
            parts.push(self.meta.clone());
        }
        parts.join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodayPart {
    pub kind: PartKind,
    pub column: PartColumn,
    /// Compact count or status shown beside the heading.
    pub subtitle: String,
    /// A line under the heading; empty on every part but the brief's.
    pub note: String,
    pub rows: Vec<TodayRow>,
    pub empty: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodayScreen {
    pub header: TodayHeader,
    pub parts: Vec<TodayPart>,
    pub loaded: bool,
    pub footer: Vec<crate::hints::Hint>,
}

pub fn footer(keymap: &postio_core::Keymap, on: Option<&RowKey>) -> Vec<crate::hints::Hint> {
    footer_for(keymap, on, false)
}

pub fn footer_for(
    keymap: &postio_core::Keymap,
    on: Option<&RowKey>,
    event_needs_rsvp: bool,
) -> Vec<crate::hints::Hint> {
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
        hint(keymap, CommandId::AcceptInvite, "accept").filter(|_| event_needs_rsvp),
        hint(keymap, CommandId::DeclineInvite, "decline").filter(|_| event_needs_rsvp),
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
    let shown_events = todays_events(inputs.events, inputs.now, inputs.zone);
    let shown_coming = coming_up(inputs.coming, inputs.now);
    let header = build_header(inputs, &shown_events, &shown_coming);

    let mut needs = needs_rows(inputs.needs, inputs.whys, inputs.now, inputs.zone);
    let mut events = event_rows_from(&shown_events, inputs.now, inputs.zone);
    let mut on_the_way = order_rows(inputs.orders, inputs.readings);
    let mut brief = inputs.brief.map(brief_rows).unwrap_or_default();
    let mut owed = bill_rows(inputs.bills, inputs.now, inputs.zone);
    let mut waiting = follow_up_rows(inputs.follow_ups, inputs.now, inputs.zone);
    let mut ahead = coming_rows_from(&shown_coming, inputs.now, inputs.zone);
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
        let count = shown.lines.len();
        parts.push(TodayPart {
            kind: PartKind::CatchUp,
            column: PartKind::CatchUp.column(),
            subtitle: plural(count, "update", "updates"),
            note: shown.title.clone(),
            rows: brief,
            empty: "",
        });
    }
    parts.extend([
        TodayPart {
            kind: PartKind::NeedsYou,
            column: PartKind::NeedsYou.column(),
            subtitle: if inputs.needs.is_empty() {
                String::new()
            } else {
                format!("{} waiting", inputs.needs.len())
            },
            note: String::new(),
            rows: needs,
            empty: NEEDS_YOU_EMPTY,
        },
        TodayPart {
            kind: PartKind::Calendar,
            column: PartKind::Calendar.column(),
            subtitle: if shown_events.is_empty() {
                String::new()
            } else {
                plural(shown_events.len(), "event", "events")
            },
            note: String::new(),
            rows: events,
            empty: CALENDAR_EMPTY,
        },
    ]);
    if !on_the_way.is_empty() {
        let parcels = Parcels::of(inputs.orders);
        parts.push(TodayPart {
            kind: PartKind::OnTheWay,
            column: PartKind::OnTheWay.column(),
            subtitle: parcels.said(|moving| format!("{moving} in transit")),
            note: String::new(),
            rows: on_the_way,
            empty: "",
        });
    }
    if !owed.is_empty() {
        parts.push(TodayPart {
            kind: PartKind::BillsDue,
            column: PartKind::BillsDue.column(),
            subtitle: format!("{} unpaid", inputs.bills.len()),
            note: String::new(),
            rows: owed,
            empty: "",
        });
    }
    if !waiting.is_empty() {
        parts.push(TodayPart {
            kind: PartKind::FollowUps,
            column: PartKind::FollowUps.column(),
            subtitle: format!("{} awaiting reply", inputs.follow_ups.len()),
            note: String::new(),
            rows: waiting,
            empty: "",
        });
    }
    if !ahead.is_empty() {
        let flights = shown_coming
            .iter()
            .filter(|item| item.kind == ComingKind::Flight)
            .count();
        let subtitle = if flights > 0 && flights == shown_coming.len() {
            plural(flights, "flight", "flights")
        } else {
            format!("{} in next 7 days", shown_coming.len())
        };
        parts.push(TodayPart {
            kind: PartKind::ComingUp,
            column: PartKind::ComingUp.column(),
            subtitle,
            note: String::new(),
            rows: ahead,
            empty: "",
        });
    }
    TodayScreen {
        header,
        parts,
        loaded: inputs.loaded,
        footer: Vec::new(),
    }
}

fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn build_header(inputs: &Inputs, events: &[&AgendaEntry], coming: &[&ComingUp]) -> TodayHeader {
    let local_now = inputs.now.to_zoned_datetime(inputs.zone.clone());
    let today = local_now.date();
    let date_line = local_now.strftime("%A, %-d %B").to_string();

    let mut glance = Vec::new();
    let mut highlights = Vec::new();

    if !events.is_empty() {
        let today_events = events
            .iter()
            .filter(|entry| entry.start.to_zoned_datetime(inputs.zone.clone()).date() == today)
            .count();
        let chip_label = if today_events > 0 {
            plural(today_events, "event today", "events today")
        } else {
            "Tomorrow's agenda".to_owned()
        };
        glance.push(GlanceChip {
            kind: GlanceKind::Calendar,
            label: chip_label,
            tone: BadgeTone::Accent,
        });
        if let Some(first) = events.first()
            && let Some(countdown) = relative_event_label(first, inputs.now, inputs.zone)
        {
            highlights.push(format!("{}: {countdown}", first.title));
        }
    }

    if !coming.is_empty() {
        let flights = coming
            .iter()
            .filter(|item| item.kind == ComingKind::Flight)
            .count();
        let label = if flights > 0 {
            plural(flights, "flight", "flights")
        } else {
            plural(coming.len(), "booking", "bookings")
        };
        glance.push(GlanceChip {
            kind: GlanceKind::Flight,
            label: label.clone(),
            tone: BadgeTone::Accent,
        });
        highlights.push(format!("{label} coming up"));
    }

    if !inputs.orders.is_empty() {
        let parcels = Parcels::of(inputs.orders);
        glance.push(GlanceChip {
            kind: GlanceKind::Package,
            label: parcels.said(|moving| plural(moving, "package", "packages")),
            tone: if parcels.out > 0 || parcels.moving == 0 {
                BadgeTone::Success
            } else {
                BadgeTone::Accent
            },
        });
        highlights.push(if parcels.out > 0 {
            format!(
                "{} out for delivery",
                plural(parcels.out, "package", "packages")
            )
        } else if parcels.moving > 0 {
            format!(
                "{} on the way",
                plural(parcels.moving, "package", "packages")
            )
        } else {
            format!(
                "{} delivered",
                plural(parcels.delivered, "package", "packages")
            )
        });
    }

    if !inputs.bills.is_empty() {
        let overdue = inputs.bills.iter().any(|bill| bill.due < today);
        let due_today = inputs.bills.iter().any(|bill| bill.due == today);
        let label = if inputs.bills.len() == 1
            && let Some(amount) = &inputs.bills[0].amount
        {
            format!("1 bill \u{b7} {amount}")
        } else {
            plural(inputs.bills.len(), "bill due", "bills due")
        };
        glance.push(GlanceChip {
            kind: GlanceKind::Bill,
            label,
            tone: if overdue {
                BadgeTone::Danger
            } else if due_today {
                BadgeTone::Warning
            } else {
                BadgeTone::Neutral
            },
        });
        if overdue {
            highlights.push("overdue bill".to_owned());
        }
    }

    if !inputs.needs.is_empty() {
        let urgent = inputs
            .needs
            .iter()
            .any(|row| row.due_at.is_some_and(|due| due <= inputs.now));
        glance.push(GlanceChip {
            kind: GlanceKind::NeedsYou,
            label: format!("{} need reply", inputs.needs.len()),
            tone: if urgent {
                BadgeTone::Warning
            } else {
                BadgeTone::Accent
            },
        });
    }

    if !inputs.follow_ups.is_empty() {
        glance.push(GlanceChip {
            kind: GlanceKind::FollowUp,
            label: format!("{} awaiting reply", inputs.follow_ups.len()),
            tone: BadgeTone::Neutral,
        });
    }

    highlights.truncate(3);
    let summary = if !inputs.loaded {
        String::new()
    } else if !highlights.is_empty() {
        highlights.join(" \u{b7} ")
    } else if !inputs.needs.is_empty() {
        format!(
            "{} waiting on your reply",
            plural(inputs.needs.len(), "email", "emails")
        )
    } else {
        "Clear schedule — nothing waiting on you.".to_owned()
    };

    TodayHeader {
        date_line,
        summary,
        glance,
    }
}

fn brief_rows(brief: &Brief) -> Vec<TodayRow> {
    let mut rows: Vec<TodayRow> = brief
        .lines
        .iter()
        .take(BRIEF_SHOWN)
        .map(|line| {
            let tone = match line.group {
                "Decided" => BadgeTone::Success,
                "Asked of you" => BadgeTone::Warning,
                _ => BadgeTone::Neutral,
            };
            TodayRow {
                key: RowKey::Brief(line.message, line.excerpt.clone()),
                title: line.text.clone(),
                detail: line.group.to_owned(),
                mark: String::new(),
                why: None,
                cursor: false,
                badge: Some(RowBadge {
                    label: line.group.to_owned(),
                    tone,
                }),
                meta: String::new(),
                accent_color: None,
                progress: None,
            }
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
            badge: None,
            meta: String::new(),
            accent_color: None,
            progress: None,
        });
    }
    rows
}

/// What has arrived is not in transit: each is counted for what it is.
struct Parcels {
    moving: usize,
    out: usize,
    delivered: usize,
}

impl Parcels {
    fn of(orders: &[Order]) -> Parcels {
        let count = |status| orders.iter().filter(|order| order.status == status).count();
        let delivered = count(OrderStatus::Delivered);
        Parcels {
            moving: orders.len() - delivered,
            out: count(OrderStatus::OutForDelivery),
            delivered,
        }
    }

    fn said(&self, moving: impl Fn(usize) -> String) -> String {
        let mut said = Vec::new();
        if self.moving > 0 {
            said.push(moving(self.moving));
        }
        if self.out > 0 {
            said.push(format!("{} out today", self.out));
        }
        if self.delivered > 0 {
            said.push(format!("{} delivered", self.delivered));
        }
        said.join(" \u{b7} ")
    }
}

/// What a notice says it is about, where its subject says: `Delivered 2 items: Clothing` names
/// the clothing. A subject with no such part names nothing.
fn about(subject: &str) -> Option<&str> {
    let (_, named) = subject.split_once(": ")?;
    let named = named.trim();
    (!named.is_empty()).then_some(named)
}

fn order_rows(
    orders: &[Order],
    readings: &std::collections::HashMap<OrderId, String>,
) -> Vec<TodayRow> {
    orders
        .iter()
        .map(|order| {
            let merchant = order
                .merchant
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&order.domain);
            let arrival = readings
                .get(&order.id)
                .map(String::as_str)
                .or(order.arrival.as_deref())
                .filter(|text| !text.trim().is_empty());
            let (tone, progress) = match order.status {
                OrderStatus::Ordered => (BadgeTone::Neutral, Some(1)),
                OrderStatus::Shipped => (BadgeTone::Accent, Some(2)),
                OrderStatus::OutForDelivery => (BadgeTone::Success, Some(3)),
                OrderStatus::Delivered => (BadgeTone::Success, Some(4)),
                OrderStatus::Cancelled | OrderStatus::Returned => (BadgeTone::Neutral, None),
            };
            TodayRow {
                key: RowKey::Order(order.id, order.latest),
                title: match (&order.number, order.subject.as_deref().and_then(about)) {
                    (Some(number), _) => format!("{merchant} \u{b7} order {number}"),
                    (None, Some(about)) => format!("{merchant} \u{b7} {about}"),
                    (None, None) => merchant.to_owned(),
                },
                detail: match arrival {
                    Some(arrival) => format!("{} \u{b7} {arrival}", status_words(order.status)),
                    None => status_words(order.status).to_owned(),
                },
                mark: String::new(),
                why: None,
                cursor: false,
                badge: Some(RowBadge {
                    label: status_words(order.status).to_owned(),
                    tone,
                }),
                meta: order
                    .number
                    .as_deref()
                    .map(|num| format!("#{num}"))
                    .unwrap_or_default(),
                accent_color: None,
                progress,
            }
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

fn coming_rows_from(coming: &[&ComingUp], now: jiff::Timestamp, zone: &TimeZone) -> Vec<TodayRow> {
    let today = now.to_zoned_datetime(zone.clone()).date();
    coming
        .iter()
        .map(|item| {
            let at = item.start.to_zoned_datetime(zone.clone());
            let day_label = if at.date() == today {
                "Today".to_owned()
            } else if Some(at.date()) == today.tomorrow().ok() {
                "Tomorrow".to_owned()
            } else {
                at.strftime("%a %-d %b").to_string()
            };
            let when = format!("{day_label} {}", times::time(at.time()));
            let full_when = format!("{} {}", at.strftime("%a %-d %b"), times::time(at.time()));
            let badge_label = match item.kind {
                ComingKind::Flight => "Flight",
                ComingKind::Hotel => "Hotel check-in",
                ComingKind::Travel => "Travel",
                ComingKind::Appointment => "Appointment",
                ComingKind::Event => crate::offer::ADD_EVENT,
            };
            TodayRow {
                key: RowKey::Coming(item.message),
                title: item.title.clone(),
                detail: if item.place.is_empty() {
                    full_when
                } else {
                    format!("{full_when} \u{b7} {}", item.place)
                },
                mark: crate::offer::ADD_EVENT.to_owned(),
                why: None,
                cursor: false,
                badge: Some(RowBadge {
                    label: badge_label.to_owned(),
                    tone: BadgeTone::Accent,
                }),
                meta: when,
                accent_color: None,
                progress: None,
            }
        })
        .collect()
}

fn follow_up_rows(follow_ups: &[FollowUp], now: jiff::Timestamp, zone: &TimeZone) -> Vec<TodayRow> {
    let at = now.to_zoned_datetime(zone.clone());
    follow_ups
        .iter()
        .map(|wait| {
            let days = now.duration_since(wait.sent_at).as_hours().max(0) / 24;
            let badge = if days >= 1 {
                Some(RowBadge {
                    label: format!("{days}d waiting"),
                    tone: if days >= 3 {
                        BadgeTone::Warning
                    } else {
                        BadgeTone::Neutral
                    },
                })
            } else {
                Some(RowBadge {
                    label: "Awaiting reply".to_owned(),
                    tone: BadgeTone::Neutral,
                })
            };
            let sent = sent_on(wait.sent_at, &at);
            TodayRow {
                key: RowKey::FollowUp(wait.message),
                title: wait
                    .subject
                    .clone()
                    .unwrap_or_else(|| "(no subject)".to_owned()),
                detail: format!("To {} \u{b7} sent {sent}", wait.to),
                mark: String::new(),
                why: None,
                cursor: false,
                badge,
                meta: sent,
                accent_color: None,
                progress: None,
            }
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
        .map(|bill| {
            let title = bill
                .biller
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&bill.domain)
                .to_owned();
            let (badge_label, tone) = if bill.due < today {
                ("Overdue".to_owned(), BadgeTone::Danger)
            } else if bill.due == today {
                ("Due today".to_owned(), BadgeTone::Warning)
            } else if Some(bill.due) == today.tomorrow().ok() {
                ("Due tomorrow".to_owned(), BadgeTone::Warning)
            } else {
                let days = today.until(bill.due).map_or(0, |span| span.get_days());
                (
                    if days > 0 {
                        format!("Due in {days}d")
                    } else {
                        "Bill due".to_owned()
                    },
                    BadgeTone::Neutral,
                )
            };
            TodayRow {
                key: RowKey::Bill(bill.message),
                title,
                detail: due_words(bill.due, today),
                mark: String::new(),
                why: None,
                cursor: false,
                badge: Some(RowBadge {
                    label: badge_label,
                    tone,
                }),
                meta: bill.amount.clone().unwrap_or_default(),
                accent_color: None,
                progress: None,
            }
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
    let today = now.to_zoned_datetime(zone.clone()).date();
    let mut rows: Vec<TodayRow> = needs
        .iter()
        .take(NEEDS_YOU_SHOWN)
        .map(|row| {
            let (badge_label, tone, meta) = match row.due_at {
                Some(due) if due < now => ("Overdue", BadgeTone::Danger, "Overdue".to_owned()),
                Some(due) => {
                    let due_local = due.to_zoned_datetime(zone.clone());
                    let when = if due_local.date() == today {
                        format!("Today {}", times::time(due_local.time()))
                    } else if Some(due_local.date()) == today.tomorrow().ok() {
                        format!("Tomorrow {}", times::time(due_local.time()))
                    } else {
                        due_local.strftime("%a %-d %b").to_string()
                    };
                    let tone = if due_local.date() == today {
                        BadgeTone::Warning
                    } else {
                        BadgeTone::Accent
                    };
                    (mark_of(row.kind), tone, when)
                }
                None => {
                    let tone = match row.kind {
                        MarkerKind::Question | MarkerKind::Invite => BadgeTone::Accent,
                        MarkerKind::Todo | MarkerKind::NoReply => BadgeTone::Neutral,
                    };
                    (mark_of(row.kind), tone, String::new())
                }
            };
            TodayRow {
                key: RowKey::Message(row.message),
                title: row
                    .subject
                    .clone()
                    .unwrap_or_else(|| "(no subject)".to_owned()),
                detail: needs_detail(row, now, zone),
                mark: mark_of(row.kind).to_owned(),
                why: whys.get(&row.message).cloned(),
                cursor: false,
                badge: Some(RowBadge {
                    label: badge_label.to_owned(),
                    tone,
                }),
                meta,
                accent_color: None,
                progress: None,
            }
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
            badge: None,
            meta: String::new(),
            accent_color: None,
            progress: None,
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

fn relative_event_label(
    entry: &AgendaEntry,
    now: jiff::Timestamp,
    zone: &TimeZone,
) -> Option<String> {
    if entry.all_day {
        return None;
    }
    if entry.start <= now && entry.end > now {
        let mins = entry.end.duration_since(now).as_mins().max(1);
        return Some(format!("Now \u{b7} {mins}m left"));
    }
    let until_mins = entry.start.duration_since(now).as_mins();
    if (1..=120).contains(&until_mins) {
        if until_mins >= 60 {
            let h = until_mins / 60;
            let m = until_mins % 60;
            return Some(if m == 0 {
                format!("in {h}h")
            } else {
                format!("in {h}h {m}m")
            });
        }
        return Some(format!("in {until_mins}m"));
    }
    let later = entry.start.to_zoned_datetime(zone.clone()).date()
        > now.to_zoned_datetime(zone.clone()).date();
    if later {
        let clock = entry.start.to_zoned_datetime(zone.clone()).time();
        Some(format!("tomorrow {}", times::time(clock)))
    } else {
        let clock = entry.start.to_zoned_datetime(zone.clone()).time();
        Some(format!("at {}", times::time(clock)))
    }
}

fn event_rows_from(
    events: &[&AgendaEntry],
    now: jiff::Timestamp,
    zone: &TimeZone,
) -> Vec<TodayRow> {
    let today = now.to_zoned_datetime(zone.clone()).date();
    events
        .iter()
        .map(|entry| {
            let when = if entry.all_day {
                "All day".to_owned()
            } else {
                let clock = |at: jiff::Timestamp| at.to_zoned_datetime(zone.clone()).time();
                times::span(clock(entry.start), clock(entry.end))
            };
            let later = entry.start.to_zoned_datetime(zone.clone()).date() > today;
            let when = if later {
                format!("Tomorrow {when}")
            } else {
                when
            };
            let mut detail_parts = vec![when.clone()];
            if !entry.location.is_empty() {
                detail_parts.push(entry.location.clone());
            }
            if entry.conflict {
                detail_parts.push("overlaps another".to_owned());
            }
            let badge = if entry.my_partstat.as_deref() == Some("NEEDS-ACTION") {
                Some(RowBadge {
                    label: "RSVP".to_owned(),
                    tone: BadgeTone::Warning,
                })
            } else if entry.conflict {
                Some(RowBadge {
                    label: "Overlap".to_owned(),
                    tone: BadgeTone::Warning,
                })
            } else if !entry.all_day && entry.start <= now && entry.end > now {
                Some(RowBadge {
                    label: "Now".to_owned(),
                    tone: BadgeTone::Accent,
                })
            } else if !entry.all_day {
                let mins = entry.start.duration_since(now).as_mins();
                if (1..=120).contains(&mins) {
                    Some(RowBadge {
                        label: if mins >= 60 {
                            let h = mins / 60;
                            let m = mins % 60;
                            if m == 0 {
                                format!("In {h}h")
                            } else {
                                format!("In {h}h {m}m")
                            }
                        } else {
                            format!("In {mins}m")
                        },
                        tone: BadgeTone::Accent,
                    })
                } else if later {
                    Some(RowBadge {
                        label: "Tomorrow".to_owned(),
                        tone: BadgeTone::Neutral,
                    })
                } else {
                    None
                }
            } else if later {
                Some(RowBadge {
                    label: "Tomorrow".to_owned(),
                    tone: BadgeTone::Neutral,
                })
            } else {
                None
            };
            TodayRow {
                key: RowKey::Event(entry.event, entry.start),
                title: entry.title.clone(),
                detail: detail_parts.join(" · "),
                mark: String::new(),
                why: None,
                cursor: false,
                badge,
                meta: when,
                accent_color: entry.colour.clone(),
                progress: None,
            }
        })
        .collect()
}

//! The Contacts view's words and shapes without a toolkit; a toolkit adds no word of its own.

use jiff::civil::Weekday;
use postio_core::{CommandId, Keymap};
use postio_model::{
    CARD_RECENT, ContactArrival, ContactCardRead, ContactKind, ContactListRow, ContactTab,
    ContactsOverview, RecentMessage, ReviewSummary,
};

use crate::contact_popover::{Avatar, Tile, avatar, first_name, reply_word};
use crate::hints::Hint;

pub fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn tab_title(tab: ContactTab) -> &'static str {
    match tab {
        ContactTab::All => "All",
        ContactTab::People => "People",
        ContactTab::Companies => "Companies",
        ContactTab::Lists => "Lists and newsletters",
        ContactTab::Automated => "Automated",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabView {
    pub tab: ContactTab,
    pub title: String,
    /// `None` for All, whose count is the strip's total.
    pub count: Option<String>,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewLine {
    pub lead: String,
    pub text: String,
    pub button: String,
    pub key: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripView {
    pub title: String,
    pub key: Option<String>,
    pub total: String,
    pub tabs: Vec<TabView>,
    pub filter_placeholder: String,
    pub filter_key: Option<String>,
    pub new_label: String,
    pub new_key: Option<String>,
    pub new_enabled: bool,
    pub review: Option<ReviewLine>,
}

pub fn review_text(review: &ReviewSummary) -> String {
    let plural = |n: u32, one: &str, many: &str| -> String {
        let count = if n >= postio_model::REVIEW_CAP {
            format!("{}+", postio_model::REVIEW_CAP)
        } else {
            n.to_string()
        };
        format!("{count} {}", if n == 1 { one } else { many })
    };
    let mut parts = Vec::new();
    if review.duplicates > 0 {
        parts.push(plural(
            review.duplicates,
            "set of contacts may be the same person",
            "sets of contacts may be the same person",
        ));
    }
    if review.bounced > 0 {
        parts.push(plural(
            review.bounced,
            "address bounced recently",
            "addresses bounced recently",
        ));
    }
    if review.frequent_unsaved > 0 {
        parts.push(plural(
            review.frequent_unsaved,
            "person you write to often isn't saved",
            "people you write to often aren't saved",
        ));
    }
    parts.join(" · ")
}

pub fn strip(overview: &ContactsOverview, tab: ContactTab, keymap: &Keymap) -> StripView {
    let review_words = review_text(&overview.review);
    StripView {
        title: "Contacts".to_owned(),
        key: keymap.binding(CommandId::OpenContacts).map(str::to_owned),
        total: thousands(overview.total),
        tabs: overview
            .tabs
            .iter()
            .map(|(each, count)| TabView {
                tab: *each,
                title: tab_title(*each).to_owned(),
                count: (*each != ContactTab::All).then(|| thousands(*count)),
                on: *each == tab,
            })
            .collect(),
        filter_placeholder: "Filter contacts".to_owned(),
        filter_key: keymap.binding(CommandId::ContactsFilter).map(str::to_owned),
        new_label: "New contact".to_owned(),
        new_key: keymap.binding(CommandId::ContactNew).map(str::to_owned),
        new_enabled: true,
        review: (!review_words.is_empty()).then(|| ReviewLine {
            lead: "Worth a look:".to_owned(),
            text: review_words,
            button: "Review".to_owned(),
            key: keymap
                .binding(CommandId::ContactsSuggestions)
                .map(str::to_owned),
            enabled: true,
        }),
    }
}

pub fn letter_of(sort_key: &str) -> char {
    sort_key
        .chars()
        .next()
        .filter(|c| c.is_alphabetic())
        .and_then(|c| c.to_uppercase().next())
        .unwrap_or('#')
}

pub fn tag_of(row: &ContactListRow) -> Option<String> {
    match row.arrival {
        Some(ContactArrival::Filtered) => Some("filtered".to_owned()),
        Some(ContactArrival::Blocked) => Some("blocked".to_owned()),
        Some(ContactArrival::Digest) => Some(match &row.digest_cadence {
            Some(cadence) => format!("digest {cadence}"),
            None => "digest".to_owned(),
        }),
        _ if row.notify => Some("notify".to_owned()),
        _ if row.html_original => Some("always original".to_owned()),
        _ => None,
    }
}

pub fn when_word(at: Option<jiff::Timestamp>, now: jiff::ZonedDateTime) -> String {
    let Some(at) = at else {
        return String::new();
    };
    let local = at.to_zoned_datetime(now.time_zone().clone());
    let days = i64::from((now.date() - local.date()).get_days());
    match days {
        ..=0 => "today".to_owned(),
        1..=6 => local.strftime("%a").to_string(),
        _ if local.year() == now.year() => local.strftime("%-d %b").to_string(),
        _ => local.strftime("%b %Y").to_string(),
    }
}

fn noun(n: u32, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}

pub fn count_line(row: &ContactListRow) -> String {
    match row.kind {
        ContactKind::Person => noun(row.messages, "message", "messages"),
        ContactKind::Company => format!("company · {}", noun(row.messages, "message", "messages")),
        ContactKind::List => format!("list · {}", noun(row.messages, "message", "messages")),
        ContactKind::Newsletter => {
            format!("newsletter · {}", noun(row.messages, "issue", "issues"))
        }
        ContactKind::Automated => {
            format!("automated · {}", noun(row.messages, "message", "messages"))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub marked: bool,
    pub id: postio_model::ContactId,
    pub avatar: Avatar,
    pub name: String,
    pub tag: Option<String>,
    pub address: String,
    pub when: String,
    pub count_line: String,
    pub letter: Option<char>,
}

/// `before` is the previous row's sort key; `None` for the first row.
pub fn row(row: &ContactListRow, before: Option<&str>, now: jiff::ZonedDateTime) -> RowView {
    let letter = letter_of(&row.sort_key);
    let address = match (&row.preferred, row.address_count) {
        (Some(address), n) if n > 1 => format!("{address} +{}", n - 1),
        (Some(address), _) => address.clone(),
        (None, _) => String::new(),
    };
    RowView {
        marked: false,
        id: row.id,
        avatar: avatar(row.id, &row.name, row.kind),
        name: row.name.clone(),
        tag: tag_of(row),
        address,
        when: when_word(row.last_seen_at, now.clone()),
        count_line: count_line(row),
        letter: before
            .map(letter_of)
            .is_none_or(|previous| previous != letter)
            .then_some(letter),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardButton {
    pub label: String,
    pub command: CommandId,
    pub key: Option<String>,
    pub primary: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressLine {
    pub address: String,
    pub primary: bool,
    pub note: String,
    pub bounced: Option<String>,
    pub can_split: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchLine {
    pub title: String,
    pub note: String,
    pub on: bool,
    /// `None` for a line the arrival control changes (a newsletter's digest).
    pub switch: Option<postio_model::CardSwitch>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonthStrip {
    /// Twelve heights, oldest first, 0.0 to 1.0 of the tallest month.
    pub bars: Vec<f32>,
    pub from: String,
    pub caption: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardLine {
    pub label: String,
    pub text: String,
    pub state: String,
    pub yours: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChipView {
    pub kind: String,
    pub name: String,
}

pub fn this_computer(keymap: &Keymap) -> &'static str {
    if keymap.platform() == Some(postio_config::paths::Platform::Apple) {
        "this Mac"
    } else {
        "this computer"
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardView {
    pub id: postio_model::ContactId,
    pub avatar: Avatar,
    pub name: String,
    pub role: String,
    pub buttons: Vec<CardButton>,
    pub addresses_title: String,
    pub addresses: Vec<AddressLine>,
    pub also_seen: Option<String>,
    pub arrival_title: String,
    pub arrival: Vec<crate::contact_popover::ArrivalOption>,
    pub switches: Vec<SwitchLine>,
    pub notes_title: String,
    pub notes: Option<String>,
    pub notes_foot: String,
    pub stats_title: String,
    pub tiles: Vec<Tile>,
    pub months: MonthStrip,
    pub lines_title: String,
    pub lines: Vec<CardLine>,
    pub files_title: Option<String>,
    pub files: Vec<FileChipView>,
    pub keys_title: Option<String>,
    pub keys: Vec<KeyLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyLine {
    pub fingerprint: String,
    pub text: String,
}

pub fn key_lines(keys: &[postio_model::CardKey]) -> Vec<KeyLine> {
    keys.iter()
        .map(|key| {
            let mut text = format!(
                "From {}",
                crate::source::key_sources(&key.sources, &key.address)
            );
            if key.revoked {
                text.push_str(" · revoked");
            } else if key.accepted {
                text.push_str(&format!(" · accepted for {}", key.address));
            }
            KeyLine {
                fingerprint: crate::source::fingerprint(&key.fingerprint),
                text,
            }
        })
        .collect()
}

pub fn is_correspondent(kind: ContactKind) -> bool {
    matches!(kind, ContactKind::Person | ContactKind::Company)
}

fn kind_word(kind: ContactKind) -> &'static str {
    match kind {
        ContactKind::Person => "Person",
        ContactKind::Company => "Company",
        ContactKind::List => "Mailing list",
        ContactKind::Newsletter => "Newsletter",
        ContactKind::Automated => "Automated sender",
    }
}

pub fn role_line(card: &ContactCardRead) -> String {
    let person = &card.person;
    let mut parts = vec![kind_word(person.kind).to_owned()];
    if is_correspondent(person.kind) {
        let work: Vec<String> = [&person.title, &person.organization]
            .into_iter()
            .flatten()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
            .collect();
        if !work.is_empty() {
            parts.push(work.join(", "));
        }
        parts.push(
            if person.is_saved() {
                "saved"
            } else {
                "not saved yet"
            }
            .to_owned(),
        );
    } else {
        parts.push(
            match person.kind {
                ContactKind::Newsletter => "recognised from its unsubscribe header",
                ContactKind::List => "recognised from its list headers",
                _ => "recognised as automated",
            }
            .to_owned(),
        );
        parts.push("stays in Postio, not synced".to_owned());
    }
    if !card.groups.is_empty() {
        parts.push(format!("groups: {}", card.groups.join(", ")));
    }
    parts.join(" · ")
}

pub fn file_kind(name: &str, mime: &str) -> String {
    let from_name = name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| !ext.is_empty() && ext.len() <= 5 && ext.chars().all(char::is_alphanumeric));
    from_name
        .or_else(|| mime.rsplit('/').next())
        .unwrap_or("FILE")
        .chars()
        .take(4)
        .collect::<String>()
        .to_uppercase()
}

pub fn frequency(recent: &[RecentMessage]) -> Option<(String, Option<Weekday>)> {
    let mut ins: Vec<jiff::Timestamp> = recent
        .iter()
        .filter(|message| !message.outgoing)
        .map(|message| message.at)
        .collect();
    if ins.len() < 3 {
        return None;
    }
    ins.sort();
    let mut gaps: Vec<i64> = ins
        .windows(2)
        .map(|pair| pair[1].duration_since(pair[0]).as_hours())
        .collect();
    gaps.sort();
    let days = gaps[gaps.len() / 2] as f64 / 24.0;
    let word = if days < 1.5 {
        "daily".to_owned()
    } else if (5.0..=9.0).contains(&days) {
        "weekly".to_owned()
    } else if (12.0..=16.0).contains(&days) {
        "fortnightly".to_owned()
    } else if (25.0..=35.0).contains(&days) {
        "monthly".to_owned()
    } else {
        format!("every {} days", days.round() as i64)
    };
    let mut by_day = [0u32; 7];
    for at in &ins {
        by_day[jiff::tz::Offset::UTC
            .to_datetime(*at)
            .weekday()
            .to_monday_zero_offset() as usize] += 1;
    }
    let (best, count) = by_day
        .iter()
        .enumerate()
        .max_by_key(|(_, count)| **count)
        .map(|(day, count)| (day, *count))?;
    let weekday = (word == "weekly" && count * 2 >= ins.len() as u32)
        .then(|| Weekday::from_monday_zero_offset(best as i8).ok())
        .flatten();
    Some((word, weekday))
}

fn weekday_plural(day: Weekday) -> String {
    let name = match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    };
    format!("on {name}s")
}

pub fn card(card: &ContactCardRead, keymap: &Keymap, now: jiff::ZonedDateTime) -> CardView {
    let person = &card.person;
    let name = person.shown_as().into_owned();
    let first = first_name(person);
    let correspondent = is_correspondent(person.kind);
    let bind = |command| keymap.binding(command).map(str::to_owned);
    let button = |label: &str, command, primary, enabled| CardButton {
        label: label.to_owned(),
        command,
        key: bind(command),
        primary,
        enabled,
    };
    let buttons = if correspondent {
        vec![
            button("Write", CommandId::ContactCompose, true, true),
            button("All mail", CommandId::ContactShowMail, false, true),
            button("Edit", CommandId::ContactEdit, false, true),
        ]
    } else {
        let all = if person.kind == ContactKind::Newsletter {
            "All issues"
        } else {
            "All messages"
        };
        let mut buttons = vec![button(all, CommandId::ContactShowMail, true, true)];
        if !card.issues.is_empty() {
            buttons.push(button("Unsubscribe", CommandId::Unsubscribe, false, true));
        }
        buttons.push(button("Edit", CommandId::ContactEdit, false, true));
        buttons
    };
    let preferred = person.preferred_address().map(|owned| owned.id);
    let mut addresses: Vec<AddressLine> = person
        .addresses
        .iter()
        .map(|owned| {
            let primary = Some(owned.id) == preferred;
            let note = if primary {
                "primary · replies go here".to_owned()
            } else {
                match owned.last_seen_at {
                    Some(at) => format!(
                        "last used {} · {}",
                        at.to_zoned_datetime(now.time_zone().clone())
                            .strftime("%B %Y"),
                        noun(owned.times_seen, "message", "messages")
                    ),
                    None => noun(owned.times_seen, "message", "messages"),
                }
            };
            AddressLine {
                address: owned.address.address.clone(),
                primary,
                note,
                bounced: card
                    .address_notes
                    .iter()
                    .find(|note| note.address == owned.id)
                    .and_then(|note| note.bounced_at)
                    .map(|at| {
                        format!(
                            "bounced {}",
                            at.to_zoned_datetime(now.time_zone().clone())
                                .strftime("%-d %b")
                        )
                    }),
                can_split: person.addresses.len() > 1,
            }
        })
        .collect();
    addresses.sort_by_key(|line| !line.primary);
    let seen: Vec<String> = {
        let shown = person.display_name().to_owned();
        let mut names: Vec<String> = Vec::new();
        for owned in &person.addresses {
            if let Some(name) = owned
                .address
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty() && *name != shown)
                && !names.iter().any(|known| known == name)
            {
                names.push(name.to_owned());
            }
        }
        names
            .into_iter()
            .map(|name| format!("\u{201c}{name}\u{201d}"))
            .collect()
    };
    let also_seen = match seen.as_slice() {
        [] => None,
        [one] => Some(format!("Also seen as {one} in headers")),
        [rest @ .., last] => Some(format!(
            "Also seen as {} and {last} in headers",
            rest.join(", ")
        )),
    };
    let in_force = card.settings.arrival.unwrap_or(card.default_arrival);
    let arrival = crate::contact_popover::ARRIVALS
        .into_iter()
        .map(|(label, each)| crate::contact_popover::ArrivalOption {
            label: label.to_owned(),
            arrival: each,
            on: each == in_force,
        })
        .collect();
    let html_on = card.settings.html_treatment.as_deref() == Some("paper");
    let switches = if correspondent {
        vec![
            SwitchLine {
                title: format!("Notify me when {first} writes"),
                note: "A quiet badge, even when Focus is in the background".to_owned(),
                on: card.settings.notify,
                switch: Some(postio_model::CardSwitch::Notify),
            },
            SwitchLine {
                title: format!("Always show {first}\u{2019}s HTML as sent"),
                note: if html_on {
                    "Their own background and fonts, whatever the app colours say"
                } else {
                    "Off: the usual rule decides"
                }
                .to_owned(),
                on: html_on,
                switch: Some(postio_model::CardSwitch::HtmlAsSent),
            },
            SwitchLine {
                title: "Remind if no reply, by default".to_owned(),
                note: match card.settings.remind_days {
                    Some(days) => format!(
                        "When you write to {first}, turn on {} for {days} {}",
                        keymap
                            .binding(CommandId::RemindIfNoReply)
                            .map(|key| crate::hints::short(key)
                                .replace("cmd+", "\u{2318}")
                                .to_uppercase())
                            .unwrap_or_else(|| "it".to_owned()),
                        if days == 1 { "day" } else { "days" }
                    ),
                    None => format!("Off: nothing waits on {first}'s reply unless you ask"),
                },
                on: card.settings.remind_days.is_some(),
                switch: Some(postio_model::CardSwitch::Remind),
            },
        ]
    } else {
        let digest = match (&card.settings.digest, in_force) {
            (Some(digest), _) => {
                let day = digest
                    .day
                    .as_deref()
                    .map(|day| format!(", {day}"))
                    .unwrap_or_default();
                format!("In the {} digest{day} {}", digest.cadence, digest.at)
            }
            (None, ContactArrival::Digest) => "In a digest".to_owned(),
            (None, _) => "Not in a digest".to_owned(),
        };
        vec![
            SwitchLine {
                title: digest,
                note: "Edit the rule with d".to_owned(),
                on: in_force == ContactArrival::Digest,
                switch: None,
            },
            SwitchLine {
                title: "Always show its HTML as sent".to_owned(),
                note: if html_on {
                    "It sets its own background"
                } else {
                    "Off: the usual rule decides"
                }
                .to_owned(),
                on: html_on,
                switch: Some(postio_model::CardSwitch::HtmlAsSent),
            },
            SwitchLine {
                title: match card.settings.archive_after_days {
                    Some(days) => format!("Archive issues after {days} days"),
                    None => "Archive issues automatically".to_owned(),
                },
                note: "Read or not; they stay searchable".to_owned(),
                on: card.settings.archive_after_days.is_some(),
                switch: Some(postio_model::CardSwitch::Archive),
            },
        ]
    };
    let stats = &card.stats;
    let year: u32 = stats.months.iter().map(|(_, n)| *n).sum();
    let tiles = if correspondent {
        vec![
            Tile {
                value: thousands(stats.messages),
                caption: if stats.messages == 1 {
                    "message"
                } else {
                    "messages"
                }
                .to_owned(),
            },
            Tile {
                value: thousands(stats.from_you),
                caption: "from you".to_owned(),
            },
            Tile {
                value: reply_word(stats.reply_median()),
                caption: "replies in".to_owned(),
            },
            Tile {
                value: when_word(stats.last, now.clone()),
                caption: match stats.last {
                    Some(at) => {
                        format!(
                            "last {}",
                            crate::times::time(
                                at.to_zoned_datetime(now.time_zone().clone()).time()
                            )
                        )
                    }
                    None => "last".to_owned(),
                },
            },
        ]
    } else {
        let (cadence, day) = frequency(&stats.recent).unwrap_or_else(|| ("—".to_owned(), None));
        vec![
            Tile {
                value: thousands(year),
                caption: if year == 1 {
                    "issue this year"
                } else {
                    "issues this year"
                }
                .to_owned(),
            },
            Tile {
                value: thousands(stats.opened),
                caption: "you opened".to_owned(),
            },
            Tile {
                value: cadence,
                caption: day
                    .map(weekday_plural)
                    .unwrap_or_else(|| "between issues".to_owned()),
            },
            Tile {
                value: when_word(stats.last, now.clone()),
                caption: "last issue".to_owned(),
            },
        ]
    };
    let this_month = postio_model::month_key(now.timestamp());
    let by_month = |month: i64| {
        stats
            .months
            .iter()
            .find(|(key, _)| *key == month)
            .map_or(0, |(_, n)| *n)
    };
    let counts: Vec<u32> = (0..12)
        .map(|back| by_month(this_month - 11 + back))
        .collect();
    let tallest = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    let month_label = |month: i64| {
        let (year, index) = (month.div_euclid(12), month.rem_euclid(12));
        jiff::civil::Date::new((year as i32) as i16, (index as u32 + 1) as i8, 1)
            .ok()
            .map(|day| day.strftime("%b %Y").to_string())
            .unwrap_or_default()
    };
    let months = MonthStrip {
        bars: counts.iter().map(|n| *n as f32 / tallest).collect(),
        from: month_label(this_month - 11),
        caption: "messages per month".to_owned(),
        to: month_label(this_month),
    };
    let (lines_title, lines) = if correspondent {
        (
            "Open between you".to_owned(),
            card.open
                .iter()
                .take(CARD_RECENT as usize)
                .map(|item| CardLine {
                    label: match item.side {
                        postio_model::OpenSide::WaitingOnYou => "Waiting on you".to_owned(),
                        postio_model::OpenSide::WaitingOnThem => format!("Waiting on {first}"),
                    },
                    text: item.text.clone(),
                    state: String::new(),
                    yours: item.side == postio_model::OpenSide::WaitingOnYou,
                })
                .collect(),
        )
    } else {
        (
            "Recent issues".to_owned(),
            card.issues
                .iter()
                .map(|issue| CardLine {
                    label: when_word(Some(issue.at), now.clone()),
                    text: issue.subject.clone(),
                    state: if issue.opened { "opened" } else { "not opened" }.to_owned(),
                    yours: false,
                })
                .collect(),
        )
    };
    CardView {
        id: person.id,
        avatar: avatar(person.id, &name, person.kind),
        name,
        role: role_line(card),
        buttons,
        addresses_title: "Addresses".to_owned(),
        addresses,
        also_seen,
        arrival_title: format!("How mail from {first} arrives"),
        arrival,
        switches,
        notes_title: "Notes".to_owned(),
        notes: person
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .map(str::to_owned),
        notes_foot: format!("Kept on {}.", this_computer(keymap)),
        stats_title: if correspondent {
            "Your mail together"
        } else {
            "Its mail"
        }
        .to_owned(),
        tiles,
        months,
        lines_title,
        lines,
        files_title: correspondent.then(|| format!("Recent files from {first}")),
        files: if correspondent {
            card.files
                .iter()
                .map(|file| FileChipView {
                    kind: file_kind(&file.name, &file.mime),
                    name: file.name.clone(),
                })
                .collect()
        } else {
            Vec::new()
        },
        keys_title: (!card.keys.is_empty()).then(|| "Keys".to_owned()),
        keys: key_lines(&card.keys),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterView {
    pub hints: Vec<Hint>,
    pub status: String,
}

pub fn footer(overview: &ContactsOverview, keymap: &Keymap) -> FooterView {
    use crate::hints::{hint, pair};
    let hints = [
        pair(
            keymap,
            CommandId::NextMessage,
            CommandId::PrevMessage,
            "move",
        ),
        hint(keymap, CommandId::ContactShowMail, "all mail with them"),
        hint(keymap, CommandId::ContactCompose, "write"),
        hint(keymap, CommandId::ContactEdit, "edit"),
        hint(
            keymap,
            CommandId::ContactPopover,
            "contact popover, anywhere",
        ),
        hint(keymap, CommandId::ContactJoin, "merge selected"),
        hint(keymap, CommandId::ContactsFilter, "filter"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut status = format!(
        "{} {} \u{b7} {} saved",
        thousands(overview.total),
        if overview.total == 1 {
            "contact"
        } else {
            "contacts"
        },
        thousands(overview.saved)
    );
    if let Some((made, of)) = overview.building {
        status = format!(
            "Building contacts, {} of {} \u{b7} {status}",
            thousands(made),
            thousands(of)
        );
    }
    FooterView { hints, status }
}

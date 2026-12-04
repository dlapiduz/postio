//! The known-sender popover without a toolkit: avatar, tiles, open lines, arrival control, actions.
use postio_core::{CommandId, Keymap};
use postio_model::{
    Contact, ContactArrival, ContactId, ContactKind, ContactStats, OpenItem, OpenSide,
};

/// Muted and mid-dark so white initials read; chosen by id, so a person's is the same everywhere.
pub const PALETTE: [u32; 8] = [
    0x5b6b7a, 0x9a6a2f, 0xb0624a, 0x4f7a5a, 0x8a5a9a, 0x3d6f9a, 0x7a64b0, 0xa07a3c,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Avatar {
    pub text: String,
    pub rgb: u32,
    /// `false` for a list, newsletter or robot: a rounded square.
    pub round: bool,
}

pub fn kind_glyph(kind: ContactKind) -> Option<&'static str> {
    match kind {
        ContactKind::List => Some("≡"),
        ContactKind::Newsletter => Some("✉"),
        ContactKind::Automated => Some("⚙"),
        ContactKind::Person | ContactKind::Company => None,
    }
}

pub fn initials(name: &str) -> String {
    let name = name.split('@').next().unwrap_or(name);
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || matches!(c, '.' | '_' | '-'))
        .filter(|word| word.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    let letter = |word: &str| word.chars().next().into_iter().flat_map(char::to_uppercase);
    match words.as_slice() {
        [] => "?".to_owned(),
        [only] => letter(only).collect(),
        [first, .., last] => letter(first).chain(letter(last)).collect(),
    }
}

pub fn avatar(id: ContactId, name: &str, kind: ContactKind) -> Avatar {
    let glyph = kind_glyph(kind);
    Avatar {
        text: glyph.map_or_else(|| initials(name), str::to_owned),
        rgb: PALETTE[id.get().unsigned_abs() as usize % PALETTE.len()],
        round: glyph.is_none(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub value: String,
    pub caption: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenLine {
    pub label: String,
    pub text: String,
    pub yours: bool,
    pub message: postio_model::MessageId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrivalOption {
    pub label: String,
    pub arrival: ContactArrival,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub label: String,
    pub command: CommandId,
    pub key: Option<String>,
    pub primary: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoverView {
    pub address: String,
    pub avatar: Avatar,
    pub name: String,
    pub subline: String,
    pub role: String,
    pub tiles: [Tile; 3],
    pub open: Vec<OpenLine>,
    pub arrival_title: String,
    pub arrival: Vec<ArrivalOption>,
    pub actions: Vec<Action>,
    pub intro: Option<IntroView>,
    pub hints: Vec<crate::hints::Hint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntroView {
    pub sent: String,
    pub status: String,
    pub signature_title: Option<String>,
    pub signature_lines: Vec<String>,
    pub signature_foot: Option<String>,
}

pub const MAX_OPEN: usize = 2;

#[derive(Debug)]
pub struct Facts<'a> {
    pub person: &'a Contact,
    pub address: &'a str,
    pub stats: &'a ContactStats,
    pub open: &'a [OpenItem],
    pub arrival: Option<ContactArrival>,
    pub default_arrival: ContactArrival,
    pub card: bool,
    pub introduction: Option<&'a postio_model::Introduction>,
}

pub fn first_name(person: &Contact) -> String {
    let given = person.given_name.as_deref().map(str::trim).unwrap_or("");
    if !given.is_empty() {
        return given.to_owned();
    }
    person
        .display_name()
        .split_whitespace()
        .next()
        .unwrap_or("them")
        .to_owned()
}

pub fn role_line(person: &Contact) -> String {
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let parts: Vec<String> = [filled(&person.title), filled(&person.organization)]
        .into_iter()
        .flatten()
        .collect();
    if !parts.is_empty() {
        return parts.join(", ");
    }
    match person.kind {
        ContactKind::Company => "Company".to_owned(),
        ContactKind::List => "Mailing list".to_owned(),
        ContactKind::Newsletter => "Newsletter".to_owned(),
        ContactKind::Automated => "Automated sender".to_owned(),
        ContactKind::Person if person.is_saved() => "In your contacts".to_owned(),
        ContactKind::Person => "Seen in your mail".to_owned(),
    }
}

pub fn last_word(last: Option<jiff::Timestamp>, now: jiff::ZonedDateTime) -> String {
    let Some(last) = last else {
        return "—".to_owned();
    };
    let local = last.to_zoned_datetime(now.time_zone().clone());
    let days = i64::from((now.date() - local.date()).get_days());
    match days {
        ..=0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        2..=6 => local.strftime("%A").to_string().to_lowercase(),
        _ if local.year() == now.year() => local.strftime("%-d %b").to_string(),
        _ => local.strftime("%b %Y").to_string(),
    }
}

fn count_tile(count: u32, one: &str, many: &str) -> Tile {
    Tile {
        value: count.to_string(),
        caption: if count == 1 { one } else { many }.to_owned(),
    }
}

/// `~45 min`, `~3 h`, `~2 d`; `—` when the ring has too few answers.
pub fn reply_word(median: Option<jiff::SignedDuration>) -> String {
    let Some(median) = median else {
        return "—".to_owned();
    };
    let minutes = median.as_mins().max(1);
    if minutes < 60 {
        format!("~{minutes} min")
    } else if minutes < 48 * 60 {
        format!("~{} h", (minutes + 30) / 60)
    } else {
        format!("~{} d", (minutes + 12 * 60) / (24 * 60))
    }
}

pub fn tiles(stats: &ContactStats, now: jiff::ZonedDateTime) -> [Tile; 3] {
    [
        count_tile(stats.messages, "message", "messages"),
        Tile {
            value: reply_word(stats.reply_median()),
            caption: "replies in".to_owned(),
        },
        Tile {
            value: last_word(stats.last, now.clone()),
            caption: "last".to_owned(),
        },
    ]
}

pub fn view(facts: &Facts<'_>, keymap: &Keymap, now: jiff::ZonedDateTime) -> PopoverView {
    let person = facts.person;
    let first = first_name(person);
    let name = person.shown_as().into_owned();
    let open = facts
        .open
        .iter()
        .take(MAX_OPEN)
        .map(|item| OpenLine {
            label: match item.side {
                OpenSide::WaitingOnYou => "Waiting on you".to_owned(),
                OpenSide::WaitingOnThem => format!("Waiting on {first}"),
            },
            text: item.text.clone(),
            yours: item.side == OpenSide::WaitingOnYou,
            message: item.message,
        })
        .collect();
    let in_force = facts.arrival.unwrap_or(facts.default_arrival);
    let arrival = ARRIVALS
        .into_iter()
        .map(|(label, arrival)| ArrivalOption {
            label: label.to_owned(),
            arrival,
            on: arrival == in_force,
        })
        .collect();
    let action = |label: &str, command: CommandId, primary: bool, enabled: bool| Action {
        label: label.to_owned(),
        command,
        key: keymap.binding(command).map(str::to_owned),
        primary,
        enabled,
    };
    let intro = facts
        .introduction
        .map(|introduction| intro_view(introduction, facts.stats, keymap, now.clone()));
    let actions = if intro.is_some() {
        vec![
            action("Add contact", CommandId::ContactAdd, true, true),
            action("Not now", CommandId::Back, false, true),
            action("Ignore sender", CommandId::ContactIgnore, false, true),
        ]
    } else {
        vec![
            action("All mail", CommandId::ContactShowMail, true, true),
            action("Write", CommandId::ContactCompose, false, true),
            action("Open card", CommandId::ContactOpenCard, false, facts.card),
        ]
    };
    PopoverView {
        intro,
        address: facts.address.to_owned(),
        avatar: avatar(person.id, &name, person.kind),
        name,
        subline: person
            .addresses
            .iter()
            .find(|owned| {
                owned
                    .address
                    .address
                    .eq_ignore_ascii_case(facts.address.trim())
            })
            .map_or_else(
                || facts.address.to_owned(),
                |owned| owned.address.address.clone(),
            ),
        role: role_line(person),
        tiles: tiles(facts.stats, now.clone()),
        open,
        hints: [
            crate::hints::pair(
                keymap,
                CommandId::ContactArrivalPrev,
                CommandId::ContactArrivalNext,
                "choose",
            ),
            crate::hints::hint(keymap, CommandId::ContactSetArrival, "default rules"),
        ]
        .into_iter()
        .flatten()
        .collect(),
        arrival_title: format!("Mail from {first} arrives in"),
        arrival,
        actions,
    }
}

pub fn intro_view(
    introduction: &postio_model::Introduction,
    stats: &ContactStats,
    keymap: &Keymap,
    now: jiff::ZonedDateTime,
) -> IntroView {
    let last_at = introduction.last_at;
    let when = last_at.map(|at| {
        let local = at.to_zoned_datetime(now.time_zone().clone());
        format!(
            "{} {}",
            last_word(Some(at), now.clone()),
            crate::times::time(local.time())
        )
    });
    let sent = match (stats.messages, when) {
        (1, Some(when)) => format!("Sent 1 message \u{b7} {when}"),
        (n, Some(when)) => format!("Sent {n} messages \u{b7} last {when}"),
        (1, None) => "Sent 1 message".to_owned(),
        (n, None) => format!("Sent {n} messages"),
    };
    let first = if stats.messages <= 1 {
        let day = last_at.map_or_else(|| "today".to_owned(), |at| last_word(Some(at), now.clone()));
        format!("First email {day}")
    } else {
        format!("{} emails so far", stats.messages)
    };
    let with = match introduction.with.as_slice() {
        [] => String::new(),
        [one] => format!("; {one} is on copy"),
        [one, two] => format!("; {one} and {two} are on copy"),
        [one, two, more @ ..] => format!("; {one}, {two} and {} more are on copy", more.len()),
    };
    let details = &introduction.details;
    let work: Vec<&str> = [details.title.as_deref(), details.company.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let reach: Vec<&str> = details
        .phones
        .first()
        .map(String::as_str)
        .into_iter()
        .chain(details.websites.first().map(String::as_str))
        .collect();
    let signature_lines: Vec<String> = [work.join(" \u{b7} "), reach.join(" \u{b7} ")]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect();
    let said = !signature_lines.is_empty();
    IntroView {
        sent,
        status: format!("Not saved yet. {first}{with}."),
        signature_title: said.then(|| "From their signature".to_owned()),
        signature_lines,
        signature_foot: said.then(|| {
            format!(
                "Read on {}. Added only if you save.",
                crate::contacts_view::this_computer(keymap)
            )
        }),
    }
}

pub const ARRIVALS: [(&str, ContactArrival); 4] = [
    ("Inbox", ContactArrival::Inbox),
    ("Digest", ContactArrival::Digest),
    ("Filtered out", ContactArrival::Filtered),
    ("Blocked", ContactArrival::Blocked),
];

/// Stops at the ends rather than wrapping: a segmented control is a line.
pub fn step_arrival(from: Option<ContactArrival>, by: i32) -> ContactArrival {
    let at = ARRIVALS
        .iter()
        .position(|(_, arrival)| Some(*arrival) == from)
        .unwrap_or(0) as i32;
    ARRIVALS[(at + by).clamp(0, ARRIVALS.len() as i32 - 1) as usize].1
}

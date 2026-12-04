//! The message window's thread bar and the words around it, drawn identically by both frontends
//! (spec 013).
use postio_core::{CommandId, Keymap};
use postio_model::MessageId;
use postio_model::thread_view::{Line, ThreadMember, ThreadView};

use crate::{focus_row, hints, row};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chip {
    Message {
        index: u32,
        initials: String,
        label: String,
        current: bool,
        unread: bool,
        matched: bool,
    },
    More {
        count: u32,
        from: u32,
        to: u32,
    },
}

pub fn chips(
    members: &[ThreadMember],
    current: usize,
    matches: &[MessageId],
    room: u32,
    now: jiff::ZonedDateTime,
) -> Vec<Chip> {
    let count = members.len();
    let chip = |index: usize| {
        let member = &members[index];
        let who = match (&member.from, member.own) {
            (_, true) => "You",
            (Some(from), false) => focus_row::first_name(from),
            (None, false) => "?",
        };
        Chip::Message {
            index: index as u32,
            initials: row::initials(member.from.as_ref()),
            label: format!("{who} \u{b7} {}", row::timestamp(member.at, now.clone())),
            current: index == current,
            unread: !member.seen,
            matched: matches.contains(&member.id),
        }
    };
    if count as u32 <= room {
        return (0..count).map(chip).collect();
    }
    // Always kept: the first, the one on screen and every unread; then the latest that fit, newest
    // first.
    let mut kept = vec![false; count];
    kept[0] = true;
    if let Some(at) = kept.get_mut(current) {
        *at = true;
    }
    for (index, member) in members.iter().enumerate() {
        if !member.seen {
            kept[index] = true;
        }
    }
    for index in (0..count).rev() {
        if kept[index] {
            continue;
        }
        kept[index] = true;
        if cost(&kept) > room {
            kept[index] = false;
            break;
        }
    }
    let mut bar = Vec::new();
    let mut index = 0;
    while index < count {
        if kept[index] {
            bar.push(chip(index));
            index += 1;
            continue;
        }
        let from = index;
        while index < count && !kept[index] {
            index += 1;
        }
        if index - from == 1 {
            bar.push(chip(from));
        } else {
            bar.push(Chip::More {
                count: (index - from) as u32,
                from: from as u32,
                to: (index - 1) as u32,
            });
        }
    }
    bar
}

fn cost(kept: &[bool]) -> u32 {
    let mut chips = 0;
    let mut gap = false;
    for &keep in kept {
        if keep {
            chips += 1;
            gap = false;
        } else if !gap {
            chips += 1;
            gap = true;
        }
    }
    chips
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadBarView {
    pub title: String,
    pub count_line: String,
    /// A thread of one message has none: draw no bar.
    pub chips: Vec<Chip>,
    pub menu_label: String,
}

impl ThreadBarView {
    pub fn empty() -> Self {
        ThreadBarView {
            title: String::new(),
            count_line: String::new(),
            chips: Vec::new(),
            menu_label: String::new(),
        }
    }
}

pub fn bar(
    view: &ThreadView,
    current: usize,
    matches: &[MessageId],
    room: u32,
    now: jiff::ZonedDateTime,
) -> ThreadBarView {
    let many = view.members.len() > 1;
    ThreadBarView {
        title: "Thread".to_owned(),
        count_line: count_line(view),
        chips: if many {
            chips(&view.members, current, matches, room, now.clone())
        } else {
            Vec::new()
        },
        menu_label: "Thread".to_owned(),
    }
}

pub fn place(index: usize, count: usize) -> String {
    format!("Message {} of {count}", index + 1)
}

pub fn kicker(index: usize, count: usize, keymap: &Keymap) -> String {
    let mut said = place(index, count);
    for (command, word, there) in [
        (CommandId::NextInConversation, "newer", index + 1 < count),
        (CommandId::PrevInConversation, "older", index > 0),
    ] {
        if !there {
            continue;
        }
        if let Some(key) = hints::key(keymap, command) {
            said.push_str(&format!(" \u{b7} {key} {word}"));
        }
    }
    said
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerView {
    pub text: String,
    pub action: String,
    pub key: Option<String>,
}

pub fn gone_notice(newer: bool) -> &'static str {
    if newer {
        "That message is gone. Showing the next newer one."
    } else {
        "That message is gone. Showing the next older one."
    }
}

pub fn older_banner(keymap: &Keymap) -> BannerView {
    BannerView {
        text: "This is an older message. Reply and forward act on it; archive, delete, \
               snooze, label and move act on the whole thread."
            .to_owned(),
        action: "Latest".to_owned(),
        key: hints::key(keymap, CommandId::LatestInConversation),
    }
}

pub fn no_more_matches(forward: bool) -> &'static str {
    if forward {
        "That is the last match in this thread"
    } else {
        "That is the first match in this thread"
    }
}

pub fn new_reply_banner(member: &ThreadMember, keymap: &Keymap) -> BannerView {
    let who = crate::author::Author::of(member);
    let who = who.subject();
    let line = match &member.line {
        Line::Own(text) | Line::Preview(text) => text.trim(),
        Line::Quoted => "",
    };
    let quoted = if line.is_empty() {
        String::new()
    } else {
        format!(": \u{201c}{line}\u{201d}")
    };
    BannerView {
        text: format!("{who} replied just now{quoted}. You stay on this message until you move."),
        action: "Read it".to_owned(),
        key: hints::key(keymap, CommandId::LatestInConversation),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchBannerView {
    pub text: String,
    pub next: String,
    pub next_key: Option<String>,
    pub back: String,
    pub back_key: Option<String>,
}

pub fn match_banner(query: &str, at: usize, numbers: &[u32], keymap: &Keymap) -> MatchBannerView {
    let listed: Vec<String> = numbers.iter().map(u32::to_string).collect();
    let (last, rest) = listed
        .split_last()
        .map_or(("", &[][..]), |(l, r)| (l.as_str(), r));
    let where_ = match rest {
        [] => format!("message {last}"),
        _ => format!("messages {} and {last}", rest.join(", ")),
    };
    MatchBannerView {
        text: format!(
            "\u{2018}{query}\u{2019} \u{b7} match {} of {} in this thread ({where_})",
            at + 1,
            numbers.len()
        ),
        next: "Next".to_owned(),
        next_key: hints::key(keymap, CommandId::FindNext),
        back: "Back to results".to_owned(),
        back_key: hints::key(keymap, CommandId::Back),
    }
}

pub fn reply_to_row(view: &ThreadView, index: usize) -> Option<String> {
    let answered = view
        .members
        .get(view.members.get(index)?.answers? as usize)?;
    let who = if answered.own {
        "You"
    } else {
        answered
            .from
            .as_ref()
            .map_or("Unknown sender", |f| f.display())
    };
    let day = answered
        .at
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%a %-d %b");
    let number = view
        .members
        .iter()
        .position(|member| member.id == answered.id)?
        + 1;
    Some(format!("{who}, {day} (message {number})"))
}

pub fn count_line(view: &ThreadView) -> String {
    let unread = view.members.iter().filter(|member| !member.seen).count();
    match focus_row::new_badge(unread as u32) {
        Some(new) => format!("{} \u{b7} {new}", view.members.len()),
        None => view.members.len().to_string(),
    }
}

//! The thread menu and the outline (spec 013 US5), composed from the live keymap so both frontends
//! show the person's keys.
use postio_core::{CommandId, Keymap};
use postio_model::MessageId;
use postio_model::thread_view::ThreadView;

use crate::hints;
use crate::thread_list::ChildRowView;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineRow {
    pub index: usize,
    pub number: u32,
    pub message: MessageId,
    pub initials: String,
    pub name: String,
    pub bold: bool,
    pub line: String,
    pub date: String,
    pub unread: bool,
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutlineView {
    pub rows: Vec<OutlineRow>,
    pub people: Vec<(String, u32)>,
    pub filter: String,
    pub person: Option<String>,
    pub cursor: usize,
    pub first_unread_key: Option<String>,
}

pub fn rows_of(
    view: &ThreadView,
    current: usize,
    me: &[postio_model::EmailAddress],
    keymap: &Keymap,
    now: jiff::ZonedDateTime,
) -> Vec<OutlineRow> {
    (0..view.members.len())
        .filter_map(|index| {
            let child = ChildRowView::member(view, index, me, keymap, now.clone())?;
            Some(OutlineRow {
                index,
                number: index as u32 + 1,
                message: view.members[index].id,
                initials: child.initials,
                name: child.sender,
                bold: child.bold,
                line: child.line,
                date: child.time,
                unread: child.bold,
                current: index == current,
            })
        })
        .collect()
}

pub fn filter_rows(rows: &[OutlineRow], text: &str, person: Option<&str>) -> Vec<OutlineRow> {
    let needle = postio_model::fold::fold(text.trim());
    rows.iter()
        .filter(|row| person.is_none_or(|person| row.name == person))
        .filter(|row| {
            needle.is_empty()
                || postio_model::fold::fold(&row.name).contains(&needle)
                || postio_model::fold::fold(&row.line).contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn people(rows: &[OutlineRow]) -> Vec<(String, u32)> {
    let mut people: Vec<(String, u32)> = Vec::new();
    for row in rows {
        match people.iter_mut().find(|(name, _)| *name == row.name) {
            Some((_, count)) => *count += 1,
            None => people.push((row.name.clone(), 1)),
        }
    }
    people
}

pub fn first_unread(rows: &[OutlineRow]) -> Option<usize> {
    rows.iter().position(|row| row.unread)
}

pub fn outline(
    all: &[OutlineRow],
    filter: &str,
    person: Option<&str>,
    cursor: usize,
    filtering: bool,
    keymap: &Keymap,
) -> OutlineView {
    let rows = filter_rows(all, filter, person);
    OutlineView {
        cursor: cursor.min(rows.len().saturating_sub(1)),
        rows,
        people: people(all),
        filter: filter.to_owned(),
        person: person.map(str::to_owned),
        first_unread_key: (!filtering)
            .then(|| hints::key(keymap, CommandId::OutlineFirstUnread))
            .flatten(),
    }
}

pub fn muted_badge(count: u32) -> String {
    match count {
        0 => "muted".to_owned(),
        count => format!("muted \u{b7} {count}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub command: CommandId,
    pub title: String,
    pub keycap: Option<String>,
    pub note: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuGroup {
    pub title: String,
    pub entries: Vec<MenuEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ThreadMenuView {
    pub groups: Vec<MenuGroup>,
}

pub fn menu(keymap: &Keymap, muted: bool, can_split: bool) -> ThreadMenuView {
    let entry = |command, title: &str, note: Option<&str>| MenuEntry {
        command,
        title: title.to_owned(),
        keycap: hints::key(keymap, command),
        note: note.map(str::to_owned),
        enabled: true,
    };
    let mut forward = entry(
        CommandId::Forward,
        "Forward the whole thread",
        Some("As one message, or as attachments"),
    );
    forward.keycap = match (
        hints::key(keymap, CommandId::Forward),
        hints::key(keymap, CommandId::ForwardWhat2),
    ) {
        (Some(f), Some(two)) => Some(format!("{f}, {two}")),
        (one, other) => one.or(other),
    };
    let mut mute = entry(
        CommandId::MuteThread,
        "Mute thread",
        Some("New replies skip the inbox; still searchable"),
    );
    if muted {
        mute.title = "Unmute thread".to_owned();
        mute.note = Some("New replies reach the inbox again".to_owned());
    }
    let mut split = entry(
        CommandId::SplitThread,
        "Split into its own thread",
        Some("When an unrelated mail was grouped here"),
    );
    if !can_split {
        split.enabled = false;
        split.note = Some("The first message starts the thread; nothing to split".to_owned());
    }
    ThreadMenuView {
        groups: vec![
            MenuGroup {
                title: "Whole thread".to_owned(),
                entries: vec![
                    entry(
                        CommandId::ThreadOutline,
                        "Outline and filter",
                        Some("Every message, who wrote it, what's unread"),
                    ),
                    forward,
                    entry(
                        CommandId::ReplyToLatest,
                        "Reply to the latest message",
                        None,
                    ),
                    mute,
                    entry(
                        CommandId::Print,
                        "Print the thread",
                        Some("The whole thread, as it reads"),
                    ),
                ],
            },
            MenuGroup {
                title: "This message only".to_owned(),
                entries: vec![
                    split,
                    entry(CommandId::MoveThisMessage, "Move just this message", None),
                    entry(
                        CommandId::DeleteThisMessage,
                        "Delete just this message",
                        None,
                    ),
                    entry(
                        CommandId::SwitchTreatment,
                        "Always show its HTML as sent",
                        None,
                    ),
                ],
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postio_model::thread_view::{Line, ThreadMember};
    use postio_model::{EmailAddress, ThreadId};

    fn now() -> jiff::ZonedDateTime {
        jiff::civil::datetime(2026, 9, 21, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .unwrap()
    }

    fn member(id: i64, name: &str, line: &str, seen: bool) -> ThreadMember {
        ThreadMember {
            id: MessageId::new(id),
            from: Some(EmailAddress::new(
                Some(name),
                format!("{}@example.com", name.to_lowercase().replace(' ', ".")),
            )),
            own: false,
            at: jiff::civil::datetime(2026, 9, 21, 9, 14, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
            seen,
            has_attachments: false,
            line: Line::Own(line.into()),
            answers: None,
            marker: false,
        }
    }

    fn harbor() -> ThreadView {
        ThreadView {
            thread: ThreadId::new(1),
            subject: Some("Harbor".into()),
            members: vec![
                member(1, "Ana Ruiz", "Plan for the export", true),
                member(2, "Ben Adeyemi", "Rate limit headers look right", true),
                member(3, "Ana Ruiz", "Thanks, merging", false),
                member(4, "Ben Adeyemi", "One more thing on José's draft", false),
            ],
            draft: None,
            muted: None,
            labels: Vec::new(),
        }
    }

    fn rows() -> Vec<OutlineRow> {
        rows_of(&harbor(), 1, &[], Keymap::defaults(), now())
    }

    #[test]
    fn a_row_says_number_initials_name_line_date_and_unread() {
        let rows = rows();
        assert_eq!(rows.len(), 4);
        let third = &rows[2];
        assert_eq!(third.number, 3);
        assert_eq!(third.initials, "AR");
        assert_eq!(third.name, "Ana Ruiz");
        assert!(third.bold && third.unread);
        assert_eq!(third.line, "Thanks, merging");
        assert!(!rows[0].bold && !rows[0].unread);
        assert!(rows[1].current && !rows[0].current);
    }

    #[test]
    fn the_filter_matches_name_and_line_ignoring_case_and_accents() {
        let rows = rows();
        let ben = filter_rows(&rows, "BEN", None);
        assert_eq!(ben.iter().map(|r| r.number).collect::<Vec<_>>(), [2, 4]);
        let line = filter_rows(&rows, "rate limit", None);
        assert_eq!(line.iter().map(|r| r.number).collect::<Vec<_>>(), [2]);
        let accent = filter_rows(&rows, "jose", None);
        assert_eq!(accent.iter().map(|r| r.number).collect::<Vec<_>>(), [4]);
        assert_eq!(filter_rows(&rows, "", None).len(), 4);
    }

    #[test]
    fn a_person_chip_narrows_to_that_person_and_combines_with_the_text() {
        let rows = rows();
        let ana = filter_rows(&rows, "", Some("Ana Ruiz"));
        assert_eq!(ana.iter().map(|r| r.number).collect::<Vec<_>>(), [1, 3]);
        let both = filter_rows(&rows, "merging", Some("Ana Ruiz"));
        assert_eq!(both.iter().map(|r| r.number).collect::<Vec<_>>(), [3]);
        assert!(filter_rows(&rows, "merging", Some("Ben Adeyemi")).is_empty());
    }

    #[test]
    fn the_chips_count_each_person_over_the_whole_thread() {
        assert_eq!(
            people(&rows()),
            [("Ana Ruiz".to_owned(), 2), ("Ben Adeyemi".to_owned(), 2)]
        );
    }

    #[test]
    fn u_goes_to_the_first_unread_among_the_rows_shown() {
        let rows = rows();
        assert_eq!(first_unread(&rows), Some(2));
        let ben = filter_rows(&rows, "", Some("Ben Adeyemi"));
        assert_eq!(first_unread(&ben), Some(1), "its place among those shown");
        assert_eq!(first_unread(&filter_rows(&rows, "plan", None)), None);
    }

    #[test]
    fn the_view_keeps_every_chip_while_the_rows_narrow() {
        let view = outline(&rows(), "plan", None, 0, false, Keymap::defaults());
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.people.len(), 2, "chips count the whole thread");
        assert_eq!(view.filter, "plan");
        assert_eq!(view.first_unread_key.as_deref(), Some("u"));
        let typing = outline(&rows(), "plan", None, 0, true, Keymap::defaults());
        assert_eq!(typing.first_unread_key, None, "u types in the field");
    }

    #[test]
    fn the_menu_has_two_groups_with_the_keymaps_keys() {
        let keymap = Keymap::defaults();
        let delete_this = keymap
            .binding(CommandId::DeleteThisMessage)
            .map(str::to_owned);
        let print = keymap.binding(CommandId::Print).map(str::to_owned);
        let menu = menu(keymap, false, true);
        let groups: Vec<_> = menu.groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(groups, ["Whole thread", "This message only"]);
        let titles = |at: usize| {
            menu.groups[at]
                .entries
                .iter()
                .map(|e| (e.title.as_str(), e.keycap.as_deref()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            titles(0),
            [
                ("Outline and filter", Some("alt+t")),
                ("Forward the whole thread", Some("f, 2")),
                ("Reply to the latest message", Some("alt+e")),
                ("Mute thread", Some("m")),
                ("Print the thread", print.as_deref()),
            ]
        );
        assert_eq!(
            titles(1),
            [
                ("Split into its own thread", Some("alt+shift+s")),
                ("Move just this message", Some("alt+v")),
                ("Delete just this message", delete_this.as_deref()),
                ("Always show its HTML as sent", Some("O")),
            ]
        );
    }

    #[test]
    fn a_muted_thread_offers_unmute_and_a_first_message_cannot_split() {
        let menu = menu(Keymap::defaults(), true, false);
        let mute = &menu.groups[0].entries[3];
        assert_eq!(mute.title, "Unmute thread");
        let split = &menu.groups[1].entries[0];
        assert!(!split.enabled);
        assert!(split.note.is_some(), "it says why");
        assert!(menu.groups[1].entries[1].enabled);
    }

    #[test]
    fn a_rebound_key_shows_in_the_menu() {
        let mut overrides = postio_config::KeyBindings::default();
        overrides.set(CommandId::MuteThread.as_str().to_owned(), "ctrl+m");
        let keymap = Keymap::resolve(&overrides);
        let menu = menu(&keymap, false, true);
        assert_eq!(menu.groups[0].entries[3].keycap.as_deref(), Some("ctrl+m"));
    }

    #[test]
    fn a_muted_row_reads_muted_and_the_count() {
        assert_eq!(muted_badge(1), "muted \u{b7} 1");
        assert_eq!(muted_badge(0), "muted");
    }
}

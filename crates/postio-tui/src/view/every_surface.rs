//! Every surface under `NO_COLOR` and under the mouse: marks survive without colour, each
//! control's click does what its key does, and `[tui] mouse = false` silences the pointer.

use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

use crate::app::{App, Effect};
use crossterm::event::{KeyModifiers, MouseButton, MouseEventKind};

use crate::test_support::{
    buffer, click_at, hits_of, mouse_on, press_keys, sample, screen, wheel_at,
};
use crate::view::hit::Target;

enum Mark {
    Has(&'static str),
    Styled(&'static str, Modifier),
    StyledAt(&'static str, usize, Modifier),
    Plain(&'static str, Modifier),
}

#[derive(Clone)]
struct Control {
    label: &'static str,
    nth: usize,
    prep: &'static str,
    keys: &'static str,
}

const fn ctl(label: &'static str, keys: &'static str) -> Control {
    Control {
        label,
        nth: 0,
        prep: "",
        keys,
    }
}

impl Control {
    const fn nth(mut self, nth: usize) -> Control {
        self.nth = nth;
        self
    }

    const fn after(mut self, prep: &'static str) -> Control {
        self.prep = prep;
        self
    }
}

struct Case {
    surface: &'static str,
    state: &'static str,
    size: (u16, u16),
    then: &'static str,
    marks: Vec<Mark>,
    controls: Vec<Control>,
    wheel: Option<&'static str>,
    holds: bool,
    modal: bool,
}

const fn case(surface: &'static str, state: &'static str, size: (u16, u16)) -> Case {
    Case {
        surface,
        state,
        size,
        then: "",
        marks: Vec::new(),
        controls: Vec::new(),
        wheel: None,
        holds: true,
        modal: true,
    }
}

const BOLD: Modifier = Modifier::BOLD;
const REVERSED: Modifier = Modifier::REVERSED;

fn chrome() -> Vec<Control> {
    vec![
        ctl("Compose c", "c"),
        ctl("⌕ Search", "/"),
        ctl("ctrl+k", "<C-k>"),
        ctl("? keys", "?"),
        ctl("Inbox ▾", "gl"),
        ctl("⚑ Has action", "!"),
        ctl("186 filtered today", "gf"),
        ctl("4 digest rules", "gr"),
    ]
}

fn cases() -> Vec<Case> {
    use Mark::{Has, Plain, Styled, StyledAt};
    const ITALIC: Modifier = Modifier::ITALIC;
    vec![
        Case {
            marks: vec![
                Has("▌"),
                Has("●"),
                Has("≡"),
                Has("⎘"),
                Has("⚑"),
                Styled("Grace Oyelaran", BOLD),
                Plain("Tomás Reyes", BOLD),
                Styled("Invite", BOLD),
                Styled("Can you approve", ITALIC),
            ],
            controls: [
                chrome(),
                vec![
                    ctl("Accept y", "y"),
                    ctl("Decline Y", "Y"),
                    ctl("Reply r", "r").after("jj"),
                    ctl("Tomás Reyes", "jjj"),
                ],
            ]
            .concat(),
            holds: false,
            ..case("inbox", "list", (120, 36))
        },
        Case {
            marks: vec![Has("▌↺"), Has("No reply"), Styled("No reply", BOLD)],
            holds: false,
            ..case("fired reminder", "reminder", (120, 36))
        },
        Case {
            wheel: Some("Grace Oyelaran"),
            holds: false,
            ..case("inbox, scrolling", "reminder", (120, 12))
        },
        Case {
            marks: vec![
                Has("⚑"),
                Styled("⚑ Has action", REVERSED),
                Has("Showing 7 of 312"),
            ],
            controls: vec![ctl("⚑ Has action", "!"), ctl("! again to show all", "!")],
            holds: false,
            ..case("has-action toggle", "has-action", (120, 36))
        },
        Case {
            then: "jj",
            marks: vec![
                Has("✓"),
                Has("▌"),
                Styled("Tomás Reyes", REVERSED),
                Plain("Marco Ruiz", REVERSED),
                Has("2 selected"),
            ],
            controls: vec![
                ctl("Archive e", "e"),
                ctl("Snooze b", "b"),
                ctl("Mark read I", "I"),
                ctl("Digest these… d", "d"),
                ctl("Label l", "l"),
                ctl("Move v", "v"),
                ctl("Delete #", "#"),
                ctl("x toggle", "x"),
                ctl("J K extend", "J"),
                ctl("K extend", "K"),
                ctl("Esc clear", "<Esc>"),
            ],
            holds: false,
            ..case("bulk bar", "selected", (160, 36))
        },
        Case {
            marks: vec![Has("✓ Archived 1 message"), Has("Undo z")],
            controls: vec![ctl("Undo z", "z")],
            holds: false,
            ..case("toast", "toast", (120, 36))
        },
        Case {
            marks: vec![Has("✕ The server refused")],
            holds: false,
            ..case("error toast", "error", (120, 36))
        },
        Case {
            marks: vec![Has("○ Offline"), Styled("You're offline", BOLD)],
            controls: vec![ctl("Retry now F5", "<F5>")],
            holds: false,
            ..case("offline banner", "offline", (120, 36))
        },
        Case {
            marks: vec![
                Has("Syncing"),
                Has("━"),
                Has("─"),
                Styled("First sync", BOLD),
            ],
            holds: false,
            ..case("first sync banner", "first-sync", (120, 36))
        },
        Case {
            marks: vec![Has("✕ Can't sign in"), Styled("Can't sign in", BOLD)],
            controls: vec![ctl("Update password…", "")],
            holds: false,
            ..case("sign-in banner", "sign-in", (120, 36))
        },
        Case {
            marks: vec![Styled("Inbox is empty", BOLD)],
            controls: vec![
                ctl("Filtered g f", "gf"),
                ctl("Archive g a", "ga"),
                ctl("Compose c", "c").nth(1),
            ],
            holds: false,
            ..case("empty inbox", "empty", (120, 36))
        },
        Case {
            marks: vec![
                Has("╭"),
                Styled("Invitation: Harbor design review", BOLD),
                Has("●Harbor"),
                Has("▸ 2 quoted lines"),
                Styled("Invite", BOLD),
                Styled("Dismiss -", REVERSED),
                Styled("Accept y", REVERSED),
            ],
            controls: vec![
                ctl("↑ k", "k").after("G"),
                ctl("↓ j", "j"),
                ctl("Esc ✕", "<Esc>"),
                ctl("Reply r", "r"),
                ctl("Reply all a", "a"),
                ctl("Forward f", "f"),
                ctl("Archive e", "e"),
                ctl("Snooze b", "b"),
                ctl("Remind h", "h"),
                ctl("More .", "."),
                ctl("+ Label l", "l"),
                ctl("Accept y", "y"),
                ctl("Decline Y", "Y").nth(1),
                ctl("Dismiss -", "-"),
            ],
            holds: false,
            ..case("open message frame", "open", (120, 36))
        },
        Case {
            marks: vec![
                Has("⌕ gate"),
                Has("1 of 2"),
                StyledAt("gate", 0, REVERSED),
                StyledAt("gate", 0, Modifier::UNDERLINED),
                StyledAt("gate", 1, REVERSED),
            ],
            controls: vec![
                ctl("ctrl+g next", "<C-g>"),
                ctl("shift+F3 previous", "<S-F3>"),
                ctl("Esc close", "<Esc>"),
            ],
            holds: false,
            ..case("find in the open message", "find", (120, 36))
        },
        Case {
            then: ".",
            marks: vec![Has("▌Label"), Has("╭ More")],
            controls: vec![ctl("Move", "v"), ctl("Delete", "#")],
            holds: false,
            ..case("the More menu", "open", (120, 36))
        },
        Case {
            then: ".",
            marks: vec![Has("▌Label"), Has("╭ More")],
            controls: vec![ctl("Move", "v")],
            holds: false,
            modal: false,
            ..case("the More menu beside the list", "pane", (140, 36))
        },
        Case {
            wheel: Some("Hi Tove"),
            holds: false,
            ..case("open message frame, scrolling", "open", (120, 22))
        },
        Case {
            marks: vec![
                Has("▌"),
                Has("│"),
                Styled("Invite", BOLD),
                Styled("Dismiss -", REVERSED),
            ],
            controls: vec![
                ctl("↑ k", "k").after("G"),
                ctl("↓ j", "j"),
                ctl("Esc ✕", "<Esc>"),
                ctl("Reply r", "r"),
                ctl("Reply all a", "a"),
                ctl("Forward f", "f"),
                ctl("Archive e", "e"),
                ctl("Snooze b", "b"),
                ctl("Remind h", "h"),
                ctl("More .", "."),
                ctl("+ Label l", "l"),
                ctl("Accept y", "y").nth(1),
                ctl("Decline Y", "Y").nth(1),
                ctl("Dismiss -", "-"),
            ],
            holds: false,
            modal: false,
            ..case("reading pane", "pane", (140, 36))
        },
        Case {
            then: "<Esc>",
            marks: vec![
                Has("To-do"),
                Styled("To-do", BOLD),
                Styled("Please send", ITALIC),
            ],
            controls: vec![ctl("Task T", "T"), ctl("Snooze b", "b")],
            holds: false,
            ..case("a to-do's row", "capture", (120, 36))
        },
        Case {
            then: "<Tab><Tab>line 1<Enter>line 2<Enter>line 3<Enter>line 4<Enter>line 5<Enter>line 6<Enter>line 7<Enter>line 8<Enter>line 9<Enter>line 10<Enter>line 11<Enter>line 12<Enter>line 13<Enter>line 14<Enter>line 15<Enter>line 16<Enter>line 17<Enter>line 18<Enter>line 19<Enter>line 20<Enter>line 21<Enter>line 22<Enter>line 23<Enter>line 24<Enter>line 25<Enter>line 26<Enter>line 27<Enter>line 28<Enter>line 29<Enter>line 30<Enter>line 31<Enter>line 32<Enter>line 33<Enter>line 34<Enter>line 35<Enter>line 36<Enter>line 37<Enter>line 38<Enter>line 39<Enter>line 40<Enter>",
            wheel: Some("line 2"),
            holds: false,
            ..case("composer frame, scrolling", "compose", (120, 24))
        },
        Case {
            marks: vec![Has("╭")],
            controls: vec![
                ctl("Detach", ""),
                ctl("Esc ✕", "<Esc>"),
                ctl("Send alt+s", "<A-s>"),
                ctl("Send later alt+S", "<A-S>"),
                ctl("Attach alt+a", "<A-a>"),
                ctl("Remind ctrl+h", "<C-h>"),
            ],
            holds: false,
            ..case("composer frame", "compose", (120, 36))
        },
        Case {
            marks: vec![Has("╭"), Has("▌")],
            controls: vec![ctl("Esc", "<Esc>")],
            ..case("command bar", "bar", (120, 36))
        },
        Case {
            marks: vec![Has("▌"), Has("g r")],
            controls: vec![
                ctl("Waiting on reply alt+1", "<A-1>"),
                ctl("↵ run", "<Enter>"),
                ctl("> commands only", "<C-k>"),
                ctl("ctrl+s saves", "<C-s>"),
            ],
            wheel: Some("Archive"),
            ..case("command bar commands", "bar-commands", (120, 36))
        },
        Case {
            marks: vec![Has("▌"), Has("●"), Has("g i")],
            wheel: Some("Drafts"),
            ..case("folders box", "folders", (120, 36))
        },
        Case {
            wheel: Some("Tomorrow morning"),
            ..case("snooze picker, scrolling", "snooze", (120, 36))
        },
        Case {
            marks: vec![Has("▌"), Has("╭")],
            controls: vec![ctl("Tomorrow morning", "2"), ctl("tab", "<Tab>")],
            ..case("snooze picker", "snooze", (120, 36))
        },
        Case {
            marks: vec![Has("▌"), Has("╭")],
            controls: vec![ctl("In 2 working days", "2"), ctl("tab", "<Tab>")],
            ..case("remind picker", "remind", (120, 36))
        },
        Case {
            marks: vec![Has("▌"), Has("✓ applied"), Has("●")],
            ..case("label picker", "label", (120, 36))
        },
        Case {
            marks: vec![Has("▌"), Has("╭")],
            ..case("move picker", "move", (120, 36))
        },
        Case {
            marks: vec![Has("╭"), Has("✕")],
            controls: vec![ctl("✕", "?")],
            wheel: Some("Next message"),
            holds: false,
            ..case("key map", "keys", (120, 36))
        },
        Case {
            marks: vec![
                Has("▌"),
                Has("1 All"),
                Styled("1 All", Modifier::UNDERLINED),
            ],
            controls: vec![
                ctl("‹ Inbox g i", "gi"),
                ctl("Sweep the inbox… F", "F"),
                ctl("R restore + never filter sender", "R"),
                ctl("g i inbox", "gi"),
                ctl("2 Spam 12", "2"),
                ctl("3 Promotions 41", "3"),
                ctl("4 Notifications 88", "4"),
                ctl("5 Receipts 19", "5"),
                ctl("6 Shipping 14", "6"),
                ctl("7 Social 12", "7"),
                ctl("Promo Weekly", "j"),
                ctl("↵ open", "<Enter>"),
            ],
            holds: false,
            ..case("Filtered", "filtered", (120, 36))
        },
        Case {
            then: "<Enter>",
            marks: vec![Has("╭"), Styled("Filtered 12", BOLD)],
            controls: vec![
                ctl("↓ j", "j"),
                ctl("Esc ✕", "<Esc>"),
                ctl("Archive e", "e"),
                ctl("Reply r", "r"),
            ],
            holds: false,
            ..case("a filtered message open for itself", "filtered", (120, 36))
        },
        Case {
            wheel: Some("Forge"),
            holds: false,
            ..case("Filtered, scrolling", "filtered", (120, 12))
        },
        Case {
            marks: vec![
                Has("╭"),
                Has("Cancel Esc"),
                Styled("Move 7 to Filtered", BOLD),
            ],
            controls: vec![
                ctl("[ Cancel Esc ]", "<Esc>"),
                ctl("[ Move 7 to Filtered ↵ ]", "<Enter>"),
            ],
            ..case("sweep question", "sweep", (120, 36))
        },
        Case {
            marks: vec![Has("≡"), Has("[1]"), Styled("[1]", REVERSED)],
            controls: vec![
                ctl("Archive all 14 e", "e"),
                ctl("3 messages  tab", "<Tab>"),
                ctl("Edit rule and cadence d", "d"),
                ctl("The 8:10 train moves", "]"),
                ctl("↵ open the full email", "<Enter>"),
                ctl("] [ next / previous reference", "]"),
                ctl("↵ open", "<Enter>").nth(1),
                ctl("tab summary / messages", "<Tab>"),
                ctl("D stop digesting the sender", "D"),
                ctl("Esc ✕", "<Esc>"),
            ],
            holds: false,
            ..case("digest summary", "digest", (120, 36))
        },
        Case {
            wheel: Some("dredging"),
            holds: false,
            ..case("digest summary, scrolling", "digest", (120, 16))
        },
        Case {
            marks: vec![Has("▌")],
            controls: vec![
                ctl("Archive all 14 e", "e"),
                ctl("Summary", "<Tab>"),
                ctl("Rail Notes", "j"),
                ctl("↵ open", "<Enter>").nth(0),
                ctl("tab summary / messages", "<Tab>"),
                ctl("D stop digesting the sender", "D"),
                ctl("M unsubscribe", "M"),
            ],
            holds: false,
            ..case("digest list", "digest-list", (120, 36))
        },
        Case {
            marks: vec![Has("‹ Summary")],
            controls: vec![
                ctl("‹ Summary Esc", "<Esc>"),
                ctl("j k next / previous source", "j"),
                ctl("D stop digesting the sender", "D"),
                ctl("M unsubscribe", "M"),
            ],
            holds: false,
            ..case("digest email", "digest-email", (120, 36))
        },
        Case {
            marks: vec![Has("▌")],
            controls: vec![
                ctl("‹ Inbox g i", "gi"),
                ctl("↵ edit", "<Enter>"),
                ctl("# remove and release", "#"),
                ctl("Esc inbox", "<Esc>"),
                ctl("Receipts", "j"),
            ],
            holds: false,
            ..case("digest rules", "rules", (120, 36))
        },
        Case {
            marks: vec![
                Has("╭"),
                Has("Cancel Esc"),
                Styled("Save", BOLD),
                Styled("Weekly ▾", REVERSED),
            ],
            controls: vec![ctl("[ Cancel Esc ]", "<Esc>"), ctl("[ Save ↵ ]", "<Enter>")],
            ..case("rule dialog", "rule", (120, 36))
        },
        Case {
            marks: vec![
                Has("╭"),
                StyledAt("Task T", 1, REVERSED),
                Styled("Add task", BOLD),
            ],
            controls: vec![
                ctl("Note N", "N").after("<Tab>"),
                ctl(" Today ", "<Left>").nth(1).after("<Tab>"),
                ctl(" Fri ", "<Left>").nth(1).after("<Tab><Right>"),
                ctl("use the subject instead alt+s", "<A-s>"),
                ctl("Change ctrl+p", "<C-p>"),
                ctl("[ Add task alt+↵ ]", "<A-Enter>"),
                ctl("[ Cancel Esc ]", "<Esc>"),
            ],
            ..case("capture", "capture", (120, 36))
        },
    ]
}

fn row_text(buffer: &Buffer, y: u16) -> Vec<String> {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol().to_owned())
        .collect()
}

fn find(buffer: &Buffer, text: &str, nth: usize) -> Option<(u16, u16)> {
    let wanted: Vec<String> = text.chars().map(String::from).collect();
    let mut seen = 0;
    for y in 0..buffer.area.height {
        let cells = row_text(buffer, y);
        for x in 0..cells.len().saturating_sub(wanted.len() - 1) {
            if cells[x..x + wanted.len()] == wanted[..] {
                if seen == nth {
                    return Some((x as u16, y));
                }
                seen += 1;
            }
        }
    }
    None
}

fn modifiers_of(buffer: &Buffer, text: &str) -> Vec<Modifier> {
    let (x, y) = find(buffer, text, 0).expect("drawn");
    (0..text.chars().count() as u16)
        .map(|at| buffer[(x + at, y)].modifier)
        .collect()
}

fn app_of(case: &Case) -> App {
    let (mut app, _) = sample::state(case.state, case.size.0, case.size.1);
    press_keys(&mut app, case.then);
    app
}

#[test]
fn every_surface_keeps_its_marks_without_colour() {
    let mut problems = Vec::new();
    for case in cases() {
        let app = app_of(&case);
        let drawn = buffer(case.size.0, case.size.1, &app);
        let text = screen(case.size.0, case.size.1, &app);
        for mark in &case.marks {
            let problem = match mark {
                Mark::Has(wanted) => {
                    (!text.contains(wanted)).then(|| format!("{wanted:?} is missing"))
                }
                Mark::StyledAt(wanted, nth, modifier) => match find(&drawn, wanted, *nth) {
                    None => Some(format!("{wanted:?} is not drawn")),
                    Some((x, y)) => (!(0..wanted.chars().count() as u16)
                        .all(|at| drawn[(x + at, y)].modifier.contains(*modifier)))
                    .then(|| format!("{wanted:?} is not {modifier:?}")),
                },
                Mark::Styled(wanted, modifier) | Mark::Plain(wanted, modifier) => {
                    let had = find(&drawn, wanted, 0).map(|_| modifiers_of(&drawn, wanted));
                    let styled = matches!(mark, Mark::Styled(..));
                    match had {
                        None => Some(format!("{wanted:?} is not drawn")),
                        Some(had) if had.iter().all(|had| had.contains(*modifier) == styled) => {
                            None
                        }
                        Some(_) => Some(format!(
                            "{wanted:?} is {}{modifier:?}",
                            if styled { "not " } else { "" }
                        )),
                    }
                }
            };
            problems.extend(problem.map(|problem| format!("{}: {problem}", case.surface)));
        }
    }
    assert!(
        problems.is_empty(),
        "under NO_COLOR:\n{}",
        problems.join("\n")
    );
}

#[derive(PartialEq)]
struct Outcome {
    sent: String,
    screen: String,
}

impl std::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "sent {}", self.sent)
    }
}

fn without_instants(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut at = 0;
    while at < bytes.len() {
        let is_instant = bytes.len() >= at + 20
            && bytes[at..at + 4].iter().all(u8::is_ascii_digit)
            && bytes[at + 4] == b'-'
            && bytes[at + 10] == b'T';
        if is_instant {
            let end = text[at..].find('Z').map_or(bytes.len(), |end| at + end + 1);
            out.push_str("<instant>");
            at = end;
        } else {
            let c = text[at..].chars().next().expect("a character");
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

fn without_sync_clock(text: &str) -> String {
    let mut out = text.to_owned();
    let needle = "Synced ";
    let mut start = 0;
    while let Some(pos) = out[start..].find(needle) {
        let clock = start + pos + needle.len();
        let bytes = out.as_bytes();
        if clock + 5 <= bytes.len()
            && bytes[clock].is_ascii_digit()
            && bytes[clock + 1].is_ascii_digit()
            && bytes[clock + 2] == b':'
            && bytes[clock + 3].is_ascii_digit()
            && bytes[clock + 4].is_ascii_digit()
        {
            out.replace_range(clock..clock + 5, "HH:MM");
            start = clock + 5;
        } else {
            start = clock;
        }
    }
    out
}

fn outcome(case: &Case, prep: &str, act: impl FnOnce(&mut App) -> Vec<Effect>) -> Outcome {
    let mut app = app_of(case);
    press_keys(&mut app, prep);
    let effects = act(&mut app);
    // A redraw is the loop drawing, which the screen says.
    let sent: Vec<&Effect> = effects
        .iter()
        .filter(|effect| **effect != Effect::Redraw)
        .collect();
    Outcome {
        sent: without_instants(&format!("{sent:?}")),
        screen: without_sync_clock(&screen(case.size.0, case.size.1, &app)),
    }
}

fn unchanged(case: &Case, prep: &str) -> Outcome {
    outcome(case, prep, |_| Vec::new())
}

// The whole sweep crossed the merge path's 10 s on CI; a quarter each keeps it there.
#[test]
fn every_control_takes_a_click_that_does_what_its_key_does_first_quarter() {
    click_sweep(0);
}

#[test]
fn every_control_takes_a_click_that_does_what_its_key_does_second_quarter() {
    click_sweep(1);
}

#[test]
fn every_control_takes_a_click_that_does_what_its_key_does_third_quarter() {
    click_sweep(2);
}

#[test]
fn every_control_takes_a_click_that_does_what_its_key_does_fourth_quarter() {
    click_sweep(3);
}

fn click_sweep(quarter: usize) {
    let mut problems = Vec::new();
    for case in cases().into_iter().skip(quarter).step_by(4) {
        for control in &case.controls {
            let mut app = app_of(&case);
            press_keys(&mut app, control.prep);
            let drawn = buffer(case.size.0, case.size.1, &app);
            let Some(at) = find(&drawn, control.label, control.nth) else {
                problems.push(format!(
                    "{}: {:?} is not drawn",
                    case.surface, control.label
                ));
                continue;
            };
            let clicked = outcome(&case, control.prep, |app| click_at(app, case.size, at));
            if control.keys.is_empty() {
                if clicked == unchanged(&case, control.prep) {
                    problems.push(format!(
                        "{}: {:?} does nothing",
                        case.surface, control.label
                    ));
                }
                continue;
            }
            let keyed = outcome(&case, control.prep, |app| press_keys(app, control.keys));
            if clicked.sent != keyed.sent {
                problems.push(format!(
                    "{}: a click on {:?} sends {} where {:?} sends {}",
                    case.surface, control.label, clicked.sent, control.keys, keyed.sent
                ));
            } else if clicked.screen != keyed.screen {
                let differing: Vec<String> = clicked
                    .screen
                    .lines()
                    .zip(keyed.screen.lines())
                    .filter(|(click, key)| click != key)
                    .map(|(click, key)| {
                        format!("  click: {}\n  key:   {}", click.trim_end(), key.trim_end())
                    })
                    .collect();
                problems.push(format!(
                    "{}: a click on {:?} draws other than {:?} does\n{}",
                    case.surface,
                    control.label,
                    control.keys,
                    differing.join("\n")
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn kind(target: Target) -> String {
    match target {
        Target::RowAction(_, id) => format!("RowAction {id}"),
        Target::Surface(part, _) => format!("Surface {part:?}"),
        Target::BarSaved(_) => "BarSaved".into(),
        other => format!("{other:?}"),
    }
}

#[test]
fn every_control_a_surface_draws_is_covered_by_a_case() {
    let at_of = |case: &Case, control: &Control| {
        let mut app = app_of(case);
        press_keys(&mut app, control.prep);
        let hits = hits_of(case.size.0, case.size.1, &app);
        let drawn = buffer(case.size.0, case.size.1, &app);
        find(&drawn, control.label, control.nth)
            .and_then(|(x, y)| hits.at(x, y))
            .map(|hit| kind(hit.target))
    };
    let all = cases();
    let covered: Vec<String> = all
        .iter()
        .flat_map(|case| {
            case.controls
                .iter()
                .filter_map(|control| at_of(case, control))
        })
        .collect();
    let mut missing = Vec::new();
    for case in &all {
        let app = app_of(case);
        let hits = hits_of(case.size.0, case.size.1, &app);
        let drawn = buffer(case.size.0, case.size.1, &app);
        for (area, target) in hits.regions() {
            if is_row_like(*target) || covered.contains(&kind(*target)) {
                continue;
            }
            // A region under a frame that holds the pointer is drawn, and
            // heard by nothing.
            let live = outcome(case, "", |app| click_at(app, case.size, (area.x, area.y)));
            if live == unchanged(case, "") {
                continue;
            }
            let text: String = (area.x..area.x + area.width.min(40))
                .map(|x| drawn[(x, area.y)].symbol().to_owned())
                .collect();
            missing.push(format!("{}: {} at {text:?}", case.surface, kind(*target)));
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "controls no case clicks:\n{}",
        missing.join("\n")
    );
}

fn is_row_like(target: Target) -> bool {
    use crate::surface::Part;
    matches!(
        target,
        Target::Row(_)
            | Target::Reader(_)
            | Target::ComposerBody
            | Target::ComposerField(_)
            | Target::BarRow(_)
            | Target::PlaceRow(_)
            | Target::PickRow(_)
            | Target::MenuRow(_)
            | Target::Overlay
            | Target::Surface(
                Part::FilteredRow
                    | Part::DigestRow
                    | Part::RuleRow
                    | Part::RuleField
                    | Part::CaptureText,
                _
            )
    )
}

#[test]
fn the_wheel_scrolls_what_scrolls() {
    let mut problems = Vec::new();
    for case in cases() {
        let Some(over) = case.wheel else { continue };
        let app = app_of(&case);
        let drawn = buffer(case.size.0, case.size.1, &app);
        let Some(at) = find(&drawn, over, 0) else {
            problems.push(format!("{}: {over:?} is not drawn", case.surface));
            continue;
        };
        let before = screen(case.size.0, case.size.1, &app);
        let mut heard = false;
        let mut moved = false;
        for down in [true, false] {
            let mut app = app_of(&case);
            heard |= !wheel_at(&mut app, case.size, at, down).is_empty();
            moved |= before != screen(case.size.0, case.size.1, &app);
        }
        if !heard {
            problems.push(format!(
                "{}: the wheel was not heard over {over:?}",
                case.surface
            ));
        } else if !moved {
            problems.push(format!(
                "{}: the wheel scrolled nothing over {over:?}",
                case.surface
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn with_the_mouse_off_no_pointer_input_does_anything_and_every_key_still_does_first_half() {
    mouse_off_keys_still_work(0);
}

#[test]
fn with_the_mouse_off_no_pointer_input_does_anything_and_every_key_still_does_second_half() {
    mouse_off_keys_still_work(1);
}

fn mouse_off_keys_still_work(half: usize) {
    let cases = cases().into_iter().enumerate();
    for (_, case) in cases.filter(|(index, _)| index % 2 == half) {
        let (width, height) = case.size;
        let mut app = app_of(&case).with_mouse(false);
        let before = screen(width, height, &app);
        let hits = hits_of(width, height, &app);
        for (area, _) in hits.regions() {
            let at = (area.x, area.y);
            let on = |app: &mut App, kind| mouse_on(app, &hits, at, kind, KeyModifiers::NONE);
            assert!(
                on(&mut app, MouseEventKind::Down(MouseButton::Left)).is_empty()
                    && on(&mut app, MouseEventKind::ScrollDown).is_empty(),
                "{}: the mouse acted at {at:?} with mouse = false",
                case.surface
            );
        }
        assert_eq!(before, screen(width, height, &app), "{}", case.surface);
        for control in case
            .controls
            .iter()
            .filter(|control| !control.keys.is_empty())
        {
            let keyed = outcome(&case, control.prep, |app| press_keys(app, control.keys));
            assert!(
                keyed != unchanged(&case, control.prep),
                "{}: {:?} by key does nothing",
                case.surface,
                control.label
            );
        }
    }
}

#[test]
fn a_click_outside_a_frame_does_nothing_first_half() {
    clicks_outside_the_frame(0);
}

#[test]
fn a_click_outside_a_frame_does_nothing_second_half() {
    clicks_outside_the_frame(1);
}

fn clicks_outside_the_frame(half: usize) {
    let mut problems = Vec::new();
    let modal = cases().into_iter().filter(|case| case.modal);
    for (_, case) in modal.enumerate().filter(|(index, _)| index % 2 == half) {
        let (width, height) = case.size;
        let app = app_of(&case);
        let hits = hits_of(width, height, &app);
        let regions = hits.regions();
        let before = unchanged(&case, "");
        let Some(frame) = regions
            .iter()
            .rposition(|(_, target)| *target == Target::Overlay)
        else {
            continue;
        };
        for (area, target) in &regions[..frame] {
            let cell = (area.y..area.y + area.height)
                .flat_map(|y| (area.x..area.x + area.width).map(move |x| (x, y)))
                .find(|&(x, y)| hits.at(x, y).is_some_and(|hit| hit.target == *target));
            let Some((x, y)) = cell else { continue };
            if *target == Target::Overlay || (!case.holds && (y == 0 || y == height - 1)) {
                continue;
            }
            let clicked = outcome(&case, "", |app| click_at(app, case.size, (x, y)));
            if clicked != before {
                problems.push(format!(
                    "{}: a click at {x},{y} on {target:?} does something",
                    case.surface
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn ctrl_q_quits_from_every_surface() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut stuck = Vec::new();
    for state in std::iter::once("list").chain(crate::test_support::sample::STATES.iter().copied())
    {
        let (mut app, _) = crate::test_support::sample::state(state, 120, 36);
        let effects = crate::app::update(
            &mut app,
            crate::app::Input::Key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL)),
        );
        if !effects.contains(&crate::app::Effect::Quit) {
            stuck.push(format!("{state}: {effects:?}"));
        }
    }
    assert!(
        stuck.is_empty(),
        "ctrl+q did not quit from:\n{}",
        stuck.join("\n")
    );
}

/// Quit's other key, `ctrl+w`, is a text field's "delete the word before",
/// so in the command bar it edits what was typed and quits nothing.
#[test]
fn ctrl_w_in_the_bar_edits_and_does_not_quit() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let (mut app, _) = crate::test_support::sample::state("bar", 120, 36);
    let effects = crate::app::update(
        &mut app,
        crate::app::Input::Key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL)),
    );
    assert!(!effects.contains(&crate::app::Effect::Quit), "{effects:?}");
}

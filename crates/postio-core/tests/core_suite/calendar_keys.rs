use std::collections::BTreeMap;

use postio_config::KeyBindings;
use postio_config::paths::Platform;
use postio_core::config::Keymap;
use postio_core::{Availability, CommandId, Context, Frontend, Scope, registry};
use postio_model::AccountId;

const CALENDAR: &[Context] = &[Context::Calendar, Context::CalendarWindow];
const SECTIONED: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Search,
    Context::Sidebar,
    Context::Results,
    Context::Contacts,
    Context::Calendar,
    Context::CalendarWindow,
];
const GRID_VIEWS: &[&str] = &[
    "calendar_day",
    "calendar_plan",
    "calendar_week",
    "calendar_month",
    "calendar_previous_day",
    "calendar_next_day",
    "go_to_mail",
];

struct Row {
    id: &'static str,
    key: &'static str,
    contexts: &'static [Context],
    terminal: bool,
}

const fn row(id: &'static str, key: &'static str, contexts: &'static [Context]) -> Row {
    Row {
        id,
        key,
        contexts,
        terminal: true,
    }
}

const fn windowed(id: &'static str, key: &'static str, contexts: &'static [Context]) -> Row {
    Row {
        id,
        key,
        contexts,
        terminal: false,
    }
}

const CONTRACT: &[Row] = &[
    row(
        "go_to_calendar",
        "g e",
        &[Context::List, Context::Reader, Context::Sidebar],
    ),
    windowed("calendar_day", "1", CALENDAR),
    windowed("calendar_plan", "2", CALENDAR),
    windowed("calendar_week", "3", CALENDAR),
    windowed("calendar_month", "4", CALENDAR),
    windowed("calendar_previous_day", "h", CALENDAR),
    windowed("calendar_next_day", "l", CALENDAR),
    row("calendar_previous", "[", CALENDAR),
    row("calendar_next", "]", CALENDAR),
    row("calendar_today", ".", CALENDAR),
    windowed("go_to_mail", "mod+1", SECTIONED),
    row("next_message", "j", CALENDAR),
    row("prev_message", "k", CALENDAR),
    row("first_message", "g g", CALENDAR),
    row("last_message", "G", CALENDAR),
    row("open_message", "Return", CALENDAR),
    row("search", "/", CALENDAR),
    windowed(
        "pop_out",
        "mod+shift+o",
        &[Context::Calendar, Context::Composer],
    ),
    windowed(
        "pop_in",
        "mod+shift+o",
        &[Context::CalendarWindow, Context::ComposerWindow],
    ),
    row("new_event", "c", CALENDAR),
    row("edit_event", "mod+e", CALENDAR),
    row("delete", "#", CALENDAR),
    row("move_event", "v", CALENDAR),
    row("duplicate_event", "mod+shift+d", CALENDAR),
    row("accept_invite", "y", CALENDAR),
    row("decline_invite", "Y", CALENDAR),
    row(
        "tentative_invite",
        "alt+y",
        &[
            Context::List,
            Context::Conversation,
            Context::Reader,
            Context::Calendar,
            Context::CalendarWindow,
        ],
    ),
    row("save_event", "mod+s", CALENDAR),
    row("save_and_send_event", "mod+Return", CALENDAR),
    windowed("email_attendees", "E", CALENDAR),
    windowed(
        "close_window",
        "mod+w",
        &[Context::List, Context::Composer, Context::CalendarWindow],
    ),
    row("quit", "mod+q", &[Context::List, Context::CalendarWindow]),
];

fn open_in(app: Frontend) -> Availability {
    Availability {
        frontend: app,
        ..Availability::open(Scope::Account(AccountId::new(1)))
    }
}

#[test]
fn the_registry_holds_the_calendar_contracts_keys() {
    let mut problems = Vec::new();
    for row in CONTRACT {
        let Ok(id) = row.id.parse::<CommandId>() else {
            problems.push(format!("`{}` is not a command", row.id));
            continue;
        };
        let spec = registry::get(id);
        if spec.default_binding != row.key {
            problems.push(format!(
                "`{}` is on `{}`, and the contract puts it on `{}`",
                row.id, spec.default_binding, row.key
            ));
        }
        for context in row.contexts {
            if !spec.available_in(*context) {
                problems.push(format!("`{}` is not reachable in {context}", row.id));
            }
        }
        if !spec.requires.met_by(open_in(Frontend::Focus)) {
            problems.push(format!("`{}` is not offered by the desktop app", row.id));
        }
        if spec.requires.met_by(open_in(Frontend::Terminal)) != row.terminal {
            problems.push(format!(
                "`{}` is {} in the terminal, and the contract says otherwise",
                row.id,
                if row.terminal {
                    "not offered"
                } else {
                    "offered"
                }
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_reused_verb_is_titled_for_the_calendar_there() {
    let open = "open_message".parse::<CommandId>().expect("open_message");
    assert_eq!(registry::title_in(open, Context::Calendar), "Open event");
    assert_eq!(
        registry::title_in(open, Context::List),
        registry::get(open).title
    );
    let delete = "delete".parse::<CommandId>().expect("delete");
    assert_eq!(
        registry::title_in(delete, Context::Calendar),
        "Delete event"
    );
    let new = "new_event".parse::<CommandId>().expect("new_event");
    assert_eq!(registry::title_in(new, Context::Calendar), "New event");
}

#[test]
fn no_key_means_two_commands_in_a_calendar_context() {
    for platform in [Platform::Freedesktop, Platform::Apple] {
        let keymap = Keymap::resolve_on(&KeyBindings::default(), platform);
        for context in CALENDAR {
            let mut seen: BTreeMap<String, CommandId> = BTreeMap::new();
            for action in registry::reachable_in(*context, open_in(Frontend::Focus)) {
                let Some(id) = action.id.builtin() else {
                    continue;
                };
                for binding in keymap.bindings(id) {
                    if let Some(other) = seen.insert(binding.clone(), id) {
                        assert_eq!(
                            other, id,
                            "{platform:?}, {context}: `{binding}` is both `{other}` and `{id}`"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn one_chord_pops_calendar_and_the_composer_out_and_back_in() {
    for (main, own) in [
        (Context::Calendar, Context::CalendarWindow),
        (Context::Composer, Context::ComposerWindow),
    ] {
        let out = registry::lookup_binding_on(main, "ctrl+shift+o", Platform::Freedesktop);
        let back = registry::lookup_binding_on(own, "ctrl+shift+o", Platform::Freedesktop);
        assert_eq!(out.map(|spec| spec.id.as_str()), Some("pop_out"), "{main}");
        assert_eq!(back.map(|spec| spec.id.as_str()), Some("pop_in"), "{own}");
    }
}

#[test]
fn mod_w_closes_the_window_and_mod_q_alone_quits_everywhere() {
    let quit = registry::get(CommandId::Quit);
    assert_eq!(quit.default_binding, "mod+q");
    assert!(
        quit.alternate_bindings.is_empty(),
        "quit keeps {:?}",
        quit.alternate_bindings
    );
    let close = "close_window".parse::<CommandId>().expect("close_window");
    for context in Context::ALL {
        assert!(
            registry::get(close).available_in(*context),
            "mod+w is not close_window in {context}"
        );
        for platform in [Platform::Freedesktop, Platform::Apple] {
            let key = postio_config::keys::expand_mod("mod+w", platform);
            assert_eq!(
                registry::lookup_binding_on(*context, &key, platform).map(|spec| spec.id),
                Some(close),
                "{platform:?}, {context}"
            );
            assert!(registry::binding_offered_on(
                close.into(),
                "mod+w",
                platform
            ));
        }
    }
}

#[test]
fn the_terminal_has_no_second_window() {
    for id in ["pop_out", "pop_in"] {
        let id = id.parse::<CommandId>().expect("a calendar command");
        assert!(
            !registry::get(id)
                .requires
                .met_by(open_in(Frontend::Terminal))
        );
    }
}

#[test]
fn mod_1_and_mod_2_are_the_sections_wherever_the_mac_s_keyboard_is() {
    for context in SECTIONED {
        let mail = registry::lookup_binding_on(*context, "cmd+1", Platform::Apple);
        let calendar = registry::lookup_binding_on(*context, "cmd+2", Platform::Apple);
        assert_eq!(
            mail.map(|spec| spec.id.as_str()),
            Some("go_to_mail"),
            "{context}"
        );
        assert_eq!(
            calendar.map(|spec| spec.id.as_str()),
            Some("go_to_calendar"),
            "{context}"
        );
    }
}

#[test]
fn g_e_stays_calendar_s_key_and_mod_2_joins_it() {
    let spec = registry::get(CommandId::GoToCalendar);
    assert_eq!(spec.default_binding, "g e");
    assert_eq!(spec.alternate_bindings, ["mod+2"]);
    assert!(spec.requires.met_by(open_in(Frontend::Terminal)));
}

#[test]
fn both_graphical_apps_offer_the_grid_views() {
    for id in GRID_VIEWS {
        let action = id.parse::<CommandId>().expect("a command").into();
        assert!(registry::offered_on(action, Platform::Apple), "{id}");
        assert!(registry::offered_on(action, Platform::Freedesktop), "{id}");
    }
    assert!(
        "calendar_agenda".parse::<CommandId>().is_err(),
        "Agenda is the terminal's only view and needs no command"
    );
}

#[test]
fn the_results_tabs_move_off_the_section_keys() {
    for (id, key) in [
        ("results_threads", "mod+alt+1"),
        ("results_files", "mod+alt+2"),
        ("results_people", "mod+alt+3"),
        ("results_events", "mod+alt+4"),
    ] {
        let id = id.parse::<CommandId>().expect("a results tab");
        assert_eq!(registry::get(id).default_binding, key, "{id}");
    }
}

#[test]
fn the_keyboard_sheet_opens_from_both_calendar_contexts() {
    let keymap = Keymap::resolve_on(&KeyBindings::default(), Platform::Freedesktop);

    for context in CALENDAR {
        assert_eq!(
            keymap.command_for(*context, "?"),
            Some(postio_core::ActionId::Builtin(CommandId::CheatSheet)),
            "? in {context:?}"
        );
    }
}

#[test]
fn new_makes_an_event_in_calendar_and_a_message_everywhere_else() {
    let keymap = Keymap::resolve_on(&KeyBindings::default(), Platform::Apple);
    for context in CALENDAR {
        assert_eq!(
            registry::new_in(*context),
            CommandId::NewEvent,
            "{context:?}"
        );
        for key in ["c", "cmd+n"] {
            assert_eq!(
                keymap.command_for(*context, key),
                Some(postio_core::ActionId::Builtin(CommandId::NewEvent)),
                "{key} in {context:?}"
            );
        }
    }
    for context in [Context::List, Context::Reader, Context::Sidebar] {
        assert_eq!(registry::new_in(context), CommandId::Compose, "{context:?}");
    }
}

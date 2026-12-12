use postio_ffi::{Session, SessionOptions, UiRecovery};

fn session() -> std::sync::Arc<Session> {
    Session::open(SessionOptions::in_memory()).expect("an in-memory session")
}

#[test]
fn every_registry_row_crosses() {
    let session = session();
    let crossed = session.commands();

    // Against the registry's own count, not a hardcoded number that would go stale.
    assert_eq!(
        crossed.len(),
        postio_core::registry::all().count(),
        "the boundary dropped commands on the way across"
    );
    session.shutdown();
}

#[test]
fn a_row_carries_what_a_palette_and_a_menu_need() {
    let session = session();
    let crossed = session.commands();

    let archive = crossed
        .iter()
        .find(|spec| spec.id == "archive")
        .expect("`archive` is in the registry");

    assert!(!archive.title.is_empty(), "a palette row with no title");
    assert!(
        !archive.default_binding.is_empty(),
        "no default binding, so the cheat sheet has nothing to print"
    );
    assert!(
        !archive.contexts.is_empty(),
        "no contexts, so the palette cannot tell whether to offer it"
    );
    session.shutdown();
}

#[test]
fn destructive_commands_carry_their_recovery() {
    // A frontend that cannot see `destructive` cannot confirm, nor tell "ask first" from "offer an
    // undo" without `recovery`;
    // `Recovery::None` on a destructive command must be impossible.
    let session = session();
    for spec in session.commands() {
        if spec.destructive {
            assert_ne!(
                spec.recovery,
                UiRecovery::None,
                "{} is destructive with no recovery, so no frontend could \
                 honour the invariant",
                spec.id
            );
        }
    }
    session.shutdown();
}

#[test]
fn ids_are_the_strings_config_uses() {
    // `[keys]` names these exact ids, so a binding, a palette row and a log line spell a command
    // one way and a new command needs no Swift change.
    let session = session();
    let crossed = session.commands();

    for spec in postio_core::registry::all() {
        assert!(
            crossed.iter().any(|row| row.id == spec.id.as_str()),
            "{} did not cross under the id `[keys]` uses",
            spec.id.as_str()
        );
    }
    session.shutdown();
}

#[test]
fn the_registry_needs_no_session() {
    // Constructs no session: on macOS it reads the Keychain key (ADR 0014) and an unsigned build
    // changes identity every rebuild, raising a modal prompt.
    let crossed = postio_ffi::commands();
    assert_eq!(crossed.len(), postio_core::registry::all().count());
    assert!(crossed.iter().any(|spec| spec.id == "archive"));
}

#[test]
fn the_free_function_and_the_session_method_agree() {
    let session = session();
    assert_eq!(session.commands(), postio_ffi::commands());
    session.shutdown();
}

#[test]
fn the_menus_hold_what_focus_offers_here_and_nothing_else() {
    let platform = postio_ffi::PLATFORM;
    for spec in postio_ffi::commands() {
        let id: postio_core::CommandId = spec.id.parse().expect("a registry id");
        let offered = postio_core::registry::get(id)
            .requires
            .offered_by(postio_ffi::FRONTEND)
            && postio_core::registry::offered_on(id.into(), platform);
        let section = postio_core::menu::section_on(id, platform);
        assert_eq!(
            spec.menu.is_some(),
            offered && section.is_some(),
            "`{}`: offered by Focus here: {offered}, has a menu section: {}",
            spec.id,
            section.is_some()
        );
    }
}

#[test]
fn new_is_an_event_in_calendar_and_a_message_in_mail() {
    use postio_ffi::UiContext;
    for (context, id, title) in [
        (UiContext::Calendar, "new_event", "New event"),
        (UiContext::CalendarWindow, "new_event", "New event"),
        (UiContext::List, "compose", "Compose"),
    ] {
        let new = postio_ffi::new_command(context);
        assert_eq!((new.id.as_str(), new.title.as_str()), (id, title));
    }
}

#[test]
fn a_command_is_called_what_its_surface_calls_it() {
    use postio_ffi::UiContext;
    for (id, context, title) in [
        ("delete", UiContext::Calendar, Some("Delete event")),
        ("open_message", UiContext::Calendar, Some("Open event")),
        ("delete", UiContext::List, Some("Delete")),
        ("no_such_command", UiContext::List, None),
    ] {
        assert_eq!(
            postio_ffi::command_title(id.to_owned(), context).as_deref(),
            title,
            "{id}"
        );
    }
}

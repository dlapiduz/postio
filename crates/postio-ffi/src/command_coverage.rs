//! Every command is wired, intercepted by Swift, answered by Focus's controller, or not offered on
//! the Mac; anything else is an orphan.

use postio_core::CommandId;

const INTERCEPTED: &[CommandId] = crate::registry::INTERCEPTED;

/// The list may only shrink: a command that gains a handler and is still listed fails the second
/// assertion.
const KNOWN_ORPHANS: &[(CommandId, &str)] = &[
    (
        CommandId::ToggleReadingPane,
        "specs/009-focus-macos M4 (the reading pane beside the list comes after parity)",
    ),
    (CommandId::DigestLikeThis, "specs/009-focus-macos T115"),
    (
        CommandId::ContactsToggleEveryone,
        "specs/011-focus-contacts",
    ),
    (CommandId::ContactsToggleDeleted, "specs/011-focus-contacts"),
    (CommandId::TableRowBelow, "#2438"),
    (CommandId::TableRowAbove, "#2438"),
    (CommandId::TableColumnRight, "#2438"),
    (CommandId::TableColumnLeft, "#2438"),
    (CommandId::TableDeleteRow, "#2438"),
    (CommandId::TableDeleteColumn, "#2438"),
    (CommandId::TableAlignLeft, "#2438"),
    (CommandId::TableAlignCenter, "#2438"),
    (CommandId::TableAlignRight, "#2438"),
    (CommandId::TableDelete, "#2438"),
];

// Pre-built Focus controller states so checking all commands avoids rebuilding the keymap per id.
struct ControllerProbes {
    controllers: Vec<postio_focus::FocusController>,
    pop_in: postio_focus::FocusController,
}

impl ControllerProbes {
    fn new() -> Self {
        use postio_focus::{FocusController, Input, Policy, SurfaceKind};
        let fresh =
            || FocusController::new(Policy::for_platform(postio_config::paths::Platform::Apple));
        let mut with_bar = fresh();
        let _ = with_bar.handle(Input::Command(CommandId::Search));
        let mut with_results = fresh();
        let _ = with_results.handle(Input::Command(CommandId::Search));
        let _ = with_results.handle(Input::Typed {
            text: "atlas".to_owned(),
        });
        let _ = with_results.handle(Input::Command(CommandId::ShowAllResults));
        let mut in_calendar = fresh();
        let _ = in_calendar.handle(Input::Command(CommandId::GoToCalendar));
        let mut pop_in = fresh();
        let _ = pop_in.handle(Input::Command(CommandId::GoToCalendar));
        let _ = pop_in.handle(Input::Command(CommandId::PopOut));
        let mut controllers = vec![fresh(), with_bar, with_results, in_calendar];
        for kind in [
            SurfaceKind::Filtered,
            SurfaceKind::Digest,
            SurfaceKind::Capture,
            SurfaceKind::ContactPopover,
            SurfaceKind::Contacts,
            SurfaceKind::Source,
            SurfaceKind::Message,
            SurfaceKind::Composer,
            SurfaceKind::ThreadMenu,
            SurfaceKind::Outline,
            SurfaceKind::Proposal,
        ] {
            let mut focus = fresh();
            let _ = focus.handle(Input::SurfaceOpened(kind));
            controllers.push(focus);
        }
        Self {
            controllers,
            pop_in,
        }
    }

    fn answers(&self, id: CommandId) -> bool {
        (id == CommandId::PopIn && self.pop_in.answers(id))
            || self.controllers.iter().any(|focus| focus.answers(id))
    }
}

/// Scoped away from the platform, or requiring what the Mac is not (the terminal composer), means
/// not owed.
fn offered_on_the_mac(id: CommandId) -> bool {
    let state = postio_core::Availability {
        scope: postio_core::Scope::Account(postio_model::ids::AccountId::new(1)),
        store_open: true,
        frontend: crate::FRONTEND,
        translator: false,
        thread_summary: false,
        catch_up: false,
    };
    postio_core::registry::offered_on(id.into(), postio_config::paths::Platform::Apple)
        && postio_core::registry::get(id).requires.met_by(state)
}

/// Composed as `postio_host` composes it, so this is the list a running Postio checks.
async fn wired() -> Vec<CommandId> {
    let database = postio_storage::test_support::memory().await;
    let state = postio_core::state::SharedState::default();
    let actions = postio_session::actions::Actions::new(database.clone(), state.clone());
    let builder =
        postio_session::actions::wire(postio_core::dispatch::Dispatcher::builder(), actions);
    let builder = postio_session::refresh::wire(
        builder,
        postio_session::refresh::EngineSlot::default(),
        database,
        state,
    );
    builder.build().wired().collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_command_reaches_a_handler_a_window_or_this_boundary() {
    let wired = wired().await;
    let probes = ControllerProbes::new();
    let known: Vec<CommandId> = KNOWN_ORPHANS.iter().map(|(id, _)| *id).collect();

    let orphans: Vec<CommandId> = CommandId::ALL
        .iter()
        .copied()
        .filter(|id| {
            !wired.contains(id)
                && !INTERCEPTED.contains(id)
                && !probes.answers(*id)
                && !known.contains(id)
                && offered_on_the_mac(*id)
        })
        .collect();

    assert!(
        orphans.is_empty(),
        "these commands reach nothing on macOS, so the menu item, the key and \
         the palette entry all do nothing: {orphans:?}. Wire each one in \
         `postio_session::actions` (or `refresh`), answer it in \
         the controller, give the Swift frontend a surface for it and add it to `Intercepted`, or -- \
         if it is genuinely not built yet -- put it in `KNOWN_ORPHANS` with \
         the issue that will build it."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_gained_a_handler_leaves_the_orphan_list() {
    // An entry that is answered now claims something untrue; the list may only shrink.
    let wired = wired().await;
    let probes = ControllerProbes::new();
    let stale: Vec<String> = KNOWN_ORPHANS
        .iter()
        .filter(|(id, _)| {
            wired.contains(id)
                || INTERCEPTED.contains(id)
                || probes.answers(*id)
                || !offered_on_the_mac(*id)
        })
        .map(|(id, issue)| format!("{id} ({issue})"))
        .collect();
    assert!(
        stale.is_empty(),
        "in KNOWN_ORPHANS and answered now -- delete these lines so this sweep keeps meaning \
         something: {stale:?}"
    );
}

#[test]
fn nothing_the_mac_does_not_offer_is_also_answered_on_it() {
    // A command scoped away from the Mac but given a handler or surface means one of the two
    // decisions is wrong.
    for id in CommandId::ALL
        .iter()
        .copied()
        .filter(|id| !offered_on_the_mac(*id))
    {
        assert!(
            !INTERCEPTED.contains(&id),
            "`{id}` is not offered on the Mac and is answered there anyway"
        );
    }
}

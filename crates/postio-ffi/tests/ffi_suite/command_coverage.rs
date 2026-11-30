//! Every command is wired, intercepted by Swift, answered by Focus's controller, or not offered on
//! the Mac; anything else is an orphan.

use postio_core::CommandId;

const INTERCEPTED: &[CommandId] = postio_ffi::registry::INTERCEPTED;

/// The list may only shrink: a command that gains a handler and is still listed fails the second
/// assertion.
const KNOWN_ORPHANS: &[(CommandId, &str)] = &[
    (
        CommandId::ToggleReadingPane,
        "specs/009-focus-macos M4 (the reading pane beside the list comes after parity)",
    ),
    (CommandId::GoToDigestRules, "specs/009-focus-macos T114"),
    (CommandId::DigestLikeThis, "specs/009-focus-macos T115"),
    (
        CommandId::ContactsToggleEveryone,
        "specs/011-focus-contacts",
    ),
    (CommandId::ContactsToggleDeleted, "specs/011-focus-contacts"),
    // Compose formatting (spec 014): the Mac's composer answers these in
    // its source view and chip row, which T039 and T048 build on a Mac.
    (CommandId::Heading2, "specs/014-compose-formatting T039"),
    (CommandId::Heading3, "specs/014-compose-formatting T039"),
    (CommandId::Heading4, "specs/014-compose-formatting T039"),
    (CommandId::Heading5, "specs/014-compose-formatting T039"),
    (CommandId::Heading6, "specs/014-compose-formatting T039"),
    (CommandId::NormalText, "specs/014-compose-formatting T039"),
    (
        CommandId::Strikethrough,
        "specs/014-compose-formatting T039",
    ),
    (CommandId::InlineCode, "specs/014-compose-formatting T039"),
    (CommandId::CodeBlock, "specs/014-compose-formatting T039"),
    (CommandId::TaskList, "specs/014-compose-formatting T039"),
    (CommandId::ToggleTask, "specs/014-compose-formatting T039"),
    (CommandId::Indent, "specs/014-compose-formatting T039"),
    (CommandId::Outdent, "specs/014-compose-formatting T039"),
    (CommandId::Divider, "specs/014-compose-formatting T039"),
    (CommandId::LineBreak, "specs/015-native-composer T058"),
    (CommandId::Table, "specs/014-compose-formatting T039"),
    (
        CommandId::ClearFormatting,
        "specs/014-compose-formatting T039",
    ),
    (
        CommandId::ToggleMarkdownSource,
        "specs/014-compose-formatting T039",
    ),
    (
        CommandId::AttachRemoteImage,
        "specs/014-compose-formatting T048",
    ),
];

/// Whether Focus's controller answers `id`: on the list, with the command bar up, or over a surface
/// that keeps its keys only while it is up.
fn the_controller_answers(id: CommandId) -> bool {
    use postio_focus::{FocusController, Input, Policy, SurfaceKind};
    let fresh =
        || FocusController::new(Policy::for_platform(postio_config::paths::Platform::Apple));
    let with_bar = || {
        let mut focus = fresh();
        let _ = focus.handle(Input::Command(CommandId::Search));
        focus.answers(id)
    };
    let with_results = || {
        let mut focus = fresh();
        let _ = focus.handle(Input::Command(CommandId::Search));
        let _ = focus.handle(Input::Typed {
            text: "atlas".to_owned(),
        });
        let _ = focus.handle(Input::Command(CommandId::ShowAllResults));
        focus.answers(id)
    };
    let in_calendar = || {
        let mut focus = fresh();
        let _ = focus.handle(Input::Command(CommandId::GoToCalendar));
        focus.answers(id)
    };
    let pop_in_from_its_window = || {
        let mut focus = fresh();
        let _ = focus.handle(Input::Command(CommandId::GoToCalendar));
        let _ = focus.handle(Input::Command(CommandId::PopOut));
        id == CommandId::PopIn && focus.answers(id)
    };
    fresh().answers(id)
        || pop_in_from_its_window()
        || with_bar()
        || with_results()
        || in_calendar()
        || [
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
        ]
        .into_iter()
        .any(|kind| {
            let mut focus = fresh();
            let _ = focus.handle(Input::SurfaceOpened(kind));
            focus.answers(id)
        })
}

/// Scoped away from the platform, or requiring what the Mac is not (the terminal composer), means
/// not owed.
fn offered_on_the_mac(id: CommandId) -> bool {
    let state = postio_core::Availability {
        scope: postio_core::Scope::Account(postio_model::ids::AccountId::new(1)),
        store_open: true,
        frontend: postio_ffi::FRONTEND,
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
    let known: Vec<CommandId> = KNOWN_ORPHANS.iter().map(|(id, _)| *id).collect();

    let orphans: Vec<CommandId> = CommandId::ALL
        .iter()
        .copied()
        .filter(|id| {
            !wired.contains(id)
                && !INTERCEPTED.contains(id)
                && !the_controller_answers(*id)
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
    let stale: Vec<String> = KNOWN_ORPHANS
        .iter()
        .filter(|(id, _)| {
            wired.contains(id)
                || INTERCEPTED.contains(id)
                || the_controller_answers(*id)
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

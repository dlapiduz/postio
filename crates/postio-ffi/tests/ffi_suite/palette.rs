use postio_ffi::{Session, SessionOptions, UiContext};

fn session() -> std::sync::Arc<Session> {
    Session::open(SessionOptions::in_memory()).expect("an in-memory session")
}

#[test]
fn the_ranking_is_the_shared_matcher_s() {
    let session = session();
    // The scoring is `postio_ui::palette`'s; asserting it here stops Swift quietly writing its own.
    let found = session.palette_entries("cp", UiContext::List);
    assert_eq!(
        found.first().map(|entry| entry.id.as_str()),
        Some("command_palette"),
        "the shared ranking did not survive the crossing: {:?}",
        found.iter().map(|e| &e.id).collect::<Vec<_>>()
    );
    session.shutdown();
}

#[test]
fn the_matched_characters_cross_as_offsets_rather_than_markup() {
    let session = session();
    let found = session.palette_entries("arc", UiContext::List);
    let archive = found
        .iter()
        .find(|entry| entry.id == "archive")
        .expect("archive matches `arc`");
    assert_eq!(
        archive.positions,
        vec![0, 1, 2],
        "`arc` matches the first three characters of `Archive`"
    );
    assert!(
        !archive.title.contains('<'),
        "the title arrived as markup, which is a frontend's decision"
    );
    session.shutdown();
}

#[test]
fn the_binding_shown_is_the_one_in_force() {
    // A cheat sheet that printed the default for a rebound command would teach the wrong key.
    let session = Session::open(
        SessionOptions::in_memory().with_config_for_test("[keys]\narchive = \"ctrl+shift+e\"\n"),
    )
    .expect("a session with an override");

    let archive = session
        .cheat_sheet(UiContext::List)
        .into_iter()
        .find(|entry| entry.id == "archive")
        .expect("archive is reachable from the list");
    assert_eq!(archive.binding.as_deref(), Some("ctrl+shift+e"));
    session.shutdown();
}

#[test]
fn the_menu_and_the_palette_agree_about_what_is_available() {
    // The menu drew every registry command enabled whatever the surface could run (#1158); assert
    // agreement with the palette, not a list.
    let session = session();
    for context in [UiContext::List, UiContext::Composer, UiContext::Reader] {
        let offered: Vec<String> = session
            .palette_entries("", context)
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        for spec in session.commands() {
            assert_eq!(
                session.is_available(&spec.id, context),
                offered.contains(&spec.id),
                "`{}` is available={} in {context:?} but the palette {} it",
                spec.id,
                session.is_available(&spec.id, context),
                if offered.contains(&spec.id) {
                    "offers"
                } else {
                    "does not offer"
                }
            );
        }
    }
    session.shutdown();
}

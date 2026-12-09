use postio_ffi::{
    DropdownRowKindFfi, DropdownStateFfi, DropdownViewFfi, Session, SessionOptions, UiEvent,
};
use postio_storage::searches::SearchRepository;

use crate::focus::heard;

async fn dropdown(
    session: &Session,
    secs: u64,
    mut wanted: impl FnMut(&DropdownViewFfi) -> bool,
) -> DropdownViewFfi {
    let mut seen = None;
    assert!(
        heard(session, secs, |event| match event {
            UiEvent::FocusDropdown { view } if wanted(view) => {
                seen = Some(view.clone());
                true
            }
            _ => false,
        })
        .await,
        "the dropdown never drew what was wanted"
    );
    seen.expect("seen")
}

fn runs(runs: &[postio_ffi::RunFfi]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

async fn with_history() -> std::sync::Arc<Session> {
    let database = postio_storage::test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        postio_index::index::ensure_schema(&connection)
            .await
            .expect("the search index");
        let searches = SearchRepository::new(&connection);
        let now = jiff::Timestamp::now();
        searches
            .remember(
                "from:ada invoice",
                6,
                false,
                now - jiff::SignedDuration::from_hours(24 * 3),
            )
            .await
            .expect("remembered");
        searches
            .remember(
                "atlas budget",
                48,
                false,
                now - jiff::SignedDuration::from_hours(2),
            )
            .await
            .expect("remembered");
    }
    Session::open(
        SessionOptions::in_memory_with(database).with_config_for_test(
            "[saved_searches.atlas]\nquery = \"subject:atlas\"\npinned = true\nname = \"Atlas\"\n",
        ),
    )
    .expect("a session")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_empty_bar_emits_a_dropdown_with_recents_and_saved_searches() {
    let session = with_history().await;
    session.invoke("search");
    let view = dropdown(&session, 10, |view| {
        view.state == DropdownStateFfi::Empty
            && view.sections.iter().any(|section| {
                !section.rows.is_empty() && section.rows[0].kind == DropdownRowKindFfi::Recent
            })
            && view
                .sections
                .iter()
                .any(|section| section.pills.iter().any(|pill| pill.count.is_some()))
            && view.footer_count.is_some()
    })
    .await;
    assert_eq!(
        view.footer_count.as_deref(),
        Some("local index \u{b7} 0 messages"),
        "the store holds no mail"
    );
    assert_eq!(view.ghost_hint, None, "nothing typed, nothing to complete");
    assert_eq!(
        session.focus_search_resting_placeholder(),
        "Search mail or run a command"
    );
    assert_eq!(
        session.focus_search_placeholder(),
        "Search mail, people and files, or type > for commands"
    );
    let titles: Vec<&str> = view
        .sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles, ["Recent", "Saved searches", "Search by"]);
    let recent: Vec<String> = view.sections[0]
        .rows
        .iter()
        .map(|row| runs(&row.title))
        .collect();
    assert_eq!(recent, ["atlas budget", "from:ada invoice"], "newest first");
    assert_eq!(runs(&view.sections[0].rows[0].detail), "48 results");
    assert_eq!(view.highlight, Some(view.sections[0].rows[0].token));
    let saved = &view.sections[1].pills[0];
    assert_eq!(saved.label, "Atlas");
    assert_eq!(
        saved.count.as_deref(),
        Some("0"),
        "nothing in this store matches it"
    );
    assert!(saved.key.is_some(), "its ⌥ number");
    assert_eq!(
        view.sections[2].rows.len(),
        9,
        "eight operators and the example"
    );
    assert!(!view.footer_hints.is_empty());

    session.focus_search_forget(view.sections[0].rows[0].token);
    let view = dropdown(&session, 5, |view| {
        view.sections
            .first()
            .is_some_and(|section| section.rows.len() == 1)
    })
    .await;
    assert_eq!(runs(&view.sections[0].rows[0].title), "from:ada invoice");
    session.shutdown();
}

async fn next<T>(session: &Session, secs: u64, mut pick: impl FnMut(&UiEvent) -> Option<T>) -> T {
    let mut seen = None;
    assert!(
        heard(session, secs, |event| {
            seen = pick(event);
            seen.is_some()
        })
        .await,
        "the event never came"
    );
    seen.expect("seen")
}

#[tokio::test(flavor = "multi_thread")]
async fn show_all_emits_the_results_and_their_rows_read_back_marked() {
    use postio_ffi::{FilterKindFfi, ResultsViewFfi, TermEditFfi};

    let (database, _) = postio_demo::seeded(postio_demo::Seed::Search).await;
    let session = Session::open(SessionOptions::in_memory_with(database)).expect("a session");
    session.invoke("search");
    let _ = dropdown(&session, 10, |view| view.state == DropdownStateFfi::Empty).await;
    session.focus_bar_typed("atlas budget".to_owned());
    let _ = dropdown(&session, 10, |view| view.footer_count.is_some()).await;
    session.focus_search_show_all();

    let query = next(&session, 10, |event| match event {
        UiEvent::FocusQuery { view } => Some(view.clone()),
        _ => None,
    })
    .await;
    assert_eq!(query.words, "atlas budget");
    assert!(query.chips.is_empty());
    assert_eq!(query.buttons.len(), 8);

    let view: ResultsViewFfi = next(&session, 10, |event| match event {
        UiEvent::FocusResults { view } if !view.groups.is_empty() => Some(view.clone()),
        _ => None,
    })
    .await;
    assert!(view.groups[0].top_hits, "Best match: Top hits first");
    assert!(view.groups[0].rows <= 3);
    assert!(view.groups.len() > 1, "then the months");
    assert_eq!(session.focus_search_row_count(), view.rows);
    assert!(view.count_line.ends_with("threads"), "{}", view.count_line);
    assert!(view.footer_right.contains("local index"));
    assert_eq!(view.months.len(), 12);
    assert!(
        view.months
            .iter()
            .all(|bar| bar.count == bar.conversations.to_string()),
        "a month's count crosses as said, exact below the walk's cap (D30): {:?}",
        view.months
    );

    let want = view.rows.min(20);
    loop {
        if (0..want).all(|position| session.focus_search_row(position).is_some()) {
            break;
        }
        assert!(
            heard(&session, 10, |event| {
                matches!(event, UiEvent::FocusResultsPage { .. })
            })
            .await,
            "search result pages never landed"
        );
    }
    let mut marked = Vec::new();
    for position in 0..want {
        let Some(row) = session.focus_search_row(position) else {
            continue;
        };
        assert!(!row.accessible.is_empty());
        for run in row.subject.iter().chain(&row.passage) {
            if run.highlighted {
                marked.push(run.text.to_lowercase());
            }
        }
    }
    assert!(marked.iter().any(|word| word == "atlas"), "{marked:?}");
    assert!(marked.iter().any(|word| word == "budget"), "{marked:?}");

    session.focus_search_edit(TermEditFfi::Toggle {
        field: "has".to_owned(),
        value: "attachment".to_owned(),
    });
    let query = next(&session, 10, |event| match event {
        UiEvent::FocusQuery { view } if !view.chips.is_empty() => Some(view.clone()),
        _ => None,
    })
    .await;
    assert_eq!(
        (
            query.chips[0].operator.as_str(),
            query.chips[0].value.as_str()
        ),
        ("has:", "attachment")
    );
    assert!(
        query
            .buttons
            .iter()
            .any(|button| button.kind == FilterKindFfi::Attachment && button.applied)
    );

    session.invoke("back");
    next(&session, 10, |event| {
        matches!(event, UiEvent::FocusLeaveResults).then_some(())
    })
    .await;
    session.shutdown();
}

async fn atlas_budget_results() -> (std::sync::Arc<Session>, postio_ffi::ResultsViewFfi) {
    let (database, _) = postio_demo::seeded(postio_demo::Seed::Search).await;
    let session = Session::open(SessionOptions::in_memory_with(database)).expect("a session");
    session.invoke("search");
    let _ = dropdown(&session, 10, |view| view.state == DropdownStateFfi::Empty).await;
    session.focus_bar_typed("atlas budget".to_owned());
    let _ = dropdown(&session, 10, |view| view.footer_count.is_some()).await;
    session.focus_search_show_all();
    let view = next(&session, 10, |event| match event {
        UiEvent::FocusResults { view } if !view.groups.is_empty() => Some(view.clone()),
        _ => None,
    })
    .await;
    (session, view)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_results_label_pill_carries_the_labels_colour() {
    let (session, view) = atlas_budget_results().await;
    let pill = (0..view.rows.min(20))
        .filter_map(|position| session.focus_search_row(position))
        .flat_map(|row| row.pills)
        .find(|pill| pill.name == "Atlas")
        .expect("an Atlas row among the first");
    assert_eq!(pill.color.as_deref(), Some("#c08a2e"));
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn quick_look_crosses_with_its_cards_and_closes_with_none() {
    let (session, _) = atlas_budget_results().await;
    if session.focus_search_row(0).is_none() {
        assert!(
            heard(&session, 10, |event| {
                matches!(event, UiEvent::FocusResultsPage { .. })
            })
            .await,
            "the first results page lands before Quick Look"
        );
    }
    session.invoke("quick_look");
    let view = next(&session, 10, |event| match event {
        UiEvent::FocusQuickLook { view: Some(view) } if view.cards.len() > 1 => Some(view.clone()),
        _ => None,
    })
    .await;
    assert_eq!(view.title, "Quick Look");
    assert!(view.position.starts_with("1 of "), "{}", view.position);
    assert!(runs(&view.subject).to_lowercase().contains("atlas"));
    assert!(view.subject.iter().any(|run| run.highlighted));
    assert!(
        view.matches_line.ends_with("matches in this thread"),
        "{}",
        view.matches_line
    );
    assert_eq!(
        view.actions
            .iter()
            .map(|hint| hint.label.as_str())
            .collect::<Vec<_>>(),
        ["Open", "Archive", "Close"]
    );
    let current = view.current.expect("a card is ringed");
    assert!(
        view.cards
            .iter()
            .any(|card| card.passage.iter().any(|run| run.highlighted)),
        "{:?}",
        view.cards
    );

    session.invoke("next_match");
    // The step's own view: the panel is drawn at once and again when matches land, so the second
    // can still be queued behind the first (#2132).
    let moved = next(&session, 10, |event| match event {
        UiEvent::FocusQuickLook { view: Some(view) } if view.current != Some(current) => {
            Some(view.current)
        }
        _ => None,
    })
    .await;
    assert_eq!(moved, Some(current + 1));

    session.invoke("quick_look");
    let _ = next(&session, 10, |event| match event {
        UiEvent::FocusQuickLook { view: None } => Some(()),
        _ => None,
    })
    .await;
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_files_tab_crosses_as_cards_and_space_hands_over_a_copy() {
    let (database, _) = postio_demo::seeded(postio_demo::Seed::Search).await;
    let scratch = tempfile::tempdir().expect("scratch");
    let blobs = postio_storage::BlobStore::open(
        scratch.path().to_path_buf(),
        &postio_storage::test_support::blob_keys(),
    )
    .expect("a blob store");
    postio_demo::store_search_blobs(&blobs).expect("the seed's files");
    let session =
        Session::open(SessionOptions::in_memory_with(database).with_blobs_for_test(blobs, scratch))
            .expect("a session");
    session.invoke("search");
    let _ = dropdown(&session, 10, |view| view.state == DropdownStateFfi::Empty).await;
    session.focus_bar_typed("atlas budget".to_owned());
    let _ = dropdown(&session, 10, |view| view.footer_count.is_some()).await;
    session.focus_search_show_all();
    let _ = next(&session, 10, |event| match event {
        UiEvent::FocusResults { view } if !view.groups.is_empty() => Some(()),
        _ => None,
    })
    .await;

    session.invoke("results_files");
    let view = next(&session, 10, |event| match event {
        UiEvent::FocusResults { view } if view.files.is_some() && view.rows > 0 => {
            Some(view.clone())
        }
        _ => None,
    })
    .await;
    let header = view.files.expect("the Files tab's header");
    assert_eq!(header.title, "Files whose name or contents match");
    assert!(view.groups.is_empty());
    let cards: Vec<postio_ffi::FileCardFfi> = (0..view.rows)
        .map(|at| session.focus_search_file(at).expect("a card"))
        .collect();
    assert!(session.focus_search_file(view.rows).is_none());
    assert!(cards[0].focused);
    let workbook = cards
        .iter()
        .position(|card| card.kind == "XLSX")
        .expect("a workbook among the cards");
    assert!(runs(&cards[workbook].name).to_lowercase().contains("atlas"));
    assert!(cards[workbook].subject.starts_with("in \u{2018}"));

    session.focus_search_point(workbook as u64);
    session.invoke("quick_look");
    let copy = next(&session, 10, |event| match event {
        UiEvent::FocusFileCopy { copy: Some(copy) } => Some(copy.clone()),
        _ => None,
    })
    .await;
    assert!(!copy.save);
    let path = std::path::PathBuf::from(&copy.path);
    assert!(path.starts_with(postio_focus::file_copies()), "{path:?}");
    assert!(path.exists(), "the copy is there for Quick Look");
    assert_eq!(
        copy.name,
        cards[workbook]
            .name
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>()
    );

    session.focus_search_file_done();
    session.settle_focus_for_test().await;
    assert!(!path.exists(), "the copy is removed when the panel is gone");
    session.shutdown();
}

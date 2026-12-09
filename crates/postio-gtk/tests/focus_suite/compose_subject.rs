use crate::support::{self, Fixture};

async fn composing(
    subject: &str,
) -> (
    postio_gtk::window::FocusWindow,
    postio_widgets::composer::Composer,
) {
    let fixture = Fixture::empty().await;
    let connection = fixture.database.connect().await.expect("a connection");
    postio_storage::test_support::mailbox(&connection, &fixture.account, "Drafts").await;
    drop(connection);
    fixture.file_from_ada("Budget", "Numbers.", 5).await;
    let (window, _client) = fixture.open().await;
    assert!(
        crate::settle_until(async || window.composer().is_some()).await,
        "Focus mounted no composer"
    );
    support::keys(&window, &["c"]);
    assert!(
        crate::settle_until(async || window.compose_dialog().is_some()).await,
        "c opened no composer"
    );
    let composer = window.composer().expect("the composer");
    composer.test_set_subject(subject);
    (window, composer)
}

pub fn a_suggested_subject_stays_outside_the_draft_until_tab_and_tab_is_one_undo_step() {
    crate::gtk_case(async {
        let (window, composer) = composing("Draft").await;

        composer.suggest_subject("Slides for Thursday", "a-small-model");

        assert_eq!(
            composer.test_subject(),
            "Draft",
            "the field is the person's"
        );
        assert_eq!(composer.draft().subject, "Draft", "so is the draft");
        assert_eq!(
            composer.test_subject_suggestion().as_deref(),
            Some("Slides for Thursday")
        );
        assert_eq!(
            composer.test_subject_hint(),
            "Suggestion from a-small-model \u{b7} Tab use \u{b7} Esc dismiss"
        );

        assert!(support::deliver(&window, "Tab"));
        assert_eq!(composer.test_subject(), "Slides for Thursday");
        assert_eq!(
            composer.test_subject_suggestion(),
            None,
            "taken, so no longer offered"
        );

        assert!(support::deliver_with(
            &window,
            "z",
            gtk::gdk::ModifierType::CONTROL_MASK
        ));
        assert_eq!(
            composer.test_subject(),
            "Draft",
            "one undo takes the whole suggestion back"
        );
    });
}

pub fn escape_dismisses_a_suggested_subject_and_leaves_the_composer_open() {
    crate::gtk_case(async {
        let (window, composer) = composing("").await;
        composer.suggest_subject("Slides for Thursday", "a-small-model");

        assert!(support::deliver(&window, "Escape"));

        assert_eq!(composer.test_subject_suggestion(), None);
        assert_eq!(composer.test_subject(), "", "nothing was written");
        assert!(
            window.compose_dialog().is_some(),
            "the composer is still open"
        );
    });
}

pub fn a_suggestion_that_the_person_types_over_is_no_longer_offered() {
    crate::gtk_case(async {
        let (_window, composer) = composing("").await;
        composer.suggest_subject("Slides for Thursday", "a-small-model");

        composer.test_set_subject("My own words");

        assert_eq!(composer.test_subject_suggestion(), None);
        assert_eq!(composer.test_subject(), "My own words");
    });
}

pub fn a_note_about_the_draft_is_a_quiet_line_that_goes_when_cleared_and_blocks_nothing() {
    crate::gtk_case(async {
        let (_window, composer) = composing("Slides").await;
        assert_eq!(composer.test_draft_note(), None, "nothing is said unasked");

        composer.note_draft(Some("Not yet answered: \u{201c}Can you come?\u{201d}"));
        assert_eq!(
            composer.test_draft_note().as_deref(),
            Some("Not yet answered: \u{201c}Can you come?\u{201d}")
        );
        assert_eq!(composer.draft().subject, "Slides", "a note edits nothing");

        composer.note_draft(None);
        assert_eq!(composer.test_draft_note(), None);
    });
}

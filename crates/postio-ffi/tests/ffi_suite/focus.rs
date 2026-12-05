use postio_ffi::{Session, SessionOptions};
use postio_model::Message;
use postio_storage::repository::{MessageRepository, StoredBody};
use postio_storage::test_support;
use std::time::{Duration, Instant};

async fn asked(question: &str) -> std::sync::Arc<Session> {
    asked_with(question, None).await
}

async fn asked_with(
    question: &str,
    marked: Option<postio_storage::repository::MarkerSource>,
) -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let blobs = postio_storage::BlobStore::open(scratch.path(), &test_support::blob_keys())
        .expect("a blob store");
    {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let mut message = Message::new(
            account.id,
            inbox,
            jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1),
        );
        message.subject = Some("Atlas Q3 budget".to_owned());
        message.date = Some(jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1));
        message.from = vec![postio_model::EmailAddress::new(
            Some("Ada"),
            "ada@example.com",
        )];
        message.to = vec![account.address.clone()];
        message.promoted = Some(postio_model::promoted::PromotedHeaders::default());
        let id = repository.create(&mut message).await.expect("a message");
        if let Some(source) = marked {
            postio_storage::repository::MarkerRepository::new(&connection)
                .insert(&postio_storage::repository::Marker {
                    message: id,
                    kind: postio_model::listing::MarkerKind::Todo,
                    source,
                    span: None,
                    excerpt: Some("Send the weir readings.".to_owned()),
                    starts_at: None,
                    ends_at: None,
                    due_at: None,
                    invite: None,
                    invite_state: None,
                    answer: None,
                    dismissed_at: None,
                })
                .await
                .expect("a marker");
        }
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(account.id);
        thread.subject = message.subject.clone();
        threads.create(&mut thread).await.expect("a thread");
        threads.add_message(thread.id, id).await.expect("threaded");
        repository
            .set_body(
                id,
                &StoredBody {
                    text: Some(question.to_owned()),
                    html: None,
                    headers: None,
                    headers_truncated: false,
                    encoding_problems: false,
                },
                postio_model::message::BodyState::Full,
            )
            .await
            .expect("the body is stored");
    }
    Session::open(SessionOptions::in_memory_with(database).with_blobs_for_test(blobs, scratch))
        .expect("a session")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_in_the_inbox_is_counted_as_needing_action() {
    let session = asked(
        "Hi,\n\nCan you approve these by Friday so finance can close the quarter?\n\nThanks,\nAda",
    )
    .await;
    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(10));
    let counts = loop {
        let counts = session.focus_counts().expect("the counts");
        if counts.has_action > 0 || Instant::now() > deadline {
            break counts;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(counts.conversations, 1, "{counts:?}");
    assert_eq!(
        counts.has_action, 1,
        "the question is marked, so Has action counts it: {counts:?}"
    );
    session.shutdown();
}

/// Scaled by `POSTIO_TEST_PATIENCE`: `secs` is a liveness bound. A wait whose length is the claim
/// uses [`heard_within`] (#2154).
pub(crate) async fn heard(
    session: &Session,
    secs: u64,
    wanted: impl FnMut(&postio_ffi::UiEvent) -> bool,
) -> bool {
    heard_within(
        session,
        postio_test_support::scaled(Duration::from_secs(secs)),
        wanted,
    )
    .await
}

/// Within exactly `deadline`, whatever the patience: for a wait that asserts something happened
/// sooner.
pub(crate) async fn heard_within(
    session: &Session,
    deadline: Duration,
    mut wanted: impl FnMut(&postio_ffi::UiEvent) -> bool,
) -> bool {
    tokio::time::timeout(deadline, async {
        while let Some(event) = session.next_event().await {
            if wanted(&event) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_inbox_fills_with_focus_rows_that_carry_their_marker() {
    let session = asked(
        "Hi,\n\nCan you approve these by Friday so finance can close the quarter?\n\nThanks,\nAda",
    )
    .await;
    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(10));
    while session.focus_counts().expect("counts").has_action == 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            postio_ffi::UiEvent::FocusListChanged { total: 1 }
        ))
        .await,
        "the list changes over to the inbox, one conversation long"
    );
    assert_eq!(session.focus_row_count(), 1);
    let first = session.focus_row_at(0);
    if first.is_none() {
        assert!(
            heard(&session, 10, |event| matches!(
                event,
                postio_ffi::UiEvent::FocusPageReady { page: 0 }
            ))
            .await,
            "the first page lands"
        );
    }
    let row = session
        .focus_row_at(0)
        .expect("the row, once its page landed");
    assert_eq!(row.subject, "Atlas Q3 budget");
    assert_eq!(row.sender, "Ada");
    assert!(row.unread, "unread is bold");
    let arrived = (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1))
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date();
    assert_eq!(
        row.day_heading,
        postio_ui::focus_row::day_heading(arrived, jiff::ZonedDateTime::now().date())
    );
    let marker = row.marker.expect("the question's marker line");
    assert_eq!(marker.chip, "Question");
    assert_eq!(
        marker.quote.as_deref(),
        Some("Can you approve these by Friday so finance can close the quarter?"),
        "quoted verbatim"
    );
    assert!(
        marker
            .actions
            .iter()
            .any(|action| action.command == "reply"),
        "a question is answered by Reply: {:?}",
        marker.actions
    );
    session.shutdown();
}

async fn marker_of_a_todo(
    source: postio_storage::repository::MarkerSource,
) -> postio_ffi::MarkerLineFfi {
    let session = asked_with("Please send the weir readings.", Some(source)).await;
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            postio_ffi::UiEvent::FocusListChanged { total: 1 }
        ))
        .await
    );
    if session.focus_row_at(0).is_none() {
        assert!(
            heard(&session, 10, |event| matches!(
                event,
                postio_ffi::UiEvent::FocusPageReady { page: 0 }
            ))
            .await
        );
    }
    let marker = session
        .focus_row_at(0)
        .and_then(|row| row.marker)
        .expect("the to-do's marker line");
    session.shutdown();
    marker
}

#[tokio::test(flavor = "multi_thread")]
async fn an_automated_senders_todo_is_spoken_and_drawn_as_automated() {
    let notice = marker_of_a_todo(postio_storage::repository::MarkerSource::Notice).await;
    assert_eq!(notice.chip, "To-do");
    assert!(notice.automated, "secondary ink, as on Linux (#2239)");
    assert_eq!(notice.spoken, "To-do from an automated sender");

    let asked = marker_of_a_todo(postio_storage::repository::MarkerSource::Detector).await;
    assert!(!asked.automated);
    assert_eq!(
        asked.spoken, "To-do",
        "a person's to-do is spoken as its chip"
    );
}

#[test]
fn the_strip_says_what_gtk_s_strip_says() {
    let session = Session::open(SessionOptions::in_memory().with_config_for_test(
        "[focus]\nfiltering = true\n\n[[focus.digests]]\nname = \"Newsletters\"\nqueries = [\"from:news@ledger.example\"]\ncadence = \"weekly\"\n",
    ))
    .expect("a session");
    let strip = session.focus_strip().expect("the strip");
    assert_eq!(strip.counts, "0");
    assert_eq!(strip.has_action, "Has action \u{b7} 0");
    assert_eq!(
        strip.filtered_today, None,
        "nothing filtered says nothing (C10)"
    );
    assert_eq!(strip.digest_rules.as_deref(), Some("1 digest rule"));
    session.shutdown();

    let session = Session::open(SessionOptions::in_memory()).expect("a session");
    assert_eq!(
        session.focus_strip().expect("the strip").digest_rules,
        None,
        "no rules, no count (C10)"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_strip_carries_its_unread_figure_as_a_number() {
    let session = inbox_of(&["Atlas budget", "Lunch"]).await;
    let strip = session.focus_strip().expect("the strip");
    let counts = session.focus_counts().expect("the counts");
    assert_eq!(counts.unread, 2, "{counts:?}");
    assert_eq!(strip.unread, counts.unread, "the number the words say");
    assert!(strip.counts.contains("2 unread"), "{}", strip.counts);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn notices_follow_the_sync_table_while_the_app_runs() {
    let directory = tempfile::tempdir().expect("a directory");
    let path = directory.path().join("config.toml");
    std::fs::write(&path, "[sync]\nbadge = false\n").expect("written");
    let session = Session::open(SessionOptions::in_memory().with_config_file_for_test(&path))
        .expect("a session");
    assert_eq!(
        session.notices(),
        postio_ffi::NoticesFfi {
            notify: true,
            badge: false,
            notify_roles: vec!["inbox".to_owned()]
        }
    );

    std::fs::write(&path, "[sync]\nnotify = false\n").expect("rewritten");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            postio_ffi::UiEvent::NoticesChanged
        ))
        .await,
        "the frontend is told, so the Dock repaints"
    );
    assert_eq!(
        session.notices(),
        postio_ffi::NoticesFfi {
            notify: false,
            badge: true,
            notify_roles: vec!["inbox".to_owned()]
        }
    );
    session.shutdown();
}

pub(crate) async fn inbox_of(subjects: &[&str]) -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        for (age, subject) in subjects.iter().enumerate() {
            let at = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(age as i64 + 1);
            let mut message = Message::new(account.id, inbox, at);
            message.subject = Some((*subject).to_owned());
            message.date = Some(at);
            message.from = vec![postio_model::EmailAddress::new(
                Some("Ada"),
                "ada@example.com",
            )];
            let id = repository.create(&mut message).await.expect("a message");
            let mut thread = postio_model::Thread::new(account.id);
            thread.subject = message.subject.clone();
            threads.create(&mut thread).await.expect("a thread");
            threads.add_message(thread.id, id).await.expect("threaded");
        }
    }
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

/// Mark read rather than archive: the fixture account has no archive folder.
#[tokio::test(flavor = "multi_thread")]
async fn list_keys_run_through_the_controller() {
    use postio_ffi::UiEvent;
    let session = inbox_of(&["First", "Second", "Third"]).await;
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusCursor { position: 0, .. }
        ))
        .await,
        "the list opens with the cursor on its first row (C30)"
    );

    session.invoke("toggle_selection");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusSelection { selected, .. } if selected.len() == 1
        ))
        .await,
        "x selects the cursor's row"
    );
    session.invoke("next_message");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusCursor { position: 1, .. }
        ))
        .await,
        "j moves the cursor"
    );
    assert_eq!(session.undo_description(), None, "nothing done yet");
    session.invoke("toggle_read");
    let mut toast = None;
    assert!(
        heard(&session, 10, |event| match event {
            UiEvent::FocusToast {
                text,
                undoable: true,
                ..
            } if !text.is_empty() => {
                toast = Some(text.clone());
                true
            }
            _ => false,
        })
        .await,
        "the host's words are the toast, and Undo can take it back"
    );
    assert_eq!(
        session.undo_description(),
        toast,
        "Edit > Undo names what the toast said"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn clicks_reach_the_controller() {
    use postio_ffi::UiEvent;
    let session = inbox_of(&["First", "Second", "Third", "Fourth"]).await;
    cursor_on_the_first_row(&session).await;

    session.focus_point(2);
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusCursor { position: 2, .. }
        ))
        .await,
        "a click puts the cursor on its row"
    );
    session.focus_pick(1, false);
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusSelection { selected, .. } if selected.len() == 1
        ))
        .await,
        "a Command-click takes its row in"
    );
    session.focus_pick(3, true);
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusSelection { selected, .. } if selected.len() == 3
        ))
        .await,
        "a Shift-click takes the rows from the anchor to it"
    );
    session.focus_at_top(true);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_platform_clock_reaches_the_controller_and_asks_for_a_redraw() {
    use postio_ffi::{HourCycleFfi, UiEvent};
    let session = inbox_of(&["First"]).await;
    cursor_on_the_first_row(&session).await;

    session.set_hour_cycle(HourCycleFfi::Twelve);
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusTimesChanged
        ))
        .await,
        "the Mac is told to redraw its times"
    );
    assert_eq!(
        postio_ui::times::hour_cycle(),
        postio_ui::times::HourCycle::Twelve
    );
    // Put back: the cycle is process-wide, and a case left on twelve rewrites its neighbours.
    postio_ui::times::set_hour_cycle(postio_ui::times::HourCycle::TwentyFour);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_open_message_is_the_controllers() {
    use postio_ffi::UiEvent;
    let session = inbox_of(&["First", "Second", "Third"]).await;
    cursor_on_the_first_row(&session).await;

    session.invoke("open_message");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusOpenMessage {
                index: 0,
                total: 3,
                ..
            }
        ))
        .await,
        "Return opens the first row's message"
    );
    session.focus_surface_opened(postio_ffi::SurfaceKindFfi::Message);
    session.invoke("find_in_message");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusReader {
                verb: postio_ffi::ReaderVerbFfi::FindInMessage
            }
        ))
        .await,
        "find is the message's"
    );
    session.invoke("next_message");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusOpenMessage { index: 1, .. }
        ))
        .await,
        "j steps the list and the message follows"
    );
    session.invoke("back");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusCloseSurface {
                kind: postio_ffi::SurfaceKindFfi::Message
            }
        ))
        .await,
        "Back closes the message"
    );
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusKeyboardHome
        ))
        .await,
        "and the keyboard goes home"
    );
    session.shutdown();
}

pub(crate) async fn cursor_on_the_first_row(session: &Session) {
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    assert!(
        heard(session, 10, |event| matches!(
            event,
            postio_ffi::UiEvent::FocusCursor { position: 0, .. }
        ))
        .await,
        "the inbox opened with the cursor on its first row"
    );
}

async fn a_thread_with_a_question() -> (std::sync::Arc<Session>, i64, i64) {
    use postio_model::EmailAddress;
    use postio_storage::repository::LabelRepository;

    let database = test_support::memory().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let blobs = postio_storage::BlobStore::open(scratch.path(), &test_support::blob_keys())
        .expect("a blob store");
    let (earlier, latest) = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(account.id);
        thread.subject = Some("Harbor API draft v3".to_owned());
        threads.create(&mut thread).await.expect("a thread");

        let at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(3);
        let mut first = Message::new(account.id, inbox, at);
        first.subject = Some("Harbor API draft v3".to_owned());
        first.date = Some(at);
        first.flags = [postio_model::Flag::Seen].into_iter().collect();
        first.from = vec![EmailAddress::new(Some("Grace Okafor"), "grace@example.com")];
        first.to = vec![account.address.clone()];
        let earlier = repository.create(&mut first).await.expect("a message");
        threads
            .add_message(thread.id, earlier)
            .await
            .expect("threaded");

        let at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1);
        let mut second = Message::new(account.id, inbox, at);
        second.subject = Some("Re: Harbor API draft v3".to_owned());
        second.date = Some(at);
        second.from = vec![EmailAddress::new(Some("Ada Moreno"), "ada@example.com")];
        second.to = vec![account.address.clone()];
        second.cc = vec![EmailAddress::new(Some("Grace Okafor"), "grace@example.com")];
        second.promoted = Some(postio_model::promoted::PromotedHeaders::default());
        let mut part = postio_model::Attachment::new(
            postio_model::MessageId::UNASSIGNED,
            "application/pdf",
            48_000,
        );
        part.filename = Some("draft-v3.pdf".to_owned());
        part.part_id = Some("2".to_owned());
        second.attachments = vec![part];
        let latest = repository.create(&mut second).await.expect("a message");
        threads
            .add_message(thread.id, latest)
            .await
            .expect("threaded");
        repository
            .set_body(
                latest,
                &StoredBody {
                    text: Some(
                        "Hi,\n\nCan you approve these by Friday so finance can close the quarter?\n\nThanks,\nAda"
                            .to_owned(),
                    ),
                    html: None,
                    headers: None,
                    headers_truncated: false,
                    encoding_problems: false,
                },
                postio_model::message::BodyState::Full,
            )
            .await
            .expect("the body is stored");

        let labels = LabelRepository::new(&connection);
        let mut label = postio_model::Label::new(account.id, "Harbor");
        let label = labels.create(&mut label).await.expect("a label");
        labels.attach(latest, label).await.expect("labelled");
        (earlier.get(), latest.get())
    };
    let session =
        Session::open(SessionOptions::in_memory_with(database).with_blobs_for_test(blobs, scratch))
            .expect("a session");
    (session, earlier, latest)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_message_window_s_chrome_is_composed_in_rust() {
    use postio_core::CommandId;
    use postio_ui::focus_dialog;

    let (session, earlier, latest) = a_thread_with_a_question().await;
    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(10));
    while session.focus_counts().expect("counts").has_action == 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    cursor_on_the_first_row(&session).await;
    if session.focus_row_at(0).is_none() {
        assert!(
            heard(&session, 10, |event| matches!(
                event,
                postio_ffi::UiEvent::FocusPageReady { page: 0 }
            ))
            .await,
            "the first page lands"
        );
    }
    assert_eq!(session.focus_row_at(0).map(|row| row.id), Some(latest));

    let view = session.focus_message_view(latest, 0, 1);
    assert_eq!(view.message, latest);
    assert_eq!(view.subject, "Re: Harbor API draft v3");
    assert_eq!(
        view.position,
        focus_dialog::position_line(0, 1, 1, 0, true, None),
        "the row's place; where it stands in its thread is the kicker's"
    );

    assert_eq!(
        view.labels
            .iter()
            .map(|pill| pill.name.as_str())
            .collect::<Vec<_>>(),
        ["Harbor"]
    );
    assert_eq!(view.add_label.command, CommandId::AddLabel.to_string());
    assert_eq!(view.add_label.label, focus_dialog::ADD_LABEL);

    let fields: Vec<&str> = view
        .fields
        .iter()
        .map(|field| field.field.as_str())
        .collect();
    assert_eq!(
        fields,
        [
            focus_dialog::FIELD_FROM,
            focus_dialog::FIELD_TO,
            focus_dialog::FIELD_CC
        ]
    );
    let from = &view.fields[0].people[0];
    assert_eq!(from.name.as_deref(), Some("Ada Moreno"));
    assert_eq!(from.address, "ada@example.com");
    assert_eq!(
        view.fields[2].people[0].name.as_deref(),
        Some("Grace Okafor")
    );
    assert!(!view.date.is_empty(), "the sender block is dated");

    let marker = view.marker.expect("the question's card");
    assert_eq!(marker.chip, "Question");
    assert_eq!(
        marker.quote.as_deref(),
        Some("Can you approve these by Friday so finance can close the quarter?")
    );
    assert_eq!(view.dismiss.command, CommandId::DismissMarker.to_string());
    assert_eq!(view.dismiss.label, focus_dialog::DISMISS);

    let commands: Vec<&str> = view
        .actions
        .iter()
        .map(|verb| verb.command.as_str())
        .collect();
    let expected: Vec<String> = focus_dialog::OPEN_TOOLBAR
        .iter()
        .filter(|verb| verb.command != CommandId::MoreActions)
        .map(|verb| verb.command.to_string())
        .collect();
    assert_eq!(commands, expected, "screen 04's row, in its order");
    let folded: Vec<String> = view
        .actions
        .iter()
        .filter(|verb| verb.folds)
        .map(|verb| verb.command.clone())
        .collect();
    assert_eq!(
        folded,
        focus_dialog::FOLDED.map(|command| command.to_string()),
        "Label, Move and Delete fold into More when narrow"
    );
    let more = view.more.expect("received mail has More");
    assert_eq!(more.command, CommandId::MoreActions.to_string());

    assert_eq!(view.attachments.len(), 1, "{:?}", view.attachments);
    assert_eq!(view.attachments[0].name, "draft-v3.pdf");
    assert_eq!(
        view.attachments[0].size,
        postio_ui::format::human_size(48_000)
    );

    // The card follows the message, not the place: a digest row above moves where the row draws.
    let elsewhere = session.focus_message_view(latest, 4, 9);
    assert!(
        elsewhere.marker.is_some(),
        "the marked message has its card wherever its row stands"
    );

    let stepped = session.focus_message_view(earlier, 0, 1);
    assert_eq!(
        stepped.position,
        focus_dialog::position_line(0, 1, 1, 0, true, None)
    );
    assert!(stepped.marker.is_none(), "the card is the marked message's");
    session.shutdown();
}

/// ⌫ on a Mac (AppKit reports `backspace`) deletes the cursor's conversation (#1795).
/// A Mac's binding, which the session resolves on every host (`postio_ffi::PLATFORM`).
#[tokio::test(flavor = "multi_thread")]
async fn the_macs_delete_key_deletes_the_cursors_row() {
    use postio_ffi::{KeyOutcomeFfi, ModifiersFfi, UiContext, UiEvent};
    let none = ModifiersFfi {
        control: false,
        option: false,
        shift: false,
        command: false,
    };
    let session = inbox_with_trash(&["First", "Second"]).await;
    cursor_on_the_first_row(&session).await;
    let outcome = session.key(None, Some("backspace"), none, UiContext::List, false);
    assert_eq!(
        outcome,
        KeyOutcomeFfi::Command {
            id: "delete".to_owned()
        },
        "⌫ is Delete on the Mac"
    );
    session.invoke("delete");
    let mut said = String::new();
    assert!(
        heard(&session, 10, |event| match event {
            UiEvent::FocusToast { text, .. } => {
                said = text.clone();
                true
            }
            _ => false,
        })
        .await,
        "the delete says what it did"
    );
    assert!(
        said.starts_with("Deleted") || said.contains("Trash"),
        "a delete, not a refusal: {said}"
    );
    session.shutdown();
}

/// Blanking every row and re-reading drew the whole list collapsing and growing back on every
/// delete.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_rereads_the_list_without_blanking_it() {
    use postio_ffi::UiEvent;
    let session = inbox_with_trash(&["First", "Second", "Third"]).await;
    cursor_on_the_first_row(&session).await;
    assert!(
        session.focus_row_at(0).is_some(),
        "the first page has landed"
    );

    session.invoke("delete");
    let mut blanked = Vec::new();
    let settled = heard(&session, 10, |event| {
        if matches!(
            event,
            UiEvent::FocusListChanged { .. } | UiEvent::FocusPageReady { .. }
        ) {
            let total = session.focus_row_count();
            if (0..total).any(|position| session.focus_row_at(position).is_none()) {
                blanked.push(format!("{event:?}"));
            }
        }
        matches!(event, UiEvent::FocusListChanged { total: 2 }) && session.focus_row_count() == 2
    })
    .await;
    assert!(settled, "the deleted row leaves the list");
    assert!(
        blanked.is_empty(),
        "no row on screen went blank while the list re-read: {blanked:?}"
    );
    session.shutdown();
}

async fn inbox_with_trash(subjects: &[&str]) -> std::sync::Arc<Session> {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let _trash = test_support::mailbox(&connection, &account, "Trash").await;
        let repository = MessageRepository::new(&connection);
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        for (age, subject) in subjects.iter().enumerate() {
            let at = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(age as i64 + 1);
            let mut message = Message::new(account.id, inbox, at);
            message.subject = Some((*subject).to_owned());
            message.date = Some(at);
            message.from = vec![postio_model::EmailAddress::new(
                Some("Ada"),
                "ada@example.com",
            )];
            let id = repository.create(&mut message).await.expect("a message");
            let mut thread = postio_model::Thread::new(account.id);
            thread.subject = message.subject.clone();
            threads.create(&mut thread).await.expect("a thread");
            threads.add_message(thread.id, id).await.expect("threaded");
        }
    }
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_and_the_open_message_carry_the_same_code_and_copy_words() {
    let database = test_support::memory().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let blobs = postio_storage::BlobStore::open(scratch.path(), &test_support::blob_keys())
        .expect("a blob store");
    let id = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        message.subject = Some("Your sign-in code".to_owned());
        message.from = vec![postio_model::EmailAddress::new(
            Some("Ada"),
            "ada@example.com",
        )];
        let id = repository.create(&mut message).await.expect("a message");
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(account.id);
        thread.subject = message.subject.clone();
        threads.create(&mut thread).await.expect("a thread");
        threads.add_message(thread.id, id).await.expect("threaded");
        repository
            .set_validation(id, Some("483920"), jiff::Timestamp::now())
            .await
            .expect("the code is stored");
        id
    };
    let session =
        Session::open(SessionOptions::in_memory_with(database).with_blobs_for_test(blobs, scratch))
            .expect("a session");
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(10));
    while session.focus_row_at(0).is_none() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let row = session.focus_row_at(0).expect("the row");
    assert_eq!(row.id, id.get());
    assert_eq!(row.validation_code.as_deref(), Some("483920"));
    assert_eq!(row.copy_code_label, "Copy code");
    assert_eq!(row.code_label, "Code");

    let view = session.focus_message_view(id.get(), 0, 1);
    assert_eq!(view.validation_code.as_deref(), Some("483920"));
    assert_eq!(view.copy_code_label, "Copy code");
    assert_eq!(view.code_label, "Code");
    assert_eq!(view.validation_code, row.validation_code);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_without_a_code_has_no_copy_words() {
    let database = test_support::memory().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let blobs = postio_storage::BlobStore::open(scratch.path(), &test_support::blob_keys())
        .expect("a blob store");
    let id = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        message.subject = Some("Lunch".to_owned());
        let id = repository.create(&mut message).await.expect("a message");
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(account.id);
        thread.subject = message.subject.clone();
        threads.create(&mut thread).await.expect("a thread");
        threads.add_message(thread.id, id).await.expect("threaded");
        id
    };
    let session =
        Session::open(SessionOptions::in_memory_with(database).with_blobs_for_test(blobs, scratch))
            .expect("a session");
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    let deadline = Instant::now() + postio_test_support::scaled(Duration::from_secs(10));
    while session.focus_row_at(0).is_none() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let row = session.focus_row_at(0).expect("the row");
    assert_eq!(row.validation_code, None);
    assert_eq!(row.copy_code_label, "Copy code");
    assert_eq!(row.code_label, "Code");
    let view = session.focus_message_view(id.get(), 0, 1);
    assert_eq!(view.validation_code, None);
    assert_eq!(view.code_label, "Code");
    session.shutdown();
}

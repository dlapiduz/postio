use postio_core::aim::{self, Aim, RowKind};
use postio_core::state::Selection;
use postio_ffi::RowFfi;
use postio_model::ids::MessageId;
use postio_ui::list::ListWindow;

fn window_of(rows: &[(MessageId, RowKind)]) -> ListWindow<RowFfi> {
    let mut window: ListWindow<RowFfi> = ListWindow::new();
    window.reset(rows.len() as u32);
    let delivered: Vec<RowFfi> = rows
        .iter()
        .map(|(id, kind)| {
            let (thread, is_thread) = match kind {
                RowKind::Thread(thread) => (Some(thread.get()), true),
                RowKind::Message => (None, false),
                RowKind::Missing => (None, false),
            };
            RowFfi {
                id: id.get(),
                thread,
                is_thread,
                ..sample_row()
            }
        })
        .collect();
    window.deliver(window.generation(), 0, delivered);
    window
}

fn sample_row() -> RowFfi {
    RowFfi {
        id: 0,
        thread: None,
        is_thread: false,
        from: None,
        from_address: None,
        initials: "?".to_string(),
        subject: None,
        preview: None,
        received_at: 0,
        seen: true,
        flagged: false,
        answered: false,
        send_state: None,
        has_attachments: false,
        thread_count: 1,
        participants: String::new(),
        validation_code: None,
        copy_code_label: "Copy code".to_string(),
    }
}

#[test]
fn the_ffi_aims_every_gesture_the_way_the_shared_table_says() {
    for case in aim::conformance_cases() {
        // A `Missing` row is named by the cursor and left out of the window.
        let held: Vec<(MessageId, RowKind)> = case
            .rows
            .iter()
            .filter(|(_, kind)| !matches!(kind, RowKind::Missing))
            .copied()
            .collect();
        let rows = window_of(&held);

        let aim = Aim {
            scope: None,
            selection: &case.selection,
            cursor: case.cursor,
            rows: &rows,
        };
        let command = aim::command_for(case.id, &aim);

        assert_eq!(
            command, case.expected,
            "{}: the FFI aimed {} at {command:?}, and the shared table says \
             {:?}",
            case.because, case.id, case.expected
        );
    }
}

/// A `RowFfi` reporting every row as a message would pass the loop if no case used a thread row.
#[test]
fn the_table_actually_distinguishes_a_conversation_row() {
    let thread_cases = aim::conformance_cases()
        .into_iter()
        .filter(|case| {
            case.rows
                .iter()
                .any(|(_, kind)| matches!(kind, RowKind::Thread(_)))
                && matches!(case.selection, Selection::These(ref marked) if marked.is_empty())
        })
        .count();
    assert!(
        thread_cases > 0,
        "no case aims at a conversation row with nothing marked, so this \
         suite would pass against a boundary that had lost the distinction"
    );
}

mod through_the_boundary {
    use postio_core::bridge::Bridge;
    use postio_core::dispatch::Dispatcher;
    use postio_core::state::SharedState;
    use postio_ffi::{FocusRowFfi, FocusScopeFfi, Session, SessionOptions};
    use postio_model::{Flag, Message};
    use postio_storage::repository::{MessageRepository, ThreadRepository};
    use postio_storage::test_support;

    async fn conversation() -> (std::sync::Arc<Session>, Vec<i64>, postio_storage::Store) {
        let database = test_support::memory().await;
        let members = {
            let connection = database.connect().await.expect("a connection");
            let (account, inbox) = test_support::account_with_inbox(&connection).await;
            let messages = MessageRepository::new(&connection);
            let threads = ThreadRepository::new(&connection);
            let mut thread = postio_model::Thread::new(account.id);
            threads.create(&mut thread).await.expect("a thread");
            let mut members = Vec::new();
            for _ in 0..2 {
                let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
                let id = messages.create(&mut message).await.expect("a message");
                threads
                    .add_message(thread.id, id)
                    .await
                    .expect("membership");
                members.push(id.get());
            }
            members
        };

        let state = SharedState::default();
        let bus = postio_session::actions::wire(
            Dispatcher::builder(),
            postio_session::actions::Actions::new(database.clone(), state),
        )
        .build();
        let (bridge, _replies) = Bridge::new(bus).expect("a runtime");
        // Leaked: the bridge must outlive the session.
        let bridge = Box::leak(Box::new(bridge));
        let session = Session::open(
            SessionOptions::in_memory_with(database.clone())
                .on_bridge(bridge.handle(), bridge.commands()),
        )
        .expect("a session over the seeded store");
        (session, members, database)
    }

    /// A cursor on a row nobody holds is `RowKind::Missing`, deliberately not guessed into a
    /// conversation (#468).
    async fn first_row(session: &Session) -> FocusRowFfi {
        session.open_focus(FocusScopeFfi::Inbox);
        // The cursor, not the row: a page's rows are readable before the controller places the
        // cursor, and a verb sent between the two aims at nothing.
        assert!(
            crate::focus::heard(session, 10, |event| matches!(
                event,
                postio_ffi::UiEvent::FocusCursor { position: 0, .. }
            ))
            .await,
            "Focus's cursor never reached its first row"
        );
        session.focus_row_at(0).expect("Focus's first row landed")
    }

    async fn is_seen(database: &postio_storage::Store, message: i64) -> bool {
        let connection = database.connect().await.expect("a connection");
        MessageRepository::new(&connection)
            .get(postio_model::ids::MessageId::new(message))
            .await
            .expect("a read")
            .expect("the message is still there")
            .flags
            .contains(&Flag::Seen)
    }

    async fn is_flagged(database: &postio_storage::Store, message: i64) -> bool {
        let connection = database.connect().await.expect("a connection");
        MessageRepository::new(&connection)
            .get(postio_model::ids::MessageId::new(message))
            .await
            .expect("a read")
            .expect("the message is still there")
            .flags
            .contains(&Flag::Flagged)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn flagging_a_conversation_row_flags_its_latest_message_only() {
        // On a collapsed row flag acts on the latest message, archive and label on the whole thread
        // (spec 013).
        let (session, members, database) = conversation().await;
        let row = first_row(&session).await;
        assert!(
            row.thread.is_some(),
            "the fixture's inbox row should stand for the conversation, or \
             this test is not about aiming at one"
        );
        let latest = row.id;
        assert!(
            members.contains(&latest),
            "the row draws one of the conversation's messages"
        );

        session.invoke("flag");

        let flagged = tokio::time::timeout(
            postio_test_support::scaled(std::time::Duration::from_secs(5)),
            async {
                loop {
                    if is_flagged(&database, latest).await {
                        return true;
                    }
                    if session.next_event().await.is_none() {
                        return is_flagged(&database, latest).await;
                    }
                }
            },
        )
        .await
        .unwrap_or(false);
        assert!(flagged, "flag on the row never reached its latest message");
        for id in members.iter().filter(|id| **id != latest) {
            assert!(
                !is_flagged(&database, *id).await,
                "flag on a collapsed row reached message {id} as well as the \
                 latest: it aimed at the whole thread, which D2 keeps for \
                 archive, label and the other thread verbs"
            );
        }
        session.shutdown();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_id_this_build_does_not_know_is_ignored_rather_than_fatal() {
        // Arrives from another process; a panic on a typo would crash Swift.
        let (session, _members, _database) = conversation().await;
        session.invoke("no_such_command");
        session.invoke("");
        assert!(session.is_open(), "an unknown id took the session down");
        session.shutdown();
    }

    /// No bus supplied, the shape every real Postio runs in; the cases above use `actions::wire`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_that_was_given_no_bus_still_runs_its_verbs() {
        // `MarkReadOnDwell` fired into a bus whose handler dropped it, as did every verb but cursor
        // and selection.
        let database = test_support::memory().await;
        let message = {
            let connection = database.connect().await.expect("a connection");
            let (account, inbox) = test_support::account_with_inbox(&connection).await;
            let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
            let id = MessageRepository::new(&connection)
                .create(&mut message)
                .await
                .expect("a message")
                .get();
            let threads = ThreadRepository::new(&connection);
            let mut thread = postio_model::Thread::new(account.id);
            threads.create(&mut thread).await.expect("a thread");
            threads
                .add_message(thread.id, postio_model::ids::MessageId::new(id))
                .await
                .expect("membership");
            id
        };

        // No `on_bridge`, as `SessionOptions::at_default_path` (what `openAt` uses) supplies none.
        let session = Session::open(SessionOptions::in_memory_with(database.clone()))
            .expect("a session over the seeded store");
        let row = first_row(&session).await;

        session.mark_read_on_dwell(row.id);

        let read = tokio::time::timeout(
            postio_test_support::scaled(std::time::Duration::from_secs(5)),
            async {
                loop {
                    if is_seen(&database, message).await {
                        return true;
                    }
                    if session.next_event().await.is_none() {
                        return is_seen(&database, message).await;
                    }
                }
            },
        )
        .await
        .unwrap_or(false);
        assert!(
            read,
            "the verb reached a bus that dropped it: a session that builds its \
             own bus has to build a working one, because that is the only kind \
             the application ever has"
        );
        session.shutdown();
    }
}

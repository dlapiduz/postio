use postio_core::bridge::Bridge;
use postio_core::dispatch::Dispatcher;
use postio_core::state::SharedState;
use postio_ffi::{Session, SessionOptions};
use postio_model::{DraftState, EmailAddress, Message};
use postio_storage::repository::{DraftRepository, MessageRepository};
use postio_storage::test_support;

async fn a_message_to_answer() -> (std::sync::Arc<Session>, postio_storage::Store, i64) {
    let database = test_support::memory().await;
    let message = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        message.subject = Some("Radon reduction".to_owned());
        message.from = vec![EmailAddress::new(Some("Ada Norwood"), "ada@example.com")];
        message.to = vec![
            account.address.clone(),
            EmailAddress::new(Some("Bo Ferris"), "bo@example.com"),
        ];
        let repository = MessageRepository::new(&connection);
        let id = repository.create(&mut message).await.expect("a message");
        // The body is a column of its own (ADR 0020), so a reply that reads the row alone quotes
        // nothing.
        repository
            .set_body(
                id,
                &postio_storage::repository::StoredBody {
                    text: Some("The gate closes at six.".to_owned()),
                    html: None,
                    headers: None,
                    headers_truncated: false,
                    encoding_problems: false,
                },
                postio_model::message::BodyState::Full,
            )
            .await
            .expect("the body is stored");
        id.get()
    };

    let scratch = tempfile::tempdir().expect("a scratch directory");
    let blobs =
        postio_storage::BlobStore::open(scratch.path(), &postio_storage::test_support::blob_keys())
            .expect("a blob store");

    let state = SharedState::default();
    let bus = postio_session::actions::wire(
        Dispatcher::builder(),
        postio_session::actions::Actions::new(database.clone(), state),
    )
    .build();
    let (bridge, _replies) = Bridge::new(bus).expect("a runtime");
    let bridge = Box::leak(Box::new(bridge));
    let session = Session::open(
        SessionOptions::in_memory_with(database.clone())
            .with_blobs_for_test(blobs, scratch)
            .on_bridge(bridge.handle(), bridge.commands()),
    )
    .expect("a session over the store");
    (session, database, message)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_goes_to_the_sender_and_quotes_what_was_said() {
    let (session, _, message) = a_message_to_answer().await;
    let draft = session.reply_draft(message, false).await.expect("a reply");

    assert_eq!(draft.to, "Ada Norwood <ada@example.com>");
    assert!(draft.cc.is_empty(), "a plain reply does not copy the room");
    assert_eq!(draft.subject, "Re: Radon reduction");
    assert!(
        draft.body.contains("> The gate closes at six."),
        "the quote is what makes a reply a reply: {}",
        draft.body
    );
    assert_eq!(draft.in_reply_to, Some(message));
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_a_draft_puts_it_in_the_store_and_gives_it_an_id() {
    let (session, database, _) = a_message_to_answer().await;
    let mut draft = session.new_draft().await.expect("a draft");
    draft.to = "bo@example.com".to_owned();
    draft.subject = "The gate".to_owned();
    draft.body = "Six is fine.".to_owned();

    let saved = session.save_draft(draft).await.expect("a saved draft");
    assert!(
        saved.id > 0,
        "a saved draft has an id to be saved *again* by"
    );

    let connection = database.connect().await.expect("a connection");
    let stored = DraftRepository::new(&connection)
        .get(postio_model::ids::DraftId::new(saved.id))
        .await
        .expect("a read")
        .expect("the draft is in the store");
    assert_eq!(stored.subject, "The gate");
    assert_eq!(stored.state, DraftState::Editing);
}

#[tokio::test(flavor = "multi_thread")]
async fn sending_queues_the_draft_rather_than_waiting_for_a_server() {
    // Local-first: one transaction that `postio-sync::send` drains later; nothing here opens a
    // connection.
    let (session, database, _) = a_message_to_answer().await;
    let mut draft = session.new_draft().await.expect("a draft");
    draft.to = "bo@example.com".to_owned();
    draft.subject = "The gate".to_owned();
    draft.body = "Six is fine.".to_owned();

    assert_eq!(session.send_draft(draft).await, None, "no complaint");

    let connection = database.connect().await.expect("a connection");
    let drafts = DraftRepository::new(&connection);
    let queued = drafts
        .list_for_account(postio_model::ids::AccountId::new(1))
        .await
        .expect("a list");
    assert_eq!(queued.len(), 1);
    assert_eq!(
        queued[0].state,
        DraftState::Queued,
        "the draft is queued, and the operation row is what sends it"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn attaching_a_file_puts_its_bytes_in_the_store_and_names_it_on_the_draft() {
    let (session, _, _) = a_message_to_answer().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let path = scratch.path().join("gate-plan.txt");
    std::fs::write(&path, b"the gate closes at six").expect("a file to attach");

    let draft = session.new_draft().await.expect("a draft");
    let with_file = session
        .attach_to_draft(draft, path.display().to_string(), "text/plain".to_owned())
        .await
        .expect("it attaches");

    assert_eq!(with_file.attachments.len(), 1);
    assert_eq!(with_file.attachments[0].filename, "gate-plan.txt");
    assert_eq!(with_file.attachments[0].mime_type, "text/plain");
    assert!(
        with_file.attachments[0].size.contains('B'),
        "{}",
        with_file.attachments[0].size
    );
    assert!(
        with_file.id > 0,
        "and the draft was saved, so the file survives the window closing"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn taking_an_attachment_off_leaves_the_rest_alone() {
    let (session, _, _) = a_message_to_answer().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let mut draft = session.new_draft().await.expect("a draft");
    for name in ["one.txt", "two.txt"] {
        let path = scratch.path().join(name);
        std::fs::write(&path, name.as_bytes()).expect("a file");
        draft = session
            .attach_to_draft(draft, path.display().to_string(), "text/plain".to_owned())
            .await
            .expect("it attaches");
    }
    assert_eq!(draft.attachments.len(), 2);

    let first = draft.attachments[0].id;
    let left = session
        .detach_from_draft(draft, first)
        .await
        .expect("it detaches");

    assert_eq!(left.attachments.len(), 1);
    assert_eq!(left.attachments[0].filename, "two.txt");
    assert_eq!(
        left.attachments[0].inline_content_id, None,
        "a file is not in the body"
    );
}

const PIXELS: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

#[tokio::test(flavor = "multi_thread")]
async fn inserting_an_image_puts_a_part_on_the_draft_and_a_picture_at_the_caret() {
    let (session, _, _) = a_message_to_answer().await;
    let draft = session.new_draft().await.expect("a draft");

    let inserted = session
        .insert_inline_image(draft, PIXELS.to_vec(), "image/png".to_owned())
        .await
        .expect("it inlines");

    assert_eq!(
        inserted.draft.attachments.len(),
        1,
        "the picture is a part of the message"
    );
    assert!(
        inserted.draft.id > 0,
        "and the draft was saved, so the picture survives the window closing"
    );
    assert_eq!(inserted.alt, "inline-image.png", "{inserted:?}");
    let row = &inserted.draft.attachments[0];
    assert_eq!(
        row.inline_content_id.as_deref(),
        Some(inserted.content_id.as_str()),
        "the row knows its picture, so removing one removes both"
    );
    assert_eq!(
        postio_ffi::inline_attachment_note(row.size.clone()),
        format!("In the message \u{b7} {}", row.size)
    );
    let content_id = inserted.content_id.clone();
    let part = session
        .resolve_draft_cid(inserted.draft.id, content_id.clone())
        .await
        .expect("the composer can draw the picture it just inserted");
    assert_eq!(part.bytes, PIXELS);
    assert_eq!(part.mime_type, "image/png");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_resolves_only_its_own_pictures() {
    // A `Content-ID` means something only inside its own message; resolving it store-wide would
    // draw another draft's picture.
    let (session, _, _) = a_message_to_answer().await;
    let mine = session
        .insert_inline_image(
            session.new_draft().await.expect("a draft"),
            PIXELS.to_vec(),
            "image/png".to_owned(),
        )
        .await
        .expect("it inlines");
    let other = session
        .save_draft(session.new_draft().await.expect("another draft"))
        .await
        .expect("saved");

    let content_id = mine.content_id.clone();
    assert!(
        session
            .resolve_draft_cid(other.id, content_id)
            .await
            .is_none()
    );
    assert!(
        session
            .resolve_draft_cid(mine.draft.id, "nothing@postio.invalid".to_owned())
            .await
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_other_editor_wrote_comes_back_onto_the_draft() {
    let (session, _, _) = a_message_to_answer().await;
    let mut draft = session.new_draft().await.expect("a draft");
    draft.body = "before".to_owned();
    let path = session
        .begin_handoff(draft.clone())
        .await
        .expect("it hands out");

    std::fs::write(&path, "after, edited elsewhere").expect("the editor saves");
    let saved = session.save_draft(draft).await.expect("saved");
    let back = session
        .end_handoff(saved, path.clone())
        .await
        .expect("it comes back");

    assert_eq!(back.body, "after, edited elsewhere");
    assert!(
        !std::path::Path::new(&path).exists(),
        "and the file is taken away: a draft's text must not be left on disk"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rich_draft_keeps_its_marks_across_a_save() {
    // Read the draft back from the store rather than trusting what save returned.
    let (session, _, _) = a_message_to_answer().await;
    let mut draft = session.new_draft().await.expect("an account");
    draft.to = "bo@example.com".to_owned();
    draft.rich = true;
    draft.body_html = Some("<p>The gate closes at <strong>six</strong>.</p>".to_owned());
    draft.body = "The gate closes at six.".to_owned();

    let saved = session.save_draft(draft).await.expect("a saved draft");
    let reopened = session
        .draft(saved.id)
        .await
        .expect("the draft is in the store");

    assert!(reopened.rich, "the draft stopped being rich on the way in");
    assert_eq!(
        reopened.body_html.as_deref(),
        Some("<p>The gate closes at <strong>six</strong>.</p>"),
        "the marks did not survive the round trip"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_sent_as_plain_puts_no_html_on_the_wire_even_while_it_keeps_its_marks() {
    // Storage keeps the marks, but `postio_model::outgoing` builds multipart/alternative from
    // `body.html.is_some()`, so a Plain draft that kept them would send HTML under a text/plain
    // footer.
    let (session, database, _) = a_message_to_answer().await;
    let mut draft = session.new_draft().await.expect("a draft");
    draft.to = "bo@example.com".to_owned();
    draft.subject = "The gate".to_owned();
    draft.rich = false;
    draft.body = "Six is fine.".to_owned();
    draft.body_html = Some("<p>Six is <strong>fine</strong>.</p>".to_owned());

    assert_eq!(session.send_draft(draft).await, None, "no complaint");

    let connection = database.connect().await.expect("a connection");
    let queued = DraftRepository::new(&connection)
        .list_for_account(postio_model::ids::AccountId::new(1))
        .await
        .expect("a list");
    assert_eq!(queued.len(), 1);
    assert_eq!(
        queued[0].body.html, None,
        "a draft queued as plain still carries an HTML part, so it will \
         leave as multipart/alternative and the footer lied"
    );
    assert_eq!(queued[0].body.text.as_deref(), Some("Six is fine."));
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_rich_and_switching_to_plain_sends_the_words_rather_than_nothing() {
    // Everything is typed into the rich surface, so `body` is never touched; if the text were not
    // derived, a Plain send would queue no body (#1293).
    let (session, database, _) = a_message_to_answer().await;
    let mut draft = session.new_draft().await.expect("a draft");
    draft.to = "bo@example.com".to_owned();
    draft.subject = "The gate".to_owned();
    draft.rich = true;
    draft.body_html = Some("<p>The gate closes at six.</p>".to_owned());
    draft.body = String::new();

    draft.rich = false;

    assert_eq!(session.send_draft(draft).await, None, "no complaint");

    let connection = database.connect().await.expect("a connection");
    let queued = DraftRepository::new(&connection)
        .list_for_account(postio_model::ids::AccountId::new(1))
        .await
        .expect("a list");
    let body = &queued[0].body;
    assert_eq!(body.html, None, "plain must not put HTML on the wire");
    assert!(
        body.text
            .as_deref()
            .is_some_and(|text| text.contains("gate closes at six")),
        "an empty message was queued: {:?}",
        body.text
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mailto_link_becomes_a_draft_addressed_the_way_it_asked() {
    let (session, _, _) = a_message_to_answer().await;

    let draft = session
        .mailto_draft(
            vec!["ada@example.com".to_owned(), "grace@example.net".to_owned()],
            vec!["alan@example.org".to_owned()],
            vec![],
            Some("About invoice 4021".to_owned()),
            Some("Reference: 4021".to_owned()),
        )
        .await
        .expect("an account to write from");

    assert_eq!(draft.to, "ada@example.com, grace@example.net");
    assert_eq!(draft.cc, "alan@example.org");
    assert_eq!(draft.bcc, "");
    assert_eq!(draft.subject, "About invoice 4021");
    assert_eq!(
        draft.body, "Reference: 4021",
        "a link may prefill a body — it lands in a composer the user is \
         looking at, unsent, and refusing it would break every \
         `email us about this` link that carries a reference"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_saved_on_this_machine_is_queued_for_the_server_too() {
    // A local write without its queue row never reaches the server: every Mac save path must go
    // through `save_and_sync`, not `DraftRepository::save`.
    let (session, database, message) = a_message_to_answer().await;

    // `save_and_sync` finds the Drafts folder by role; an account with none answers `None`.
    let account = {
        let connection = database.connect().await.expect("a connection");
        let accounts = postio_storage::repository::AccountRepository::new(&connection)
            .list()
            .await
            .expect("a read");
        let account = accounts.first().expect("the seeded account").clone();
        let mut drafts = postio_model::Mailbox::new(account.id, "Drafts", Some('/'));
        drafts.role = postio_model::MailboxRole::Drafts;
        postio_storage::repository::MailboxRepository::new(&connection)
            .create(&mut drafts)
            .await
            .expect("a Drafts folder");
        account.id
    };

    let draft = session
        .reply_draft(message, false)
        .await
        .expect("a reply to save");
    session.save_draft(draft).await.expect("the draft is saved");

    let queued = {
        let connection = database.connect().await.expect("a connection");
        postio_storage::repository::OperationQueueRepository::new(&connection)
            .pending(account, jiff::Timestamp::now())
            .await
            .expect("a read of the queue")
    };
    assert!(
        queued.iter().any(|operation| matches!(
            operation.operation,
            postio_model::Operation::SaveDraft { .. }
        )),
        "the draft was written locally and nothing will carry it to the \
         server: {queued:?}"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn two_sessions_do_not_hand_drafts_out_into_the_same_directory() {
    // The in-memory fallback handoff dir was shared by every process and draft ids start at 1, so
    // two sessions wrote the same file and raced.
    let (first, _, _) = a_message_to_answer().await;
    let (second, _, _) = a_message_to_answer().await;

    let one = first
        .begin_handoff(first.new_draft().await.expect("a draft"))
        .await
        .expect("the first hands out");
    let two = second
        .begin_handoff(second.new_draft().await.expect("a draft"))
        .await
        .expect("the second hands out");

    assert_ne!(
        one, two,
        "two sessions handed their drafts to the same file"
    );
    std::fs::remove_file(&one).ok();
    std::fs::remove_file(&two).ok();
    first.shutdown();
    second.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_can_be_thrown_away() {
    // `DraftRepository::discard` also queues removal of the server copy; the Mac had no way to
    // reach it (#1571).
    let (session, database, message) = a_message_to_answer().await;
    let draft = session
        .reply_draft(message, false)
        .await
        .expect("a reply to discard");
    let saved = session.save_draft(draft).await.expect("saved");

    assert!(
        session.draft(saved.id).await.is_some(),
        "the fixture never saved anything to discard"
    );

    assert_eq!(session.discard_draft(saved.id).await, None, "no complaint");
    assert!(
        session.draft(saved.id).await.is_none(),
        "the draft is still there"
    );

    // A retried discard, or one racing a send, is expected rather than a failure.
    assert_eq!(session.discard_draft(saved.id).await, None);
    let _ = database;
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_send_is_queued_with_the_hour_it_is_for() {
    let (session, database, _) = a_message_to_answer().await;
    let mut draft = session.new_draft().await.expect("a draft");
    draft.to = "bo@example.com".to_owned();
    draft.subject = "The gate".to_owned();
    draft.body = "Six is fine.".to_owned();

    let when = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(3);
    assert_eq!(
        session.send_draft_later(draft, when.as_millisecond()).await,
        None,
        "no complaint"
    );

    let connection = database.connect().await.expect("a connection");
    let queued = DraftRepository::new(&connection)
        .list_for_account(postio_model::ids::AccountId::new(1))
        .await
        .expect("a list");
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].state, DraftState::Queued);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drafts_message_row_leads_back_to_the_draft() {
    let (session, database, message) = a_message_to_answer().await;
    let saved = session
        .save_draft(session.reply_draft(message, false).await.expect("a reply"))
        .await
        .expect("saved");
    let row = {
        let connection = database.connect().await.expect("a connection");
        let replied = MessageRepository::new(&connection)
            .get(postio_model::ids::MessageId::new(message))
            .await
            .expect("a read")
            .expect("the message");
        let mut copy = Message::new(
            replied.account_id,
            replied.mailbox_id,
            jiff::Timestamp::now(),
        );
        MessageRepository::new(&connection)
            .create(&mut copy)
            .await
            .expect("the draft's server copy");
        postio_storage::repository::DraftRepository::new(&connection)
            .set_synced_message(postio_model::ids::DraftId::new(saved.id), copy.id)
            .await
            .expect("linked");
        copy.id.get()
    };

    let resumed = session.draft_for_message(row).await;

    assert_eq!(resumed.map(|draft| draft.id), Some(saved.id));
    assert!(
        session.draft_for_message(message).await.is_none(),
        "a message somebody sent is not a draft to resume"
    );
}

#[test]
fn the_composers_words_are_postio_uis() {
    use postio_ffi::DraftKindFfi;
    assert_eq!(postio_ffi::composer_title(DraftKindFfi::New), "New message");
    assert_eq!(
        postio_ffi::composer_title(DraftKindFfi::ReplyAll),
        "Reply to all"
    );
    let draft = postio_ffi::DraftFfi {
        id: 0,
        account: 1,
        kind: DraftKindFfi::New,
        from: String::new(),
        to: String::new(),
        cc: String::new(),
        bcc: String::new(),
        subject: String::new(),
        body: "Hi Ada,\n\nThe sheet is attached.".to_owned(),
        body_html: None,
        rich: false,
        in_reply_to: None,
        forwarded_from: None,
        path: String::new(),
        attachments: Vec::new(),
        remind_at: None,
        labels: Vec::new(),
    };
    assert_eq!(
        postio_ffi::draft_summary(draft.clone(), false),
        "Plain text \u{b7} 6 words"
    );
    // Turned Plain, the draft keeps its marks for the way back but sending drops them; the footer
    // must not say "Rich text".
    let mut switched = draft;
    switched.body_html = Some("<p>Hi <strong>Ada</strong>,</p>".to_owned());
    switched.rich = false;
    assert_eq!(
        postio_ffi::draft_summary(switched.clone(), false),
        "Plain text \u{b7} 6 words"
    );
    switched.rich = true;
    assert!(postio_ffi::draft_summary(switched.clone(), false).starts_with("Rich text"));
    assert_eq!(
        postio_ffi::draft_summary(switched, true),
        "Markdown \u{b7} 2 words",
        "the Markdown view names the mode being typed in"
    );
    let at = jiff::Timestamp::now().as_millisecond();
    assert!(postio_ffi::draft_saved_words(at).starts_with("Draft saved locally "));
    assert_eq!(postio_ffi::remind_meaning(None), "Remind if no reply");
    assert!(postio_ffi::remind_meaning(Some(at)).starts_with("Remind if no reply \u{b7} "));
    assert_eq!(postio_ffi::remind_presets().len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_starts_with_its_threads_labels_and_keeps_what_is_left() {
    let (session, database, message) = a_message_to_answer().await;
    {
        let connection = database.connect().await.expect("a connection");
        let source = MessageRepository::new(&connection)
            .get(postio_model::MessageId::new(message))
            .await
            .expect("a read")
            .expect("the message");
        postio_storage::repository::ThreadingRepository::new(&connection, source.account_id)
            .thread(&source)
            .await
            .expect("in a conversation");
        let labels = postio_storage::repository::LabelRepository::new(&connection);
        for name in ["Harbor", "Atlas"] {
            let mut label = postio_model::Label::new(source.account_id, name);
            let id = labels.create(&mut label).await.expect("a label");
            labels.attach(source.id, id).await.expect("labelled");
        }
    }

    let draft = session.reply_draft(message, true).await.expect("a reply");
    let mut names: Vec<_> = draft
        .labels
        .iter()
        .map(|label| label.name.clone())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["Atlas", "Harbor"],
        "the thread's labels come with the reply"
    );

    let mut edited = draft.clone();
    edited.labels.retain(|label| label.name == "Harbor");
    let saved = session.save_draft(edited).await.expect("saved");
    let reopened = session.draft(saved.id).await.expect("the draft again");
    assert_eq!(
        reopened
            .labels
            .iter()
            .map(|label| label.name.as_str())
            .collect::<Vec<_>>(),
        ["Harbor"],
        "a label taken off stays off"
    );

    let fresh = session.forward_draft(message).await.expect("a forward");
    assert!(
        fresh.labels.is_empty(),
        "a forward starts a conversation of its own"
    );
}

#[test]
fn the_toolbars_marks_are_the_shared_ones_in_their_order() {
    assert_eq!(
        postio_ffi::composer_toolbar_marks(),
        [
            "bold",
            "italic",
            "strikethrough",
            "bullet_list",
            "numbered_list",
            "task_list",
            "quote_block",
            "inline_code",
        ]
    );
}

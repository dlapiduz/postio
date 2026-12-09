use postio_storage::repository::{MessageRepository, StorageFootprint};
use postio_storage::sql::bind;
use postio_storage::test_support;

fn message(
    mailbox: postio_model::MailboxId,
    account: postio_model::AccountId,
    uid: u32,
) -> postio_model::Message {
    let mut message = postio_model::Message::new(
        account,
        mailbox,
        jiff::civil::datetime(2026, 3, 1, 9, 0, uid as i8, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp(),
    );
    message.server.uid = Some(postio_model::Uid::new(uid));
    message.server.uid_validity = Some(postio_model::UidValidity::new(1));
    message.sync.body_state = postio_model::BodyState::HeadersOnly;
    message
}

#[tokio::test]
async fn the_footprint_is_known_from_headers_alone() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let messages = MessageRepository::new(&connection);

    let mut plain = message(inbox, account.id, 1);
    plain.size = 2_000;
    messages.create(&mut plain).await.expect("create");

    let mut with_payload = message(inbox, account.id, 2);
    with_payload.size = 1_000_000;
    with_payload.attachments = vec![{
        let mut attachment = postio_model::Attachment::new(
            postio_model::MessageId::UNASSIGNED,
            "application/pdf",
            990_000,
        );
        attachment.filename = Some("statement.pdf".to_owned());
        attachment.part_id = Some("2".to_owned());
        attachment
    }];
    messages.create(&mut with_payload).await.expect("create");

    let footprint = messages.footprint(account.id).await.expect("footprint");

    assert_eq!(footprint.messages, 2);
    assert_eq!(footprint.total_bytes, 1_002_000);
    assert_eq!(footprint.attachment_bytes, 990_000);
    assert_eq!(footprint.text_bytes(), 12_000);
    assert_eq!(footprint.local_bytes, 0, "nothing is downloaded yet");
}

#[tokio::test]
async fn an_account_with_no_mail_has_an_empty_footprint() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, _inbox) = test_support::account_with_inbox(&connection).await;

    let footprint = MessageRepository::new(&connection)
        .footprint(account.id)
        .await
        .expect("footprint");

    assert_eq!(footprint, StorageFootprint::default());
    assert!(footprint.is_empty());
}

#[tokio::test]
async fn a_footprint_is_a_lower_bound_until_every_folder_has_synced_headers() {
    // Complete means every selectable mailbox has a `last_full_sync_at`; until then the total
    // climbs, so the surface must say "over 1.4 GB".
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let messages = MessageRepository::new(&connection);

    let mut message = message(inbox, account.id, 1);
    message.size = 2_000;
    messages.create(&mut message).await.expect("create");

    let footprint = messages.footprint(account.id).await.expect("footprint");
    assert!(
        !footprint.complete,
        "no folder has finished a header pass, so this is a floor"
    );

    connection
        .execute(
            "INSERT INTO sync_state (mailbox_id, account_id, uid_validity, last_full_sync_at)
             VALUES (?1, ?2, 1, 1000)
             ON CONFLICT (mailbox_id) DO UPDATE SET last_full_sync_at = 1000",
            bind![inbox.get(), account.id.get()],
        )
        .await
        .expect("record a completed header pass");

    let footprint = messages.footprint(account.id).await.expect("footprint");
    assert!(footprint.complete, "now the total is a total");
}

#[tokio::test]
async fn local_bytes_count_only_what_is_actually_downloaded() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let messages = MessageRepository::new(&connection);

    let mut message = message(inbox, account.id, 1);
    message.size = 100_000;
    message.sync.body_state = postio_model::BodyState::Partial;
    message.attachments = vec![postio_model::Attachment::new(
        postio_model::MessageId::UNASSIGNED,
        "application/pdf",
        90_000,
    )];
    messages.create(&mut message).await.expect("create");

    let footprint = messages.footprint(account.id).await.expect("footprint");
    assert_eq!(
        footprint.local_bytes, 10_000,
        "its words are here, its attachment is not"
    );
}

async fn recounted(
    connection: &postio_storage::Connection,
    account: postio_model::AccountId,
) -> (u64, u64, u64, u64, u64) {
    postio_storage::sql::one(
        connection,
        "SELECT
           (SELECT count(*) FROM messages
             WHERE account_id = ?1 AND deleted_locally = 0),
           (SELECT coalesce(sum(size), 0) FROM messages
             WHERE account_id = ?1 AND deleted_locally = 0),
           (SELECT coalesce(sum(a.size), 0) FROM attachments a
              JOIN messages m ON m.id = a.message_id
             WHERE m.account_id = ?1 AND m.deleted_locally = 0),
           (SELECT coalesce(sum(CASE m.body_state
                      WHEN 'full' THEN m.size
                      WHEN 'partial' THEN m.size - coalesce(
                          (SELECT sum(a.size) FROM attachments a
                            WHERE a.message_id = m.id AND a.blob_id IS NULL), 0)
                      ELSE 0 END), 0)
              FROM messages m WHERE m.account_id = ?1 AND m.deleted_locally = 0),
           (SELECT count(*) FROM messages
             WHERE account_id = ?1 AND read_receipt_requested = 1
               AND deleted_locally = 0)",
        [account.get()],
        |row| {
            use postio_storage::sql::RowExt as _;
            Ok((
                row.col::<i64>(0)? as u64,
                row.col::<i64>(1)? as u64,
                row.col::<i64>(2)? as u64,
                row.col::<i64>(3)? as u64,
                row.col::<i64>(4)? as u64,
            ))
        },
    )
    .await
    .expect("the recount")
}

async fn kept(
    messages: &MessageRepository<'_>,
    account: postio_model::AccountId,
) -> (u64, u64, u64, u64, u64) {
    let footprint = messages.footprint(account).await.expect("footprint");
    let receipts = messages
        .read_receipt_requested_count(account)
        .await
        .expect("read receipts");
    (
        footprint.messages,
        footprint.total_bytes,
        footprint.attachment_bytes,
        footprint.local_bytes,
        receipts,
    )
}

fn with_pdf(mut message: postio_model::Message, size: u64) -> postio_model::Message {
    let mut attachment =
        postio_model::Attachment::new(postio_model::MessageId::UNASSIGNED, "application/pdf", size);
    attachment.part_id = Some("2".to_owned());
    message.attachments = vec![attachment];
    message
}

#[tokio::test]
async fn the_kept_footprint_follows_every_write_that_moves_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let archive = test_support::mailbox(&connection, &account, "Archive").await;
    let messages = MessageRepository::new(&connection);

    let mut ids = Vec::new();
    for (uid, state, size, payload, receipt) in [
        (1, postio_model::BodyState::HeadersOnly, 2_000, None, false),
        (
            2,
            postio_model::BodyState::Partial,
            100_000,
            Some(90_000),
            true,
        ),
        (
            3,
            postio_model::BodyState::Full,
            50_000,
            Some(40_000),
            false,
        ),
        (4, postio_model::BodyState::NotFetched, 7_000, None, true),
    ] {
        let mut created = message(inbox, account.id, uid);
        created.size = size;
        created.sync.body_state = state;
        created.read_receipt_requested = receipt;
        if let Some(payload) = payload {
            created = with_pdf(created, payload);
        }
        ids.push(messages.create(&mut created).await.expect("create"));
    }
    let expect = |step: &str, kept: (u64, u64, u64, u64, u64), counted| {
        assert_eq!(
            kept, counted,
            "after {step}, the kept figures disagree with a recount"
        );
    };
    expect(
        "filing four",
        kept(&messages, account.id).await,
        recounted(&connection, account.id).await,
    );
    assert_eq!(
        kept(&messages, account.id).await.0,
        4,
        "four messages are counted"
    );

    messages
        .set_attachment_blob(ids[1], "2", &postio_model::BlobId::new("sha256:fetched"))
        .await
        .expect("the payload arrives");
    expect(
        "a payload arriving",
        kept(&messages, account.id).await,
        recounted(&connection, account.id).await,
    );

    messages
        .set_body_state(ids[0], postio_model::BodyState::Full)
        .await
        .expect("a body arrives");
    expect(
        "a body arriving",
        kept(&messages, account.id).await,
        recounted(&connection, account.id).await,
    );

    messages
        .move_to(&[ids[2]], archive.id)
        .await
        .expect("a move");
    expect(
        "a move",
        kept(&messages, account.id).await,
        recounted(&connection, account.id).await,
    );

    messages
        .set_deleted_locally(&[ids[1]], true)
        .await
        .expect("a local delete");
    expect(
        "a local delete",
        kept(&messages, account.id).await,
        recounted(&connection, account.id).await,
    );

    messages
        .set_deleted_locally(&[ids[1]], false)
        .await
        .expect("an undo");
    expect(
        "an undo",
        kept(&messages, account.id).await,
        recounted(&connection, account.id).await,
    );

    messages
        .delete(&[ids[1], ids[3]])
        .await
        .expect("an expunge");
    expect(
        "an expunge",
        kept(&messages, account.id).await,
        recounted(&connection, account.id).await,
    );
    assert_eq!(
        kept(&messages, account.id).await,
        (2, 52_000, 40_000, 52_000, 0),
        "two full messages are left, 2k and 50k, one carrying a 40k payload, \
         and neither asked for a receipt"
    );
}

#[tokio::test]
async fn an_account_that_does_not_exist_weighs_nothing() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let messages = MessageRepository::new(&connection);
    let nobody = postio_model::AccountId::new(999_999);
    assert_eq!(
        messages.footprint(nobody).await.expect("footprint"),
        StorageFootprint {
            complete: true,
            ..StorageFootprint::default()
        }
    );
    assert_eq!(
        messages
            .read_receipt_requested_count(nobody)
            .await
            .expect("count"),
        0
    );
}

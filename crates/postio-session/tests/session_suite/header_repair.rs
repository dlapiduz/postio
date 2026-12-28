use postio_storage::repository::{MessageRepository, StoredBody};
use postio_storage::{BlobStore, test_support};

const RAW: &[u8] = b"From: Ada Lovelace <ada@example.com>\r\n\
                     Subject: the quarterly reconciliation\r\n\
                     X-Mailer: mutt 1.5.24\r\n\
                     \r\n\
                     the body, which is not a header\r\n";

async fn a_store_from_before() -> (test_support::TempStore, BlobStore, postio_model::MessageId) {
    let database = test_support::temp().await;
    let blobs = BlobStore::open(
        database.directory().join("blobs"),
        &postio_storage::test_support::blob_keys(),
    )
    .expect("a blob store");
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;

    let blob = blobs.put(RAW).expect("put the raw source");
    let mut message = postio_model::Message::new(account.id, inbox, jiff::Timestamp::now());
    message.raw_blob_id = Some(blob);
    let messages = MessageRepository::new(&connection);
    let id = messages.create(&mut message).await.expect("create");
    messages
        .set_body(
            id,
            &StoredBody {
                text: Some("the body, which is not a header".to_owned()),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            postio_model::BodyState::Full,
        )
        .await
        .expect("set");
    drop(connection);
    (database, blobs, id)
}

#[tokio::test]
async fn a_block_is_rebuilt_from_the_raw_source_already_on_disk() {
    let (database, blobs, id) = a_store_from_before().await;

    let repaired = postio_session::repair_header_blocks(&database, &blobs)
        .await
        .expect("the pass runs");

    assert_eq!(repaired, 1);
    let connection = database.connect().await.expect("checkout");
    let headers = MessageRepository::new(&connection)
        .headers(id)
        .await
        .expect("headers")
        .expect("the row");
    assert_eq!(headers.get("x-mailer"), Some("mutt 1.5.24"));
    assert_eq!(
        headers.get("subject"),
        Some("the quarterly reconciliation"),
        "the whole block, not the fields the row already had"
    );
    assert!(
        !headers.contains("the body"),
        "the body is not a header and must not reach the index"
    );
}

#[tokio::test]
async fn a_second_pass_finds_nothing_left_to_do() {
    let (database, blobs, _id) = a_store_from_before().await;

    assert_eq!(
        postio_session::repair_header_blocks(&database, &blobs)
            .await
            .expect("first"),
        1
    );
    assert_eq!(
        postio_session::repair_header_blocks(&database, &blobs)
            .await
            .expect("second"),
        0,
        "the repaired message came back, so the pass cannot terminate"
    );
}

#[tokio::test]
async fn a_message_whose_raw_source_has_gone_is_left_for_the_fetch_lane() {
    let (database, blobs, id) = a_store_from_before().await;
    let connection = database.connect().await.expect("checkout");
    let messages = MessageRepository::new(&connection);
    let blob = messages
        .get(id)
        .await
        .expect("get")
        .expect("row")
        .raw_blob_id
        .expect("a blob");
    std::fs::remove_file(blobs.path_of(&blob).expect("its path")).expect("evict it");
    drop(connection);

    let repaired = postio_session::repair_header_blocks(&database, &blobs)
        .await
        .expect("the pass runs");

    assert_eq!(repaired, 0, "there was nothing it could repair");
    let connection = database.connect().await.expect("checkout");
    let stored = MessageRepository::new(&connection)
        .body(id)
        .await
        .expect("body")
        .expect("the row");
    assert_eq!(
        stored.headers, None,
        "an empty block would be a lie the index could never be talked out of"
    );
}

#[tokio::test]
async fn repair_empty_bodies_without_promoting_ambiguous_parts() {
    use postio_model::{BodyState, MessageId, RemoteId, Uid, headers, mime, test_corpus};
    use postio_session::reading::{Body, load_body_or_reason};

    let database = test_support::temp().await;
    let blobs = BlobStore::open(
        database.directory().join("blobs"),
        &test_support::blob_keys(),
    )
    .unwrap();
    let connection = database.connect().await.unwrap();
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let messages = MessageRepository::new(&connection);
    let raw = test_corpus::load("html-tracking-pixel-remote-images").bytes();
    let block = headers::block_of(raw).unwrap().text;
    let mut part = postio_account::backend::PartNode::new("1", "text/html", raw.len() as u64)
        .with_charset("utf-8")
        .with_encoding("quoted-printable")
        .with_content_id(headers::parse_block(&block).get("Content-ID").unwrap())
        .to_attachment(MessageId::UNASSIGNED);
    let blob = blobs.put(&mime::decode_entity(raw).unwrap()).unwrap();
    let lost = blobs.put(b"no longer present").unwrap();
    blobs.remove(&lost).unwrap();
    let unreadable = blobs.put(b"").unwrap();
    let multipart = headers::block_of(test_corpus::load("multipart-alternative").bytes()).unwrap();
    let mut ids = Vec::new();
    for (i, (payload, kind, headers)) in [
        (Some(&blob), "text/html", block.clone()),
        (None, "text/html", block.clone()),
        (
            Some(&blob),
            "text/html",
            format!("{block}\r\nContent-Disposition: attachment"),
        ),
        (Some(&blob), "multipart/alternative", multipart.text),
        (Some(&lost), "text/html", block.clone()),
        (Some(&unreadable), "text/html", block.clone()),
    ]
    .into_iter()
    .enumerate()
    {
        let uid = i as u32 + 1;
        let mut message =
            postio_model::Message::new(account.id, inbox, jiff::Timestamp::UNIX_EPOCH);
        message.server.uid = Some(Uid::new(uid));
        message.server.remote_id = Some(RemoteId::new(format!("1:{uid}")));
        message.content_type = Some(kind.into());
        message.size = raw.len() as u64 + 100;
        part.blob_id = payload.cloned();
        message.attachments.push(part.clone());
        let id = messages.create(&mut message).await.unwrap();
        messages
            .set_body(
                id,
                &StoredBody {
                    headers: Some(headers),
                    ..StoredBody::default()
                },
                if payload.is_some() {
                    BodyState::Full
                } else {
                    BodyState::Partial
                },
            )
            .await
            .unwrap();
        ids.push(id);
    }
    let mut raced = postio_model::Message::new(account.id, inbox, jiff::Timestamp::UNIX_EPOCH);
    raced.server.uid = Some(Uid::new(7));
    raced.server.remote_id = Some(RemoteId::new("1:7"));
    raced.content_type = Some("multipart/mixed".into());
    raced.text_part_id = Some("1".into());
    let mut file = postio_account::backend::PartNode::new("2", "application/pdf", 20)
        .with_filename("receipt.pdf")
        .to_attachment(MessageId::UNASSIGNED);
    file.blob_id = Some(blobs.put(b"%PDF-1.4").unwrap());
    raced.attachments.push(file);
    let early = messages.create(&mut raced).await.unwrap();
    messages
        .set_body_state(early, BodyState::Full)
        .await
        .unwrap();

    let (events, updates) = postio_core::bridge::event_channel();
    postio_session::reading::repair_empty_bodies(&database, &blobs, &events)
        .await
        .unwrap();

    let Body::Ready { body, .. } = load_body_or_reason(&connection, ids[0], true).await else {
        panic!("the reader cannot show the downloaded message offline");
    };
    assert_eq!(
        body.html,
        mime::parse(raw).body.html,
        "decode the transfer encoding only once"
    );
    let restored = messages.get(ids[0]).await.unwrap().unwrap();
    assert_eq!(restored.html_part_id.as_deref(), Some("1"));
    assert!(restored.attachments.is_empty());
    assert!(restored.preview.is_some());
    let missing = messages.get(ids[1]).await.unwrap().unwrap();
    assert_eq!(missing.sync.body_state, BodyState::HeadersOnly);
    assert_eq!(missing.html_part_headers, part.part_headers);
    let pending = messages.needing_backfill(inbox, 10).await.unwrap();
    assert!(pending.iter().any(|row| row.message_id == ids[1]));
    let explicit = messages.get(ids[2]).await.unwrap().unwrap();
    assert_eq!(explicit.attachments[0].blob_id.as_ref(), Some(&blob));
    assert!(messages.body(ids[2]).await.unwrap().unwrap().html.is_none());
    let ambiguous = messages.get(ids[3]).await.unwrap().unwrap();
    assert_eq!(ambiguous.sync.body_state, BodyState::HeadersOnly);
    assert_eq!(ambiguous.attachments[0].blob_id.as_ref(), Some(&blob));
    assert!(ambiguous.html_part_id.is_none());
    assert!(
        pending
            .iter()
            .any(|row| row.message_id == ids[3] && row.text_size == ambiguous.size),
        "the background size cap must include the possible body"
    );
    assert!(pending.iter().any(|row| row.message_id == ids[4]));
    assert!(
        pending.iter().any(|row| row.message_id == early),
        "downloading a file never fetched the text"
    );
    let retry = messages.get(ids[5]).await.unwrap().unwrap();
    assert_eq!(
        retry.attachments.first().and_then(|a| a.blob_id.as_ref()),
        Some(&unreadable),
        "keep the existing payload until its replacement is durable"
    );
    assert_eq!(pending.len(), 5);
    let changes = std::iter::from_fn(|| updates.try_next()).collect::<Vec<_>>();
    let refreshes: Vec<_> = changes
        .iter()
        .filter_map(|event| match event {
            postio_core::Event::MessagesChanged { messages, .. } => Some(messages.len()),
            _ => None,
        })
        .collect();
    assert_eq!(
        refreshes,
        [6],
        "one list refresh per batch for this account"
    );
    assert!(changes.iter().any(|event| matches!(event,
        postio_core::Event::BodyLoaded { message, .. } if *message == ids[0])));
    assert!(changes.iter().any(|event| matches!(event,
        postio_core::Event::BodyReachable { message, .. } if *message == ids[1])));
    let repeat = test_support::counting::counted_async(async || {
        assert_eq!(
            postio_session::reading::repair_empty_bodies(&database, &blobs, &events)
                .await
                .unwrap(),
            0
        );
    })
    .await;
    assert_eq!(repeat.statements, 1, "no second walk through attachments");
}

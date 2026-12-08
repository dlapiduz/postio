use std::sync::{Arc, Mutex};

use postio_extract::{Extracted, Location, Outcome, SystemReader, Unit};
use postio_index::index;
use postio_model::{Attachment, AttachmentId, Message, MessageId};
use postio_session::Extractor;
use postio_storage::repository::MessageRepository;
use postio_storage::sql::{self, RowExt as _};
use postio_storage::{BlobStore, Store, test_support};

#[derive(Debug, Default)]
struct Hears {
    seen: Mutex<Vec<String>>,
}

impl SystemReader for Hears {
    fn read(&self, _: &[u8], mime_type: &str) -> Extracted {
        self.seen.lock().unwrap().push(mime_type.to_owned());
        Extracted {
            units: vec![Unit {
                location: Location::ImageText,
                text: "Meet at the harbor at nine".to_owned(),
            }],
            outcome: Outcome::Complete,
        }
    }
}

struct World {
    database: Store,
    blobs: BlobStore,
    _scratch: tempfile::TempDir,
    attachments: Vec<AttachmentId>,
}

async fn world(files: &[(&str, &str, &[u8])]) -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("a connection");
    index::ensure_schema(&connection).await.expect("schema");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let scratch = tempfile::tempdir().expect("a blob directory");
    let blobs = BlobStore::open(scratch.path().to_path_buf(), &test_support::blob_keys())
        .expect("a blob store");
    let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
    for (position, (name, mime, bytes)) in files.iter().enumerate() {
        let mut attachment = Attachment::new(MessageId::UNASSIGNED, *mime, bytes.len() as u64);
        attachment.filename = Some((*name).to_owned());
        attachment.part_id = Some(format!("{}", position + 2));
        attachment.blob_id = Some(blobs.put(bytes).expect("stored"));
        message.attachments.push(attachment);
    }
    MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .expect("create");
    let attachments = sql::all(
        &connection,
        "SELECT id FROM attachments ORDER BY position",
        (),
        |row| Ok(AttachmentId::new(row.col(0)?)),
    )
    .await
    .expect("ids");
    World {
        database,
        blobs,
        _scratch: scratch,
        attachments,
    }
}

async fn text_of(world: &World, attachment: AttachmentId) -> Vec<(Location, String)> {
    let connection = world.database.connect().await.expect("a connection");
    index::attachment_text(&connection, attachment)
        .await
        .expect("its text")
}

async fn pass(world: &World, extractor: &Extractor) {
    postio_session::index_local_attachments_with(&world.database, &world.blobs, extractor)
        .await
        .expect("a pass");
}

fn no_helper() -> Extractor {
    Extractor::with_helper("/nonexistent/postio-extract-helper")
}

const FILES: [(&str, &str, &[u8]); 2] = [
    ("voice.m4a", "audio/mp4", b"aac"),
    ("receipt.png", "image/png", b"png"),
];

#[tokio::test(flavor = "multi_thread")]
async fn a_voice_message_is_kept_as_a_transcript_and_an_image_is_left_to_its_own_switch() {
    let world = world(&FILES).await;
    let reader = Arc::new(Hears::default());
    pass(&world, &no_helper().with_transcription(reader.clone())).await;

    assert_eq!(
        text_of(&world, world.attachments[0]).await,
        [(
            Location::Transcript,
            "Meet at the harbor at nine".to_owned()
        )]
    );
    assert_eq!(text_of(&world, world.attachments[1]).await, []);
    assert_eq!(*reader.seen.lock().unwrap(), ["audio/mp4"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_transcriber_audio_is_skipped_and_not_owed() {
    let world = world(&FILES[..1]).await;
    pass(&world, &no_helper()).await;
    assert_eq!(text_of(&world, world.attachments[0]).await, []);
    let connection = world.database.connect().await.expect("a connection");
    assert!(
        index::attachments_missing_text(&connection, 10)
            .await
            .expect("the queue")
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_switch_going_off_deletes_transcripts_only_and_on_again_hears_them_afresh() {
    let world = world(&FILES).await;
    let hears = Arc::new(Hears::default());
    let both = no_helper()
        .with_reader(hears.clone())
        .with_transcription(hears.clone());
    pass(&world, &both).await;
    assert_eq!(text_of(&world, world.attachments[0]).await.len(), 1);
    assert_eq!(text_of(&world, world.attachments[1]).await.len(), 1);

    pass(&world, &no_helper().with_reader(hears.clone())).await;
    assert_eq!(
        text_of(&world, world.attachments[0]).await,
        [],
        "the transcript goes with its switch"
    );
    assert_eq!(
        text_of(&world, world.attachments[1]).await.len(),
        1,
        "recognised text stays with its own"
    );

    let before = hears.seen.lock().unwrap().len();
    pass(&world, &both).await;
    assert_eq!(text_of(&world, world.attachments[0]).await.len(), 1);
    assert_eq!(hears.seen.lock().unwrap().len(), before + 1, "read afresh");
}

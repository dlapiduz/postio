use std::sync::{Arc, Mutex};

use postio_extract::{Extracted, Location, Outcome, Skip, SystemReader, Unit};
use postio_index::index;
use postio_model::{Attachment, AttachmentId, Message, MessageId};
use postio_session::Extractor;
use postio_storage::repository::MessageRepository;
use postio_storage::sql::{self, RowExt as _};
use postio_storage::{BlobStore, Store, test_support};

#[derive(Debug, Default)]
struct Reads {
    seen: Mutex<Vec<String>>,
}

impl SystemReader for Reads {
    fn read(&self, _: &[u8], mime_type: &str) -> Extracted {
        self.seen.lock().unwrap().push(mime_type.to_owned());
        let location = if mime_type == "application/pdf" {
            Location::Page(2)
        } else {
            Location::ImageText
        };
        Extracted {
            units: vec![Unit {
                location,
                text: "Total due 42".to_owned(),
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

#[tokio::test(flavor = "multi_thread")]
async fn an_image_is_read_by_the_reader_and_a_text_file_never_is() {
    let world = world(&[
        ("receipt.png", "image/png", b"png"),
        ("notes.txt", "text/plain", b"harbor"),
    ])
    .await;
    let reader = Arc::new(Reads::default());
    pass(&world, &no_helper().with_reader(reader.clone())).await;

    assert_eq!(
        text_of(&world, world.attachments[0]).await,
        [(Location::ImageText, "Total due 42".to_owned())]
    );
    assert_eq!(
        text_of(&world, world.attachments[1]).await,
        [(Location::Line(1), "harbor".to_owned())]
    );
    assert_eq!(*reader.seen.lock().unwrap(), ["image/png"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_reader_an_image_is_skipped_as_before() {
    let world = world(&[("receipt.png", "image/png", b"png")]).await;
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
async fn the_switch_going_off_deletes_what_was_recognised_and_on_again_reads_it_afresh() {
    let world = world(&[("receipt.png", "image/png", b"png")]).await;
    let reader = Arc::new(Reads::default());
    let with_reader = no_helper().with_reader(reader.clone());
    pass(&world, &with_reader).await;
    assert_eq!(text_of(&world, world.attachments[0]).await.len(), 1);

    pass(&world, &no_helper()).await;
    assert_eq!(text_of(&world, world.attachments[0]).await, []);

    pass(&world, &with_reader).await;
    assert_eq!(text_of(&world, world.attachments[0]).await.len(), 1);
    assert_eq!(reader.seen.lock().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pdf_with_no_text_goes_to_the_reader_page_by_page_and_one_with_text_does_not() {
    let dir = tempfile::tempdir().expect("scratch");
    let reply = |name: &str, extracted: &Extracted| {
        let mut frame = Vec::new();
        postio_extract::wire::write_reply(&mut frame, extracted).expect("a reply");
        let path = dir.path().join(format!("{name}.reply"));
        std::fs::write(&path, frame).expect("written");
        script(
            dir.path(),
            name,
            &format!("cat >/dev/null\ncat {}", path.display()),
        )
    };
    let empty = Extracted {
        units: Vec::new(),
        outcome: Outcome::Skipped(Skip::Empty),
    };
    let with_words = Extracted {
        units: vec![Unit {
            location: Location::Page(1),
            text: "typed words".to_owned(),
        }],
        outcome: Outcome::Complete,
    };

    let scan = world(&[("scan.pdf", "application/pdf", b"%PDF-1.7")]).await;
    let reader = Arc::new(Reads::default());
    let extractor = Extractor::with_helper(reply("scan", &empty)).with_reader(reader.clone());
    pass(&scan, &extractor).await;
    assert_eq!(
        text_of(&scan, scan.attachments[0]).await,
        [(Location::Page(2), "Total due 42".to_owned())]
    );

    let typed = world(&[("typed.pdf", "application/pdf", b"%PDF-1.7")]).await;
    let reader = Arc::new(Reads::default());
    let extractor = Extractor::with_helper(reply("typed", &with_words)).with_reader(reader.clone());
    pass(&typed, &extractor).await;
    assert_eq!(
        text_of(&typed, typed.attachments[0]).await,
        [(Location::Page(1), "typed words".to_owned())]
    );
    assert!(reader.seen.lock().unwrap().is_empty());
}

#[cfg(unix)]
fn script(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\nPATH=/usr/bin:/bin\n{body}\n")).expect("written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("executable");
    path
}

use postio_model::{
    AccountId, Attachment, BlobId, BodyState, ContentIdentity, EmailAddress, Label, MailboxId,
    Message, MessageId,
};
use postio_storage::repository::{LabelRepository, MessageRepository, StoredBody};
use postio_storage::sql::{self, RowExt as _};
use postio_storage::{Connection, test_support};

#[derive(Debug, PartialEq, Eq)]
struct Walked {
    id: i64,
    people: Vec<i64>,
    labels: Vec<i64>,
    attachments: i64,
}

fn sorted(list: Option<String>) -> Vec<i64> {
    let mut ids: Vec<i64> = list
        .as_deref()
        .unwrap_or("")
        .split(',')
        .filter_map(|id| id.trim().parse().ok())
        .collect();
    ids.sort_unstable();
    ids
}

async fn walked(connection: &Connection) -> (Vec<Walked>, Vec<Walked>) {
    let rows = sql::all_unbounded(
        connection,
        "SELECT m.id, m.people_ids, m.label_ids, m.attachment_count,
                (SELECT group_concat(CASE r.kind WHEN 'from' THEN -r.address_id
                                                 ELSE r.address_id END)
                   FROM recipients r
                  WHERE r.message_id = m.id AND r.kind IN ('from', 'to', 'cc', 'bcc')),
                (SELECT group_concat(ml.label_id) FROM message_labels ml
                  WHERE ml.message_id = m.id),
                (SELECT count(*) FROM attachments f WHERE f.message_id = m.id)
           FROM messages m ORDER BY m.id",
        (),
        |row| {
            Ok((
                Walked {
                    id: row.int(0)?,
                    people: sorted(row.opt_text(1)?),
                    labels: sorted(row.opt_text(2)?),
                    attachments: row.int(3)?,
                },
                Walked {
                    id: row.int(0)?,
                    people: sorted(row.opt_text(4)?),
                    labels: sorted(row.opt_text(5)?),
                    attachments: row.int(6)?,
                },
            ))
        },
    )
    .await
    .expect("the columns and the lookups read");
    rows.into_iter().unzip()
}

async fn assert_kept(connection: &Connection, step: &str) {
    let (columns, lookups) = walked(connection).await;
    assert_eq!(
        columns, lookups,
        "after {step}, the walk's columns have to say what the lookups say"
    );
}

fn address(name: &str) -> EmailAddress {
    EmailAddress::new(Some(name), format!("{}@example.com", name.to_lowercase()))
}

fn attachment(position: usize, stored: bool) -> Attachment {
    let mut attachment = Attachment::new(MessageId::UNASSIGNED, "application/pdf", 1_000);
    attachment.filename = Some(format!("part-{position}.pdf"));
    attachment.part_id = Some(format!("{}", position + 2));
    attachment.blob_id = stored.then(|| BlobId::new(format!("blob-{position}")));
    attachment
}

fn message(account: AccountId, mailbox: MailboxId) -> Message {
    let mut message = Message::new(account, mailbox, jiff::Timestamp::now());
    message.subject = Some("Atlas budget".into());
    message.from = vec![address("Ada")];
    message.sender = Some(address("Assistant"));
    message.reply_to = vec![address("Desk")];
    message.to = vec![address("Bob"), address("Cleo")];
    message.cc = vec![address("Dan")];
    message.bcc = vec![address("Eve"), address("Bob")];
    message
}

#[tokio::test]
async fn the_walk_columns_follow_every_write() {
    let store = test_support::memory().await;
    let connection = store.connect().await.expect("a connection");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let messages = MessageRepository::new(&connection);
    let labels = LabelRepository::new(&connection);
    assert_kept(&connection, "a fresh store").await;

    let mut atlas = Label::new(account.id, "Atlas");
    labels.create(&mut atlas).await.expect("a label");
    let mut q3 = Label::new(account.id, "Q3 close");
    labels.create(&mut q3).await.expect("a second label");

    let mut first = message(account.id, inbox);
    first.labels = vec![atlas.id, q3.id];
    first.attachments = vec![attachment(0, true), attachment(1, false)];
    messages.create(&mut first).await.expect("create");
    let (columns, _) = walked(&connection).await;
    assert_eq!(
        columns[0].people.len(),
        6,
        "from, to, cc and bcc, not sender or reply-to"
    );
    assert!(columns[0].people[0] < 0, "a sender is spelled negated");
    assert_eq!(columns[0].labels.len(), 2);
    assert_eq!(columns[0].attachments, 2);
    assert_kept(&connection, "a message with people, labels and files").await;

    let mut bare = Message::new(account.id, inbox, jiff::Timestamp::now());
    messages
        .create(&mut bare)
        .await
        .expect("create a bare message");
    assert_kept(&connection, "a message with no people, labels or files").await;

    first.to = vec![address("Fay")];
    first.cc.clear();
    first.labels = vec![q3.id];
    first.attachments = vec![attachment(0, true)];
    messages.update(&mut first).await.expect("update");
    assert_kept(&connection, "an update that rewrites the child rows").await;

    labels.attach(bare.id, atlas.id).await.expect("attach");
    labels
        .attach(bare.id, atlas.id)
        .await
        .expect("attach again, ignored");
    assert_kept(&connection, "attaching a label").await;
    labels.detach(first.id, q3.id).await.expect("detach");
    assert_kept(&connection, "detaching a label").await;
    labels.attach(first.id, q3.id).await.expect("attach");
    labels.delete(atlas.id).await.expect("delete a label");
    assert_kept(&connection, "deleting a label every message loses").await;

    // Nothing writes these today, and a trigger that misses a moved row would be wrong the day
    // something does.
    sql::execute(
        &connection,
        "UPDATE recipients SET message_id = ?2 WHERE message_id = ?1 AND kind = 'to'",
        [first.id.get(), bare.id.get()],
    )
    .await
    .expect("move a recipient");
    sql::execute(
        &connection,
        "UPDATE recipients SET kind = 'cc' WHERE message_id = ?1 AND kind = 'from'",
        [first.id.get()],
    )
    .await
    .expect("change a recipient's kind");
    sql::execute(
        &connection,
        "UPDATE attachments SET message_id = ?2 WHERE message_id = ?1",
        [first.id.get(), bare.id.get()],
    )
    .await
    .expect("move an attachment");
    assert_kept(&connection, "rows moved between messages").await;

    sql::execute(
        &connection,
        "UPDATE attachments SET blob_id = 'blob-late' WHERE blob_id IS NULL",
        (),
    )
    .await
    .expect("a download");
    assert_kept(&connection, "downloading an attachment").await;

    let identity = Some(ContentIdentity::new("jmap-email", "email-7"));
    let mut shared = message(account.id, inbox);
    shared.server.content_identity = identity.clone();
    shared.attachments = vec![attachment(0, true), attachment(1, true)];
    shared.sync.body_state = BodyState::HeadersOnly;
    messages
        .create(&mut shared)
        .await
        .expect("the first occurrence");
    messages
        .set_body(
            shared.id,
            &StoredBody {
                text: Some("the shared body".into()),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            BodyState::Full,
        )
        .await
        .expect("its body");
    let mut again = message(account.id, inbox);
    again.server.content_identity = identity;
    again.sync.body_state = BodyState::HeadersOnly;
    messages
        .create(&mut again)
        .await
        .expect("the second occurrence");
    assert_kept(&connection, "a second occurrence of one payload").await;
    let (columns, _) = walked(&connection).await;
    let again_row = columns
        .iter()
        .find(|walked| walked.id == again.id.get())
        .expect("the second occurrence");
    assert_eq!(
        again_row.attachments, 2,
        "the second occurrence carries the payload's parts"
    );

    messages
        .delete(&[first.id, shared.id])
        .await
        .expect("delete");
    assert_kept(&connection, "deleting messages").await;
}

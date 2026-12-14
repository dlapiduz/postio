// POSTIO-MEASUREMENT: Today's read at 100,000 messages; the nightly tier runs it (#1450).

use postio_model::MailboxRole;
use postio_model::listing::MarkerKind;
use postio_storage::repository::{
    ListQuery, ListScope, Marker, MarkerRepository, MarkerSource, MessageRepository,
    ThreadRepository,
};
use postio_storage::seed::seed_large;
use postio_storage::test_support;
use postio_storage::test_support::counting::{counted_async, install};

const MESSAGES: usize = 100_000;
const MARKED: u32 = 300;

#[tokio::test]
async fn the_needs_you_read_touches_its_markers_and_not_the_mailbox() {
    let database = test_support::temp().await;
    let report = seed_large(&database, 7, MESSAGES).await;
    let inbox = report.mailbox(MailboxRole::Inbox).expect("an inbox").id;
    let connection = database.connect().await.expect("a connection");
    let page = MessageRepository::new(&connection)
        .page(&ListQuery {
            scope: ListScope::Mailbox(inbox),
            limit: MARKED,
            after: None,
        })
        .await
        .expect("the newest inbox mail");
    for row in &page {
        MarkerRepository::new(&connection)
            .insert(&Marker {
                message: row.id,
                kind: MarkerKind::Question,
                source: MarkerSource::Detector,
                span: None,
                excerpt: Some("Can you send the slides?".to_owned()),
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
    install(&connection);
    let threads = ThreadRepository::new(&connection);
    let inboxes = threads.unified_inboxes().await.expect("inboxes");
    // Undated questions expire after two weeks. Measure at the seeded inbox's newest message.
    assert_eq!(page.len(), MARKED as usize);
    let now = page[0].received_at;
    let _ = threads.needs_you(&inboxes, now).await.expect("warm");

    let mut found = 0;
    let counts = counted_async(|| async {
        found = threads
            .needs_you(&inboxes, now)
            .await
            .expect("a read")
            .len();
    })
    .await;

    assert!(
        found > 0 && found <= page.len(),
        "{found} rows from {} markers",
        page.len()
    );
    assert!(counts.statements <= 3, "{} statements", counts.statements);
    assert!(
        counts.rows <= page.len() * 2,
        "{} rows read for {} markers",
        counts.rows,
        page.len()
    );
}

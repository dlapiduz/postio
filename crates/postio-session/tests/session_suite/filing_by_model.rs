use std::sync::{Arc, Mutex};

use postio_classify::{
    BodyMessage, FiledMessage, ModelLayer, NeedsAction, OwnText, ReasonKind, Unavailable,
};
use postio_model::{AccountId, MailboxId, MailboxRole, MessageId};
use postio_storage::Connection;
use postio_storage::repository::{
    CorrespondentRepository, FilingModelQueueRepository, FilterDecisionRepository, FilterLayer,
    MailboxRepository, MessageRepository, ThreadingRepository,
};
use postio_storage::test_support;

fn at(hour: i8) -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, 6, hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

#[derive(Debug, Default)]
struct Promoting(Mutex<Vec<MessageId>>);

impl ModelLayer for Promoting {
    fn filter(&self, message: &FiledMessage<'_>) -> Result<Option<ReasonKind>, Unavailable> {
        self.0.lock().unwrap().push(message.message.id);
        Ok(Some(ReasonKind::Promotion))
    }

    fn needs_action(
        &self,
        _: &BodyMessage<'_>,
        _: &OwnText<'_>,
    ) -> Result<Option<NeedsAction>, Unavailable> {
        Err(Unavailable)
    }
}

async fn letter(
    connection: &Connection,
    account: AccountId,
    mailbox: MailboxId,
    from: &str,
    n: u32,
) -> MessageId {
    let raw = format!(
        "From: {from}\r\nTo: Test User <test@example.com>\r\n\
         Message-ID: <letter-{n}@example.com>\r\nSubject: Letter {n}\r\n\r\nHello.\r\n"
    );
    let mut message =
        postio_model::mime::parse(raw.as_bytes()).into_message(account, mailbox, at(0));
    let messages = MessageRepository::new(connection);
    message.id = messages.create(&mut message).await.expect("a message");
    messages
        .set_validation_code(message.id, None, at(0))
        .await
        .expect("checked");
    ThreadingRepository::new(connection, account)
        .thread(&message)
        .await
        .expect("threaded");
    message.id
}

#[tokio::test(flavor = "multi_thread")]
async fn the_model_files_what_it_is_asked_and_is_never_asked_about_a_guarded_sender() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let mut archive = test_support::mailbox(&connection, &account, "Archive").await;
    archive.role = MailboxRole::Archive;
    MailboxRepository::new(&connection)
        .update(&archive)
        .await
        .expect("archive role");
    let shop = letter(
        &connection,
        account.id,
        inbox,
        "Brightside <hello@brightside.example>",
        1,
    )
    .await;
    let friend = letter(&connection, account.id, inbox, "Bram <bram@example.org>", 2).await;
    let raw = "From: Test User <test@example.com>\r\nTo: Bram <bram@example.org>\r\n\
               Message-ID: <sent-1@example.com>\r\nSubject: Hi\r\n\r\nHi Bram.\r\n";
    let mut sent = postio_model::mime::parse(raw.as_bytes()).into_message(account.id, inbox, at(0));
    sent.id = MessageRepository::new(&connection)
        .create(&mut sent)
        .await
        .expect("a sent message");
    CorrespondentRepository::new(&connection)
        .record_sent(account.id, &[sent.id])
        .await
        .expect("the person wrote to Bram");
    FilingModelQueueRepository::new(&connection)
        .queue(&[shop, friend], at(0))
        .await
        .expect("queued");

    let model = Arc::new(Promoting::default());
    let filed = postio_session::focus::file_by_model(
        &database,
        &postio_config::FocusConfig::default(),
        model.clone(),
        at(1),
    )
    .await
    .expect("a pass");

    assert_eq!(
        *model.0.lock().unwrap(),
        vec![shop],
        "a guarded sender is not asked about"
    );
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].messages, vec![shop]);
    assert_eq!(filed[0].archive, Some(archive.id));
    let decision = FilterDecisionRepository::new(&connection)
        .get(shop)
        .await
        .expect("a read")
        .expect("filed");
    assert_eq!(decision.layer, FilterLayer::Model);
    assert!(
        FilingModelQueueRepository::new(&connection)
            .take(10)
            .await
            .expect("a read")
            .is_empty(),
        "every row taken goes"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn with_nothing_queued_the_model_is_not_asked() {
    let database = test_support::memory().await;
    let model = Arc::new(Promoting::default());
    let filed = postio_session::focus::file_by_model(
        &database,
        &postio_config::FocusConfig::default(),
        model.clone(),
        at(1),
    )
    .await
    .expect("a pass");
    assert!(filed.is_empty());
    assert!(model.0.lock().unwrap().is_empty());
}

async fn filed_by(
    connection: &Connection,
    account: AccountId,
    inbox: MailboxId,
    layer: FilterLayer,
    count: u32,
    restored: u32,
    first: u32,
) {
    use postio_storage::repository::{FilterDecision, FilterReason};
    for n in 0..count {
        let id = letter(
            connection,
            account,
            inbox,
            "Shop <hello@shop.example>",
            first + n,
        )
        .await;
        let decisions = FilterDecisionRepository::new(connection);
        decisions
            .record(&FilterDecision {
                message: id,
                reason: FilterReason::Promotion,
                source: None,
                layer,
                decided_at: at(1),
            })
            .await
            .expect("decided");
        if n < restored {
            decisions.restore(id, Some(at(2))).await.expect("restored");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_person_s_corrections_stop_the_model_once_it_does_worse_than_the_rules() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    filed_by(
        &connection,
        account.id,
        inbox,
        FilterLayer::Senders,
        10,
        1,
        100,
    )
    .await;
    filed_by(
        &connection,
        account.id,
        inbox,
        FilterLayer::Model,
        10,
        1,
        200,
    )
    .await;
    let now = at(3);
    assert!(
        !postio_session::focus::model_filing_stopped(&database, now)
            .await
            .expect("a read"),
        "one in ten against one in ten is no worse"
    );

    filed_by(
        &connection,
        account.id,
        inbox,
        FilterLayer::Model,
        3,
        2,
        300,
    )
    .await;
    assert!(
        postio_session::focus::model_filing_stopped(&database, now)
            .await
            .expect("a read"),
        "three in thirteen against one in ten is"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_filing_off_and_on_counts_the_corrections_afresh() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    filed_by(
        &connection,
        account.id,
        inbox,
        FilterLayer::Model,
        6,
        3,
        100,
    )
    .await;
    let stopped = async |now| {
        postio_session::focus::model_filing_stopped(&database, now)
            .await
            .expect("a read")
    };
    postio_session::focus::note_filing_switch(&database, true, at(0))
        .await
        .expect("noted");
    assert!(stopped(at(3)).await, "half of what it filed was put back");

    postio_session::focus::note_filing_switch(&database, true, at(4))
        .await
        .expect("noted");
    assert!(
        stopped(at(5)).await,
        "a switch that stays on is not turned on again"
    );

    postio_session::focus::note_filing_switch(&database, false, at(6))
        .await
        .expect("noted");
    postio_session::focus::note_filing_switch(&database, true, at(7))
        .await
        .expect("noted");
    assert!(
        !stopped(at(8)).await,
        "only corrections since the switch last came on count"
    );
}

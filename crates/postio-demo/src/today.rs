use postio_model::AccountId;
use postio_storage::Store;

pub async fn nothing_awaited(database: &Store) -> Result<(), String> {
    let connection = database
        .connect()
        .await
        .map_err(|error| error.to_string())?;
    postio_storage::sql::execute(
        &connection,
        "DELETE FROM reminders",
        postio_storage::sql::bind![],
    )
    .await
    .map(|_| ())
    .map_err(|error| error.to_string())
}

pub async fn await_a_reply(database: &Store, account: AccountId) -> Result<(), String> {
    use postio_storage::repository::{MessageRepository, ReminderRepository, ThreadingRepository};

    let connection = database
        .connect()
        .await
        .map_err(|error| error.to_string())?;
    let mailbox = postio_storage::sql::scalar(
        &connection,
        "SELECT id FROM mailboxes WHERE account_id = ?1 ORDER BY (name = 'Sent') DESC, id LIMIT 1",
        [account.get()],
    )
    .await
    .map_err(|error| error.to_string())?;
    let sent_at = crate::today() - jiff::SignedDuration::from_hours(96);
    let mut message =
        postio_model::Message::new(account, postio_model::MailboxId::new(mailbox), sent_at);
    message.rfc_message_id = Some(postio_model::RfcMessageId::new(
        "venue-question@example.com",
    ));
    message.subject = Some("Can you confirm the venue by Friday?".to_owned());
    message.from = vec![postio_model::EmailAddress::new(
        Some("Test User"),
        "test@example.com",
    )];
    message.to = vec![postio_model::EmailAddress::new(
        Some("Tamsin Okafor"),
        "tamsin@example.org",
    )];
    let id = MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .map_err(|error| error.to_string())?;
    MessageRepository::new(&connection)
        .set_body(
            id,
            &postio_storage::repository::StoredBody {
                text: Some("Can you confirm the venue by Friday?\n".to_owned()),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            postio_model::BodyState::Full,
        )
        .await
        .map_err(|error| error.to_string())?;
    let thread = ThreadingRepository::new(&connection, account)
        .thread(&message)
        .await
        .map_err(|error| error.to_string())?
        .thread_id;
    ReminderRepository::new(&connection)
        .set(
            thread,
            id,
            sent_at + jiff::SignedDuration::from_hours(72),
            sent_at,
        )
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub async fn record_a_bill(database: &Store, account: AccountId) -> Result<(), String> {
    let connection = database
        .connect()
        .await
        .map_err(|error| error.to_string())?;
    let message = postio_storage::sql::scalar(
        &connection,
        "SELECT id FROM messages WHERE account_id = ?1 ORDER BY id LIMIT 1",
        [account.get()],
    )
    .await
    .map_err(|error| error.to_string())?;
    let sent_at = crate::today();
    let due = (sent_at + jiff::SignedDuration::from_hours(24 * 5))
        .to_zoned_datetime(postio_model::clock::now().time_zone().clone())
        .date();
    postio_storage::repository::BillRepository::new(&connection)
        .record(&postio_model::BillEvent {
            account,
            message: postio_model::MessageId::new(message),
            domain: "power.example.test".to_owned(),
            sent_at,
            kind: postio_model::BillKind::Due,
            due: Some(due),
            at: postio_model::Found {
                part: postio_model::Part::Text,
                span: 0..10,
            },
        })
        .await
        .map_err(|error| error.to_string())
}

pub const AWAY_SINCE: &str = "2026-01-01T00:00:00Z";

pub async fn away_since_the_new_year(database: &Store) -> Result<(), String> {
    let connection = database
        .connect()
        .await
        .map_err(|error| error.to_string())?;
    postio_storage::repository::SettingsRepository::new(&connection)
        .set("catch_up_mark", AWAY_SINCE)
        .await
        .map_err(|error| error.to_string())
}

fn opening_of(text: &str) -> String {
    text.split_inclusive(['.', '?'])
        .next()
        .unwrap_or(text)
        .trim()
        .to_owned()
}

/// What the demo's model says of the numbered messages in `data`, as the summary's JSON; `None`
/// when `data` holds none.
pub fn scripted_statements(data: &str) -> Option<String> {
    let data = data.strip_prefix("<<<").map_or(data, |fenced| {
        let inside = fenced.split_once('\n').map_or("", |(_, rest)| rest);
        inside.rsplit_once('\n').map_or(inside, |(body, _)| body)
    });
    let asking = data.starts_with("Question: ");
    let blocks: Vec<(usize, &str)> = data
        .split("\n\n[")
        .filter_map(|block| {
            let block = block.trim_start_matches('[');
            let (number, rest) = block.split_once("] From:")?;
            let (_, text) = rest.split_once('\n')?;
            Some((number.trim().parse().ok()?, text.trim()))
        })
        .collect();
    let (&(first, opening), &(newest, last)) = (blocks.first()?, blocks.last()?);
    if asking {
        let (cited, text) = blocks
            .iter()
            .copied()
            .find(|(_, text)| text.contains("Atlas"))
            .unwrap_or((first, opening));
        return Some(
            serde_json::json!({ "statements": [
                { "kind": "context", "statement": "The memo attaches the budget.", "message": cited, "passage": opening_of(text) },
            ] })
            .to_string(),
        );
    }
    let body = last.trim_end();
    let from = body[..body.len().saturating_sub(1)]
        .rfind(['.', '?'])
        .map_or(0, |at| at + 1);
    let asked = body[from..].trim();
    Some(
        serde_json::json!({ "statements": [
            { "kind": "context", "statement": "The thread opens with the draft.", "message": first, "passage": opening_of(opening) },
            { "kind": "asked_of_you", "statement": "The newest message has a question for you.", "message": newest, "passage": asked },
        ] })
        .to_string(),
    )
}

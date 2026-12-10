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
    use postio_storage::repository::{MessageRepository, ThreadingRepository};

    let connection = database
        .connect()
        .await
        .map_err(|error| error.to_string())?;
    let inbox = inbox_of(&connection, account).await?;
    let sent_at = crate::today() - jiff::SignedDuration::from_hours(18);
    let due = (crate::today() + jiff::SignedDuration::from_hours(24 * 5))
        .to_zoned_datetime(postio_model::clock::now().time_zone().clone())
        .date();
    let mut message = postio_model::Message::new(account, inbox, sent_at);
    message.rfc_message_id = Some(postio_model::RfcMessageId::new("bill-lantern@example.com"));
    message.subject = Some("Your monthly electricity statement is ready".to_owned());
    message.from = vec![postio_model::EmailAddress::new(
        Some("Lantern Power"),
        "billing@power.example.test",
    )];
    message.to = vec![postio_model::EmailAddress::new(
        Some("Test User"),
        "test@example.com",
    )];
    let id = MessageRepository::new(&connection)
        .create(&mut message)
        .await
        .map_err(|error| error.to_string())?;
    MessageRepository::new(&connection)
        .set_body(
            id,
            &postio_storage::repository::StoredBody {
                text: Some(format!(
                    "Your current statement balance is $142.50. Payment due on {due}.\n"
                )),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            postio_model::BodyState::Full,
        )
        .await
        .map_err(|error| error.to_string())?;
    let _ = ThreadingRepository::new(&connection, account)
        .thread(&message)
        .await
        .map_err(|error| error.to_string())?;
    postio_storage::repository::BillRepository::new(&connection)
        .record(&postio_model::BillEvent {
            account,
            message: id,
            domain: "power.example.test".to_owned(),
            sent_at,
            kind: postio_model::BillKind::Due,
            due: Some(due),
            amount: Some("$142.50".to_owned()),
            at: postio_model::Found {
                part: postio_model::Part::Text,
                span: 0..10,
            },
        })
        .await
        .map_err(|error| error.to_string())
}

pub async fn seed_orders_and_flight(database: &Store, account: AccountId) -> Result<(), String> {
    use postio_storage::repository::{MessageRepository, OrderRepository, ThreadingRepository};

    let connection = database
        .connect()
        .await
        .map_err(|error| error.to_string())?;
    let inbox = inbox_of(&connection, account).await?;
    let now = crate::today();
    let zone = postio_model::clock::now().time_zone().clone();

    // Package 1: Out for delivery today
    let lamp_at = now - jiff::SignedDuration::from_hours(2);
    let mut lamp = postio_model::Message::new(account, inbox, lamp_at);
    lamp.rfc_message_id = Some(postio_model::RfcMessageId::new("order-4821@example.com"));
    lamp.subject = Some("Out for delivery: your desk lamp (Order #4821)".to_owned());
    lamp.from = vec![postio_model::EmailAddress::new(
        Some("Harbor Goods"),
        "orders@harbor-goods.example.test",
    )];
    lamp.to = vec![postio_model::EmailAddress::new(
        Some("Test User"),
        "test@example.com",
    )];
    let lamp_id = MessageRepository::new(&connection)
        .create(&mut lamp)
        .await
        .map_err(|error| error.to_string())?;
    MessageRepository::new(&connection)
        .set_body(
            lamp_id,
            &postio_storage::repository::StoredBody {
                text: Some(
                    "Your Harbor Goods parcel (Order #4821) is out for delivery.\n\
                     Arriving today by 6:00 PM.\n"
                        .to_owned(),
                ),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            postio_model::BodyState::Full,
        )
        .await
        .map_err(|error| error.to_string())?;
    let lamp_thread = ThreadingRepository::new(&connection, account)
        .thread(&lamp)
        .await
        .map_err(|error| error.to_string())?
        .thread_id;
    OrderRepository::new(&connection)
        .record(&postio_model::OrderEvent {
            account,
            message: lamp_id,
            thread: Some(lamp_thread),
            domain: "harbor-goods.example.test".to_owned(),
            sent_at: lamp_at,
            status: postio_model::OrderStatus::OutForDelivery,
            status_at: postio_model::Found {
                part: postio_model::Part::Subject,
                span: 0..16,
            },
            number: Some(postio_model::OrderNumber {
                key: "4821".to_owned(),
                at: postio_model::Found {
                    part: postio_model::Part::Subject,
                    span: 41..45,
                },
            }),
            arrival: Some("Arriving today by 6:00 PM".to_owned()),
        })
        .await
        .map_err(|error| error.to_string())?;

    // Package 2: Shipped, arriving in 2 days
    let books_at = now - jiff::SignedDuration::from_hours(14);
    let books_eta = (now + jiff::SignedDuration::from_hours(48))
        .to_zoned_datetime(zone.clone())
        .strftime("%a %-d %b")
        .to_string();
    let mut books = postio_model::Message::new(account, inbox, books_at);
    books.rfc_message_id = Some(postio_model::RfcMessageId::new("order-9104@example.com"));
    books.subject = Some("Your order #9104 has shipped".to_owned());
    books.from = vec![postio_model::EmailAddress::new(
        Some("Pine Books"),
        "shipping@pine-books.example.test",
    )];
    books.to = vec![postio_model::EmailAddress::new(
        Some("Test User"),
        "test@example.com",
    )];
    let books_id = MessageRepository::new(&connection)
        .create(&mut books)
        .await
        .map_err(|error| error.to_string())?;
    MessageRepository::new(&connection)
        .set_body(
            books_id,
            &postio_storage::repository::StoredBody {
                text: Some(format!(
                    "Your Pine Books order #9104 has shipped.\nArriving {books_eta}.\n"
                )),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            postio_model::BodyState::Full,
        )
        .await
        .map_err(|error| error.to_string())?;
    let books_thread = ThreadingRepository::new(&connection, account)
        .thread(&books)
        .await
        .map_err(|error| error.to_string())?
        .thread_id;
    OrderRepository::new(&connection)
        .record(&postio_model::OrderEvent {
            account,
            message: books_id,
            thread: Some(books_thread),
            domain: "pine-books.example.test".to_owned(),
            sent_at: books_at,
            status: postio_model::OrderStatus::Shipped,
            status_at: postio_model::Found {
                part: postio_model::Part::Subject,
                span: 17..28,
            },
            number: Some(postio_model::OrderNumber {
                key: "9104".to_owned(),
                at: postio_model::Found {
                    part: postio_model::Part::Subject,
                    span: 12..16,
                },
            }),
            arrival: Some(format!("Arriving {books_eta}")),
        })
        .await
        .map_err(|error| error.to_string())?;

    // Flight departing tomorrow morning (automatically picked up by Coming::read rules)
    let flight_day = (now + jiff::SignedDuration::from_hours(24))
        .to_zoned_datetime(zone)
        .date();
    let flight_at = now - jiff::SignedDuration::from_hours(5);
    let mut flight = postio_model::Message::new(account, inbox, flight_at);
    flight.rfc_message_id = Some(postio_model::RfcMessageId::new("flight-aa142@example.com"));
    flight.subject = Some("Boarding pass: Flight AA 142 JFK to SFO".to_owned());
    flight.from = vec![postio_model::EmailAddress::new(
        Some("Meridian Air"),
        "reservations@meridian-air.example.test",
    )];
    flight.to = vec![postio_model::EmailAddress::new(
        Some("Test User"),
        "test@example.com",
    )];
    let flight_id = MessageRepository::new(&connection)
        .create(&mut flight)
        .await
        .map_err(|error| error.to_string())?;
    MessageRepository::new(&connection)
        .set_body(
            flight_id,
            &postio_storage::repository::StoredBody {
                text: Some(format!(
                    "Check-in is open for Flight AA 142 (JFK to SFO).\n\
                     Departure: {flight_day} at 8:15 AM.\n\
                     Terminal 4, Gate B12.\n"
                )),
                html: None,
                headers: None,
                headers_truncated: false,
                encoding_problems: false,
            },
            postio_model::BodyState::Full,
        )
        .await
        .map_err(|error| error.to_string())?;
    let _ = ThreadingRepository::new(&connection, account)
        .thread(&flight)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

async fn inbox_of(
    connection: &postio_storage::Connection,
    account: AccountId,
) -> Result<postio_model::MailboxId, String> {
    let mailbox = postio_storage::sql::scalar(
        connection,
        "SELECT id FROM mailboxes WHERE account_id = ?1 ORDER BY (role = 'inbox') DESC, id LIMIT 1",
        [account.get()],
    )
    .await
    .map_err(|error| error.to_string())?;
    Ok(postio_model::MailboxId::new(mailbox))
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

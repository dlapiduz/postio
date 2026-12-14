//! Focus's body stage: once a body is here, finds invitations (from the calendar part) and
//! questions or to-dos (from its own words).
//! Reads only bodies already on this machine, never fetches one, and only recent inbox mail;
//! catches up at start, then hears `BodyLoaded`.
//! Every message taken is recorded at the classifier's version, so a failed one is not retried
//! endlessly.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use postio_ai::NeedsActionModel;
use postio_calendar::Invitation;
use postio_classify::{
    BodyMessage, Facts, FiledMessage, MarkerCandidate, ModelLayer, OwnText, Rules, Senders,
};
use postio_config::{FocusConfig, FocusFilter};
use postio_model::listing::{InviteAnswer, MarkerKind};
use postio_model::{
    AccountId, EmailAddress, Identity, MailboxRole, Message, MessageBody, MessageId, OrderEvent,
    ThreadId,
};
use postio_session::actions::invitation_of;
use postio_storage::repository::{
    AccountRepository, DigestRepository, FocusClassifiedRepository, FocusStage, InviteIdentity,
    InviteState, Marker, MarkerRepository, MarkerSource, MessageRepository, OrderRepository,
    ThreadRepository,
};
use postio_storage::{BlobStore, Checkout, Connection, Store, WritePriority};

use super::model::Models;
use crate::Inner;

const WINDOW: SignedDuration = SignedDuration::from_hours(30 * 24);

const BATCH: u32 = 50;

const DEBOUNCE: Duration = Duration::from_millis(500);

/// Background work: a person's own reads and writes go first.
const BREATHER: Duration = Duration::from_millis(20);

type Failure = postio_storage::Error;

#[derive(Clone)]
struct Reading {
    filter: FocusFilter,
    model: Option<Arc<NeedsActionModel>>,
}

/// `caught_up` is set once the catch-up has taken everything it found. With events going to a
/// single reader rather than a hub, nothing is heard: the stage catches up and ends.
pub(super) fn spawn(
    inner: &Inner,
    config: Arc<RwLock<FocusConfig>>,
    models: Arc<Models>,
    caught_up: Arc<AtomicBool>,
    said: Arc<tokio::sync::Notify>,
) -> tokio::task::AbortHandle {
    let events = inner.hub.subscribe("focus:body-stage");
    let database = inner.wiring.database.clone();
    let blobs = inner.wiring.blobs.clone();
    let filing = inner.wiring.filing.clone();
    let emitted = inner.hub.clone();
    // Re-read per batch so a stopped kind or a changed model reaches the next message.
    let corrections = move || {
        let config = config.read().expect("never poisoned");
        Reading {
            filter: config.filter.clone(),
            model: models.needs_action(&config),
        }
    };
    inner
        .runtime()
        .spawn(async move {
            let version = postio_classify::VERSION;
            if let Err(error) =
                catch_up(&database, &blobs, &filing, &emitted, version, &corrections).await
            {
                tracing::warn!(%error, "Focus's body stage could not catch up: {error}");
            }
            caught_up.store(true, Ordering::Release);
            said.notify_one();
            let Some(events) = events else {
                return;
            };
            loop {
                let Some(event) = events.next().await else {
                    return;
                };
                let mut landed = Vec::new();
                note(&mut landed, &event);
                let quiet = tokio::time::sleep(DEBOUNCE);
                tokio::pin!(quiet);
                loop {
                    tokio::select! {
                        () = &mut quiet => break,
                        next = events.next() => match next {
                            None => return,
                            Some(event) => note(&mut landed, &event),
                        },
                    }
                }
                if landed.is_empty() {
                    continue;
                }
                landed.sort_unstable();
                landed.dedup();
                if let Err(error) = landed_bodies(
                    &database,
                    &blobs,
                    &filing,
                    &emitted,
                    &landed,
                    version,
                    &corrections,
                )
                .await
                {
                    tracing::warn!(
                        bodies = landed.len(),
                        %error,
                        "Focus's body stage could not classify what landed: {error}"
                    );
                }
            }
        })
        .abort_handle()
}

fn note(landed: &mut Vec<MessageId>, event: &postio_core::Event) {
    if let postio_core::Event::BodyLoaded { message, .. } = event {
        landed.push(*message);
    }
}

fn since() -> Timestamp {
    Timestamp::now() - WINDOW
}

async fn catch_up(
    database: &Store,
    blobs: &BlobStore,
    filing: &postio_runtime::FilingSlot,
    emitted: &postio_core::bridge::EventSink,
    version: u32,
    corrections: &(dyn Fn() -> Reading + Send + Sync),
) -> Result<usize, Failure> {
    let since = since();
    let inboxes = {
        let reader = database.read().await?;
        ThreadRepository::new(&reader).unified_inboxes().await?
    };
    let mut taken = 0;
    for (_, inbox) in inboxes {
        loop {
            super::yield_to_reads(database).await;
            let connection = database.connect_background().await?;
            let batch = FocusClassifiedRepository::new(&connection)
                .pending_bodies(inbox, since, version, BATCH)
                .await?;
            if batch.is_empty() {
                break;
            }
            let checked =
                classify(&connection, blobs, emitted, &batch, version, &corrections()).await?;
            taken += batch.len();
            drop(connection);
            resume_checked(database, filing, emitted, checked).await;
            tokio::time::sleep(BREATHER).await;
        }
        loop {
            super::yield_to_reads(database).await;
            let connection = database.connect_background().await?;
            let batch = FocusClassifiedRepository::new(&connection)
                .validation_unchecked(inbox, since, BATCH)
                .await?;
            if batch.is_empty() {
                break;
            }
            let checked =
                classify(&connection, blobs, emitted, &batch, version, &corrections()).await?;
            taken += batch.len();
            drop(connection);
            resume_checked(database, filing, emitted, checked).await;
            tokio::time::sleep(BREATHER).await;
        }
    }
    if taken > 0 {
        tracing::info!(taken, "Focus's body stage caught up");
    }
    Ok(taken)
}

async fn landed_bodies(
    database: &Store,
    blobs: &BlobStore,
    filing: &postio_runtime::FilingSlot,
    emitted: &postio_core::bridge::EventSink,
    landed: &[MessageId],
    version: u32,
    corrections: &(dyn Fn() -> Reading + Send + Sync),
) -> Result<(), Failure> {
    for chunk in landed.chunks(BATCH as usize) {
        let connection = database.connect_background().await?;
        let batch = FocusClassifiedRepository::new(&connection)
            .bodies_to_classify(chunk, since(), version)
            .await?;
        let checked =
            classify(&connection, blobs, emitted, &batch, version, &corrections()).await?;
        drop(connection);
        resume_checked(database, filing, emitted, checked).await;
    }
    Ok(())
}

async fn resume_checked(
    database: &Store,
    filing: &postio_runtime::FilingSlot,
    emitted: &postio_core::bridge::EventSink,
    checked: bool,
) {
    if !checked {
        return;
    }
    let Some(pass) = filing.get() else {
        return;
    };
    match postio_session::focus::resume_deferred_filings(database, pass.as_ref(), BATCH).await {
        Ok((_, effects)) => crate::maintenance::announce_resumed(emitted, &effects),
        Err(error) => {
            tracing::warn!(%error, "Focus could not resume deferred filing after a body check: {error}")
        }
    }
}

/// Reads first, with no write permit held, then every write in one background transaction.
async fn classify(
    connection: &Checkout,
    blobs: &BlobStore,
    emitted: &postio_core::bridge::EventSink,
    batch: &[MessageId],
    version: u32,
    corrections: &Reading,
) -> Result<bool, Failure> {
    if batch.is_empty() {
        return Ok(false);
    }
    let now = Timestamp::now();
    let mut people: HashMap<AccountId, Arc<Vec<Identity>>> = HashMap::new();
    let mut invited = Vec::new();
    let mut asks = Vec::new();
    let mut bounced = Vec::new();
    let mut noticed = Vec::new();
    let mut lines = Vec::new();
    let mut codes = Vec::new();
    let mut billed = Vec::new();
    let mut orders = Vec::new();
    // Whether to read signatures and forwarding headers; read once per batch.
    let suggestions = postio_storage::repository::ContactSuggestionRepository::new(connection)
        .get()
        .await
        .unwrap_or_default();
    let repository = MessageRepository::new(connection);
    for &message in batch {
        let row = match repository.get(message).await {
            Ok(row) => row,
            // Recorded all the same so it is not taken again; logged by id and outcome, never
            // content.
            Err(error) => {
                tracing::warn!(
                    message = message.get(),
                    %error,
                    "Focus's body stage could not classify a message: {error}"
                );
                None
            }
        };
        let stored = repository.body(message).await.ok().flatten();

        if let Some(row) = &row
            && let Some(bounce) = bounce_of(blobs, row).await
        {
            bounced.push((bounce, row.received_at));
        }
        if suggestions.is_on(postio_model::Suggestion::SuggestMerges)
            && let Some(stored) = &stored
        {
            let found = postio_classify::duplicates::noticed(
                stored.text.as_deref().unwrap_or(""),
                stored.headers.as_deref().unwrap_or(""),
                suggestions.is_on(postio_model::Suggestion::ReadSignatures),
            );
            if !found.is_empty() {
                noticed.push((message, found));
            }
        }

        let mut action_identities = None;
        if let Some(row) = &row {
            if let Some((invitation, object)) = invitation_of(blobs, row).await {
                invited.push((message, invitation, object));
            } else {
                match prepare_needs_action(connection, row, &mut people, corrections).await {
                    Ok(identities) => action_identities = identities,
                    Err(error) => tracing::warn!(
                        message = message.get(),
                        %error,
                        "Focus's body stage could not classify a message: {error}"
                    ),
                }
            }
        }

        if let Some(stored) = stored {
            let account = row.as_ref().map(|row| row.account_id);
            let body = MessageBody {
                text: stored.text,
                html: stored.html,
            };
            let filter = corrections.filter.clone();
            let model = corrections.model.clone();
            // Parses and sanitises HTML and reads every clause: off the runtime's threads.
            let derived = tokio::task::spawn_blocking(move || {
                let subject = row.as_ref().and_then(|r| r.subject.as_deref());
                let code = postio_body::validation_code(subject, &body);
                let line = postio_body::own_line(&body);
                let needs_own = action_identities.is_some()
                    || body
                        .text
                        .as_deref()
                        .is_none_or(|text| text.trim().is_empty());
                let own = needs_own.then(|| postio_body::own_text(&body));
                let rule_text = body
                    .text
                    .as_deref()
                    .filter(|text| !text.trim().is_empty())
                    .or(own.as_deref())
                    .unwrap_or_default();
                let bill = row.as_ref().and_then(|row| bill_of(row, rule_text));
                let order = row.as_ref().and_then(|row| order_of(row, rule_text));
                let marker = match (row, action_identities, own) {
                    (Some(row), Some(identities), Some(own)) => {
                        let text = OwnText::new(&own);
                        let asked = BodyMessage {
                            filed: filed_in_the_inbox(&row),
                            identities: &identities,
                        };
                        let rules = Shipped {
                            corrections: filter,
                        };
                        // The model answers in the detector's place, the detector when it cannot;
                        // on a blocking thread so waiting holds up only this batch.
                        let model = model.as_deref().map(|model| model as &dyn ModelLayer);
                        postio_classify::at_body_with(&asked, &text, &NoGuards, &rules, model)
                            .marker
                            .and_then(|candidate| detected(message, &text, candidate))
                    }
                    _ => None,
                };
                (Some(line), code, bill, order, marker)
            })
            .await
            .unwrap_or((None, None, None, None, None));
            if let Some(line) = derived.0 {
                lines.push((message, line));
            }
            codes.push((message, account, derived.1));
            if let Some(bill) = derived.2 {
                billed.push(bill);
            }
            if let Some(order) = derived.3 {
                orders.push(order);
            }
            if let Some(marker) = derived.4 {
                asks.push(marker);
            }
        }
    }
    let checked = !codes.is_empty();
    let _permit = connection
        .write_gate()
        .acquire(WritePriority::Background)
        .await;
    let invited = &invited;
    let recoded = postio_storage::transaction(connection, |transaction| async move {
        let digests = DigestRepository::new(&transaction);
        // One at a time: an update read in this batch must see the marker its request was just
        // given.
        for (message, invitation, _) in invited {
            mark_invitation(&transaction, blobs, *message, invitation, now).await?;
            // An invitation is never held; filing sees a calendar part only when the server
            // described the structure.
            digests.release_waiting(*message).await?;
        }
        let messages = MessageRepository::new(&transaction);
        for (message, line) in &lines {
            messages.set_own_line(*message, line).await?;
        }
        let mut recoded = Vec::new();
        for (message, account, code) in &codes {
            if messages
                .fill_validation_code(*message, code.as_deref(), now)
                .await?
            {
                recoded.extend(account.map(|account| (account, *message)));
            }
        }
        for event in &orders {
            OrderRepository::new(&transaction).record(event).await?;
        }
        let written = MarkerRepository::new(&transaction);
        for marker in &asks {
            written.insert(marker).await?;
            // Mail that asks something is not held; filing held it on its headers alone.
            digests.release_waiting(marker.message).await?;
        }
        for (message, found) in &noticed {
            postio_storage::repository::ContactRepository::new(&transaction)
                .record_evidence(*message, found)
                .await?;
        }
        for event in &billed {
            postio_storage::repository::BillRepository::new(&transaction)
                .record(event)
                .await?;
        }
        for (bounce, at) in &bounced {
            postio_storage::repository::ContactRepository::new(&transaction)
                .mark_bounced(&bounce.address, *at)
                .await?;
        }
        FocusClassifiedRepository::new(&transaction)
            .record(batch, FocusStage::Body, version)
            .await?;
        Ok::<_, Failure>(recoded)
    })
    .await?;
    // The row was drawn before its body came; nothing else makes a list read the code.
    for (account, message) in recoded {
        emitted.emit(postio_core::Event::MessagesChanged {
            account,
            messages: vec![message],
        });
    }
    for (message, invitation, object) in invited {
        follow_answered(connection, *message, invitation, object, now).await;
    }
    Ok(checked)
}

/// An update or a cancellation reaches the calendar's copy of an event the person answered, so it
/// moves or says cancelled there too. Logged by id when it cannot.
async fn follow_answered(
    connection: &Connection,
    message: MessageId,
    invitation: &Invitation,
    object: &[u8],
    now: Timestamp,
) {
    let calendars = postio_storage::repository::CalendarRepository::new(connection);
    let Ok(Some((calendar, partstat, stored))) = calendars.answered(&invitation.uid).await else {
        return;
    };
    if postio_calendar::parse(&stored)
        .is_ok_and(|stored| !postio_calendar::supersedes(invitation, &stored))
    {
        return;
    }
    let followed = if invitation.method == postio_calendar::Method::Cancel {
        calendars
            .cancel(&invitation.uid)
            .await
            .map(|_| ())
            .map_err(|_| ())
    } else {
        postio_session::calendar::store_object_on(
            connection,
            postio_session::calendar::NewObject {
                calendar,
                ics: object,
                href: None,
                etag: None,
                my_partstat: Some(partstat),
                source_message: Some(message),
            },
            &jiff::tz::TimeZone::system(),
            now,
        )
        .await
        .map(|_| ())
        .map_err(|_| ())
    };
    if followed.is_err() {
        tracing::warn!(
            message = message.get(),
            "an answered event did not follow its update"
        );
    }
}

fn bill_of(row: &Message, text: &str) -> Option<postio_model::BillEvent> {
    let domain = row.from.first().and_then(EmailAddress::domain)?;
    let reading =
        postio_classify::Bills::shipped().read(row.subject.as_deref().unwrap_or_default(), text)?;
    Some(postio_model::BillEvent {
        account: row.account_id,
        message: row.id,
        domain: domain.to_ascii_lowercase(),
        sent_at: row.date.unwrap_or(row.received_at),
        kind: reading.kind,
        due: reading.due,
        amount: reading.amount,
        at: reading.at,
    })
}

fn order_of(row: &Message, text: &str) -> Option<OrderEvent> {
    let domain = row.from.first()?.domain()?.to_ascii_lowercase();
    let mention = postio_classify::Orders::shipped().read(
        row.subject.as_deref().unwrap_or_default(),
        postio_classify::first_lines(text),
    )?;
    Some(OrderEvent {
        account: row.account_id,
        message: row.id,
        thread: row.thread_id,
        domain,
        sent_at: row.date.unwrap_or(row.received_at),
        status: mention.status,
        status_at: mention.status_at,
        number: mention.number,
        arrival: mention.arrival,
    })
}

async fn bounce_of(blobs: &BlobStore, row: &Message) -> Option<postio_classify::bounce::Bounce> {
    let parts: Vec<_> = row
        .attachments
        .iter()
        .filter(|part| {
            part.mime_type
                .eq_ignore_ascii_case("message/delivery-status")
        })
        .filter_map(|part| part.blob_id.clone())
        .collect();
    if parts.is_empty() {
        return None;
    }
    let blobs = blobs.clone();
    tokio::task::spawn_blocking(move || {
        parts.iter().find_map(|part| {
            let status = blobs.get(part).ok()?;
            postio_classify::bounce::detect(
                Some("multipart/report; report-type=delivery-status"),
                None,
                &String::from_utf8_lossy(&status),
            )
        })
    })
    .await
    .ok()
    .flatten()
}

/// Returns the account's identities when the guards allow reading this message's body for action.
async fn prepare_needs_action(
    connection: &Checkout,
    row: &Message,
    people: &mut HashMap<AccountId, Arc<Vec<Identity>>>,
    corrections: &Reading,
) -> Result<Option<Arc<Vec<Identity>>>, Failure> {
    let identities = match people.get(&row.account_id) {
        Some(identities) => Arc::clone(identities),
        None => {
            let identities = Arc::new(identities_of(connection, row.account_id).await?);
            people.insert(row.account_id, Arc::clone(&identities));
            identities
        }
    };
    let asked = BodyMessage {
        filed: filed_in_the_inbox(row),
        identities: &identities,
    };
    let rules = Shipped {
        corrections: corrections.filter.clone(),
    };
    if postio_classify::asked(&asked, &rules) == postio_classify::Asked::Neither {
        return Ok(None);
    }
    Ok(Some(identities))
}

/// Marks every message carrying the same event (same `UID` and occurrence) with the newest word,
/// per `postio_calendar::supersedes`, so read order does not matter: a cancellation read before its
/// request still cancels it. Invitations are re-read from each calendar part because the store
/// keeps no `RECURRENCE-ID`.
async fn mark_invitation(
    transaction: &Connection,
    blobs: &BlobStore,
    message: MessageId,
    invitation: &Invitation,
    now: Timestamp,
) -> Result<(), Failure> {
    let markers = MarkerRepository::new(transaction);
    let mut event = vec![(message, invitation.clone())];
    for other in markers.invitations(&invitation.uid).await? {
        if other.message == message {
            continue;
        }
        let Some(row) = MessageRepository::new(transaction)
            .get(other.message)
            .await?
        else {
            continue;
        };
        if let Some((theirs, _)) = invitation_of(blobs, &row).await
            && theirs.uid == invitation.uid
            && theirs.recurrence_id == invitation.recurrence_id
        {
            event.push((other.message, theirs));
        }
    }
    let newest =
        event
            .iter()
            .map(|(_, candidate)| candidate)
            .fold(invitation, |newest, candidate| {
                if postio_calendar::supersedes(candidate, newest) {
                    candidate
                } else {
                    newest
                }
            });
    let mut moved_from = None;
    for (member, _) in &event {
        if let Some(held) = markers.get(*member).await?
            && matches!(
                held.answer,
                Some(InviteAnswer::Accepted | InviteAnswer::Accepting)
            )
            && held.starts_at.is_some()
            && held.starts_at != Some(newest.starts_at.instant_in(&jiff::tz::TimeZone::system()))
        {
            moved_from = held.starts_at;
        }
    }
    for (member, _) in &event {
        let marker = invitation_marker(*member, newest, now, &jiff::tz::TimeZone::system());
        if markers.insert(&marker).await? {
            continue;
        }
        let shows_it = markers.get(*member).await?.is_some_and(|held| {
            held.invite == marker.invite && held.invite_state == marker.invite_state
        });
        if !shows_it {
            markers.replace(&marker).await?;
        }
    }
    if moved_from.is_some() {
        for (member, _) in &event {
            markers.set_moved(*member, moved_from).await?;
        }
    }
    Ok(())
}

/// Floating and all-day times are placed in `zone`. A cancelled event, or one that is over, offers
/// no answer.
fn invitation_marker(
    message: MessageId,
    invitation: &Invitation,
    now: Timestamp,
    zone: &jiff::tz::TimeZone,
) -> Marker {
    let state = if invitation.cancelled {
        InviteState::Cancelled
    } else if invitation
        .last_end()
        .is_some_and(|end| end.instant_in(zone) <= now)
    {
        InviteState::Past
    } else {
        InviteState::Open
    };
    Marker {
        message,
        kind: MarkerKind::Invite,
        source: MarkerSource::Calendar,
        span: None,
        excerpt: None,
        starts_at: Some(invitation.starts_at.instant_in(zone)),
        ends_at: Some(invitation.ends_at.instant_in(zone)),
        due_at: None,
        invite: Some(InviteIdentity {
            uid: invitation.uid.clone(),
            sequence: i64::from(invitation.sequence),
            stamp: invitation.stamp,
        }),
        invite_state: Some(state),
        answer: None,
        dismissed_at: None,
    }
}

fn filed_in_the_inbox(row: &Message) -> FiledMessage<'_> {
    FiledMessage {
        message: row,
        thread: row.thread_id,
        role: MailboxRole::Inbox,
    }
}

/// Includes the account's own address when no identity carries it, since its mail is sent there.
async fn identities_of(
    connection: &Checkout,
    account: AccountId,
) -> Result<Vec<Identity>, Failure> {
    let Some(account) = AccountRepository::new(connection).get(account).await? else {
        return Ok(Vec::new());
    };
    let mut identities = account.identities.clone();
    if !identities
        .iter()
        .any(|identity| identity.address.same_address(&account.address))
    {
        identities.push(Identity::new(account.id, account.address.clone()));
    }
    Ok(identities)
}

/// An invitation is not the detector's to find; it comes from the calendar part.
fn detected(message: MessageId, text: &OwnText<'_>, candidate: MarkerCandidate) -> Option<Marker> {
    let kind = match candidate.kind {
        postio_classify::MarkerKind::Question => MarkerKind::Question,
        postio_classify::MarkerKind::Todo => MarkerKind::Todo,
        postio_classify::MarkerKind::Invite => return None,
    };
    let span = candidate.span?;
    let source = match candidate.by {
        postio_classify::MarkedBy::Model => MarkerSource::Model,
        postio_classify::MarkedBy::Detector => MarkerSource::Detector,
        postio_classify::MarkedBy::Calendar => MarkerSource::Calendar,
        postio_classify::MarkedBy::Notice => MarkerSource::Notice,
    };
    Some(Marker {
        message,
        kind,
        source,
        span: Some((
            u32::try_from(span.start).ok()?,
            u32::try_from(span.end).ok()?,
        )),
        excerpt: Some(text.excerpt(&span)),
        starts_at: None,
        ends_at: None,
        due_at: candidate.due_at,
        invite: None,
        invite_state: None,
        answer: None,
        dismissed_at: None,
    })
}

struct Shipped {
    corrections: FocusFilter,
}

impl Rules for Shipped {
    fn senders(&self) -> &Senders {
        Senders::shipped()
    }

    fn stops(&self, sender: &EmailAddress, kind: postio_classify::MarkerKind) -> bool {
        let kind = match kind {
            postio_classify::MarkerKind::Question => "question",
            postio_classify::MarkerKind::Todo => "todo",
            // An invitation is never the detector's to find or the person's to stop.
            postio_classify::MarkerKind::Invite => return false,
        };
        self.corrections.stops(sender, kind)
    }
}

/// Asks nothing of the guards: nothing this stage does files or holds mail.
struct NoGuards;

impl Facts for NoGuards {
    fn wrote_to(&self, _: &EmailAddress) -> bool {
        true
    }
    fn took_part(&self, _: ThreadId) -> bool {
        true
    }
    fn own_domain(&self, _: &EmailAddress) -> bool {
        true
    }
    fn never_filter(&self, _: &EmailAddress) -> bool {
        true
    }
}

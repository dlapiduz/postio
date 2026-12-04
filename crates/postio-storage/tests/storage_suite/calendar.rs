use postio_model::calendar::{CalendarDefault, NewCalendar};
use postio_model::egress::{EgressEvent, EgressOutcome, EgressSubsystem};
use postio_storage::repository::{AccountRepository, CalendarRepository, EgressLogRepository};
use postio_storage::test_support;

#[tokio::test]
async fn a_new_store_has_on_this_computer_and_it_never_syncs() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");

    let calendars = CalendarRepository::new(&connection)
        .list()
        .await
        .expect("list");

    assert_eq!(calendars.len(), 1, "{calendars:?}");
    let local = &calendars[0];
    assert_eq!(local.name, "On this computer");
    assert_eq!(local.account, None);
    assert_eq!(local.href, None);
    assert!(local.writable && local.shown && !local.schedules);
    assert_eq!(
        CalendarRepository::new(&connection)
            .local()
            .await
            .expect("local")
            .id,
        local.id
    );
}

#[tokio::test]
async fn an_account_s_calendars_go_with_the_account() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let calendars = CalendarRepository::new(&connection);

    let work = calendars
        .create(&NewCalendar {
            account: Some(account.id),
            href: Some("/cal/ada/work/".to_owned()),
            name: "Work".to_owned(),
            colour: Some("#3584e4".to_owned()),
            writable: true,
            schedules: true,
        })
        .await
        .expect("create");
    let listed = calendars.list().await.expect("list");
    assert!(
        listed
            .iter()
            .any(|calendar| calendar.id == work && calendar.schedules)
    );

    AccountRepository::new(&connection)
        .delete(account.id)
        .await
        .expect("delete the account");

    let left: Vec<String> = calendars
        .list()
        .await
        .expect("list")
        .into_iter()
        .map(|calendar| calendar.name)
        .collect();
    assert_eq!(left, ["On this computer"]);
}

#[tokio::test]
async fn each_default_is_on_one_calendar_and_setting_it_moves_it() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let work = calendars
        .create(&NewCalendar {
            account: Some(account.id),
            href: Some("/cal/ada/work/".to_owned()),
            name: "Work".to_owned(),
            colour: None,
            writable: true,
            schedules: false,
        })
        .await
        .expect("create");
    let defaults = async || {
        let listed = calendars.list().await.expect("list");
        listed
            .iter()
            .map(|calendar| (calendar.id, calendar.default_for))
            .collect::<Vec<_>>()
    };

    calendars
        .set_default_for(work, Some(CalendarDefault::OutsideWorkHours))
        .await
        .expect("mark work");
    calendars
        .set_default_for(local, Some(CalendarDefault::OutsideWorkHours))
        .await
        .expect("mark local");
    calendars
        .set_default_for(work, Some(CalendarDefault::WorkHours))
        .await
        .expect("mark work again");
    assert_eq!(
        defaults().await,
        vec![
            (local, Some(CalendarDefault::OutsideWorkHours)),
            (work, Some(CalendarDefault::WorkHours)),
        ],
        "the second calendar marked takes the default from the first"
    );

    calendars.set_default_for(work, None).await.expect("unmark");
    assert_eq!(
        defaults().await,
        vec![
            (local, Some(CalendarDefault::OutsideWorkHours)),
            (work, None)
        ]
    );
}

#[tokio::test]
async fn a_caldav_connection_is_a_row_in_the_egress_log() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let log = EgressLogRepository::new(&connection);

    log.record(&EgressEvent {
        at: jiff::civil::datetime(2026, 11, 23, 9, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp(),
        subsystem: EgressSubsystem::Caldav,
        account: None,
        host: "caldav.example.com".to_owned(),
        port: 443,
        outcome: EgressOutcome::Connected,
    })
    .await
    .expect("a caldav row is allowed");

    let recent = log.recent(1).await.expect("recent");
    assert_eq!(recent[0].subsystem, EgressSubsystem::Caldav);
}

#[tokio::test]
async fn a_change_keeps_what_it_replaced_after_its_event_is_gone() {
    use postio_model::calendar::EventStatus;
    use postio_storage::repository::{ChangeKind, StoredEvent};

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let at = jiff::civil::datetime(2026, 10, 1, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp();
    let event = calendars
        .put_event(&StoredEvent {
            calendar: local,
            uid: "dentist@example.com".to_owned(),
            href: None,
            etag: None,
            object: b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_vec(),
            title: "Dentist".to_owned(),
            location: String::new(),
            starts_at: at,
            recurs: false,
            status: EventStatus::Confirmed,
            my_partstat: None,
            source_message: None,
        })
        .await
        .expect("stored");
    let held = calendars.held(event).await.expect("read").expect("held");
    assert_eq!(
        (held.calendar, held.writable, held.recurs),
        (local, true, false)
    );

    let change = calendars
        .record_change(
            Some(event),
            local,
            ChangeKind::Delete,
            Some((&held.object, None)),
            Some("dentist.ics"),
            at,
        )
        .await
        .expect("recorded");
    calendars.delete_event(event).await.expect("deleted");

    let read = calendars.change(change).await.expect("read").expect("kept");
    assert_eq!(read.event, None, "the event is gone, the change is not");
    assert_eq!((read.calendar, read.kind), (local, ChangeKind::Delete));
    assert_eq!(read.base.as_deref(), Some(held.object.as_slice()));
    assert_eq!(read.href.as_deref(), Some("dentist.ics"));
    assert_eq!(calendars.held(event).await.expect("read"), None);
}

#[tokio::test]
async fn an_account_s_remote_calendars_keep_their_token_error_and_changes() {
    use postio_model::calendar::EventStatus;
    use postio_storage::repository::{ChangeKind, ChangeState, StoredEvent};

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await.id;
    let calendars = CalendarRepository::new(&connection);
    let at = jiff::civil::datetime(2026, 11, 23, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp();
    let remote = NewCalendar {
        account: Some(account),
        href: Some("work".to_owned()),
        name: "Work".to_owned(),
        colour: None,
        writable: true,
        schedules: true,
    };
    let work = calendars
        .upsert_remote(account, &remote)
        .await
        .expect("added");
    let again = calendars
        .upsert_remote(
            account,
            &NewCalendar {
                name: "Work (renamed)".to_owned(),
                ..remote
            },
        )
        .await
        .expect("updated");
    assert_eq!(work, again, "the same href is the same calendar");

    calendars
        .set_synced(work, Some("t1"), at)
        .await
        .expect("token");
    calendars.set_error(work, "forbidden").await.expect("error");
    calendars
        .set_writable(work, false)
        .await
        .expect("read-only");
    let listed = calendars.remote(account).await.expect("listed");
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].token.as_deref(), listed[0].writable),
        (Some("t1"), false)
    );

    let event = calendars
        .put_event(&StoredEvent {
            calendar: work,
            uid: "u@example.com".to_owned(),
            href: None,
            etag: None,
            object: b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_vec(),
            title: "Standup".to_owned(),
            location: String::new(),
            starts_at: at,
            recurs: false,
            status: EventStatus::Confirmed,
            my_partstat: None,
            source_message: None,
        })
        .await
        .expect("an event");
    calendars
        .set_remote(event, "u.ics", "e1")
        .await
        .expect("remote");
    assert_eq!(
        calendars
            .held_at(work, "u.ics")
            .await
            .expect("read")
            .map(|held| held.id),
        Some(event)
    );
    assert_eq!(
        calendars
            .held_uid(work, "u@example.com")
            .await
            .expect("read")
            .map(|held| held.id),
        Some(event)
    );
    assert_eq!(
        calendars.held_at(work, "none.ics").await.expect("read"),
        None
    );

    let change = calendars
        .record_change(
            Some(event),
            work,
            ChangeKind::Update,
            None,
            Some("u.ics"),
            at,
        )
        .await
        .expect("recorded");
    assert!(calendars.unsettled(event).await.expect("read"));
    assert_eq!(calendars.queued(work).await.expect("read").len(), 1);
    calendars
        .settle(change, ChangeState::Conflict)
        .await
        .expect("settled");
    assert!(calendars.queued(work).await.expect("read").is_empty());
    assert!(
        calendars.unsettled(event).await.expect("read"),
        "a conflict still waits"
    );
    calendars
        .settle(change, ChangeState::Sent)
        .await
        .expect("settled");
    assert!(!calendars.unsettled(event).await.expect("read"));
}

#[tokio::test]
async fn a_reminder_is_planned_once_fired_once_and_snoozed_forward() {
    use postio_model::calendar::EventStatus;
    use postio_storage::repository::{PlannedReminder, ReminderState, StoredEvent};

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let at = jiff::civil::datetime(2026, 11, 23, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp();
    let event = calendars
        .put_event(&StoredEvent {
            calendar: local,
            uid: "r@example.com".to_owned(),
            href: None,
            etag: None,
            object: b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_vec(),
            title: "Dentist".to_owned(),
            location: String::new(),
            starts_at: at,
            recurs: false,
            status: EventStatus::Confirmed,
            my_partstat: None,
            source_message: None,
        })
        .await
        .expect("an event");
    let due = at - jiff::SignedDuration::from_mins(10);
    let planned = PlannedReminder {
        event,
        occurrence: at,
        due,
    };
    calendars
        .plan_reminders(&[planned, planned])
        .await
        .expect("planned");

    assert_eq!(calendars.next_reminder().await.expect("read"), Some(due));
    assert!(
        calendars
            .pending_by(due - jiff::SignedDuration::from_mins(1), 10)
            .await
            .expect("read")
            .is_empty()
    );
    let pending = calendars.pending_by(due, 10).await.expect("read");
    assert_eq!(pending.len(), 1, "planned twice, held once");
    assert_eq!(pending[0].title, "Dentist");

    calendars
        .snooze_reminder(&pending[0], due + jiff::SignedDuration::from_mins(5))
        .await
        .expect("snoozed");
    assert_eq!(
        calendars.next_reminder().await.expect("read"),
        Some(due + jiff::SignedDuration::from_mins(5))
    );
    let again = calendars.pending_by(at, 10).await.expect("read");
    calendars
        .settle_reminder(&again[0], ReminderState::Fired)
        .await
        .expect("fired");
    assert_eq!(calendars.next_reminder().await.expect("read"), None);
}

#[tokio::test]
async fn a_standing_conflict_keeps_the_first_base_and_the_latest_server_copy_until_settled() {
    use postio_model::calendar::EventStatus;
    use postio_storage::repository::{ChangeKind, ChangeState, StoredEvent, StoredOccurrence};

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let at = jiff::civil::datetime(2026, 10, 1, 9, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp();
    let event = calendars
        .put_event(&StoredEvent {
            calendar: local,
            uid: "lunch@example.com".to_owned(),
            href: None,
            etag: None,
            object: b"ours".to_vec(),
            title: "Lunch".to_owned(),
            location: String::new(),
            starts_at: at,
            recurs: false,
            status: EventStatus::Confirmed,
            my_partstat: None,
            source_message: None,
        })
        .await
        .expect("stored");
    calendars
        .set_occurrences(
            event,
            &[StoredOccurrence {
                start: at,
                end: at + jiff::SignedDuration::from_mins(45),
                all_day: false,
                floating: false,
                recurrence_id: None,
            }],
        )
        .await
        .expect("its occurrence");
    let marked = || async {
        let day = calendars
            .occurrences_in(at, at + jiff::SignedDuration::from_hours(24))
            .await
            .expect("read");
        day.iter()
            .map(|found| found.entry.conflict)
            .collect::<Vec<_>>()
    };
    let change = |base: &'static [u8]| {
        let calendars = &calendars;
        async move {
            calendars
                .record_change(
                    Some(event),
                    local,
                    ChangeKind::Update,
                    Some((base, Some("\"1\""))),
                    Some("lunch.ics"),
                    at,
                )
                .await
                .expect("recorded")
        }
    };
    let first = change(b"base one").await;
    let second = change(b"base two").await;
    assert!(!calendars.in_conflict(event).await.expect("read"));
    assert_eq!(calendars.conflict_of(event).await.expect("read"), None);

    calendars
        .settle(first, ChangeState::Conflict)
        .await
        .expect("first collides");
    assert!(calendars.in_conflict(event).await.expect("read"));
    assert_eq!(
        marked().await,
        [false],
        "not marked before the server copy is held"
    );
    assert_eq!(
        calendars.conflict_of(event).await.expect("read"),
        None,
        "no server copy held yet"
    );

    calendars
        .hold_theirs(first, b"theirs one", "\"2\"")
        .await
        .expect("held");
    calendars
        .settle(second, ChangeState::Conflict)
        .await
        .expect("second collides");
    calendars
        .hold_theirs(second, b"theirs two", "\"3\"")
        .await
        .expect("held");
    let standing = calendars
        .conflict_of(event)
        .await
        .expect("read")
        .expect("a conflict stands");
    assert_eq!(
        (
            standing.base.as_deref(),
            standing.theirs.as_slice(),
            standing.theirs_etag.as_str()
        ),
        (
            Some(b"base one".as_slice()),
            b"theirs two".as_slice(),
            "\"3\""
        ),
        "the base is what the first change replaced; theirs is the newest copy"
    );

    assert_eq!(marked().await, [true], "the grid marks the event");

    calendars.settle_conflicts(event).await.expect("settled");
    assert!(!calendars.in_conflict(event).await.expect("read"));
    assert_eq!(marked().await, [false]);
    assert_eq!(calendars.conflict_of(event).await.expect("read"), None);
}

#[tokio::test]
async fn each_account_s_sync_says_when_it_last_synced_and_what_waits() {
    use postio_model::calendar::{CalendarSync, EventStatus, QueuedChange, QueuedKind};
    use postio_storage::repository::{ChangeKind, ChangeState, StoredEvent};

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await.id;
    let calendars = CalendarRepository::new(&connection);
    let at = jiff::Timestamp::from_second(1_790_000_000).unwrap();
    let remote = |href: &str| NewCalendar {
        account: Some(account),
        href: Some(href.to_owned()),
        name: href.to_owned(),
        colour: None,
        writable: true,
        schedules: false,
    };
    let work = calendars
        .upsert_remote(account, &remote("work"))
        .await
        .expect("added");
    let home = calendars
        .upsert_remote(account, &remote("home"))
        .await
        .expect("added");
    calendars.set_synced(work, None, at).await.expect("synced");
    let earlier = at - jiff::SignedDuration::from_mins(5);
    calendars
        .set_synced(home, None, earlier)
        .await
        .expect("synced");
    let lunch = calendars
        .put_event(&StoredEvent {
            calendar: work,
            uid: "lunch@example.com".to_owned(),
            href: None,
            etag: None,
            object: b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_vec(),
            title: "Lunch with Ana".to_owned(),
            location: String::new(),
            starts_at: at,
            recurs: false,
            status: EventStatus::Confirmed,
            my_partstat: None,
            source_message: None,
        })
        .await
        .expect("an event");
    calendars
        .record_change(Some(lunch), work, ChangeKind::Create, None, None, at)
        .await
        .expect("queued");
    calendars
        .record_change(None, home, ChangeKind::Delete, None, Some("gone.ics"), at)
        .await
        .expect("queued");
    let sent = calendars
        .record_change(Some(lunch), work, ChangeKind::Update, None, None, at)
        .await
        .expect("queued");
    calendars
        .settle(sent, ChangeState::Sent)
        .await
        .expect("settled");

    assert_eq!(
        calendars.sync_overview().await.expect("read"),
        vec![CalendarSync {
            account,
            synced_at: Some(earlier),
            trouble: None,
            queued: vec![
                QueuedChange {
                    title: Some("Lunch with Ana".to_owned()),
                    kind: QueuedKind::New,
                },
                QueuedChange {
                    title: None,
                    kind: QueuedKind::Removed,
                },
            ],
        }],
        "the account is as fresh as its stalest calendar, and only queued changes wait"
    );
}

#[tokio::test]
async fn a_turned_on_account_keeps_its_server_shows_in_sync_and_goes_with_the_account() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let account = test_support::account(&connection).await;
    let calendars = CalendarRepository::new(&connection);
    let server = |url: &str| postio_model::calendar::CalendarServer {
        account: account.id,
        url: url.to_owned(),
        username: "ada@example.com".to_owned(),
    };

    calendars
        .set_server(&server("https://dav.example.com/"))
        .await
        .expect("on");
    calendars
        .set_server(&server("https://caldav.example.com/"))
        .await
        .expect("moved");

    assert_eq!(
        calendars.servers().await.expect("servers"),
        vec![server("https://caldav.example.com/")]
    );
    let sync = calendars.sync_overview().await.expect("overview");
    assert_eq!(sync.len(), 1, "turned on and not synced yet: {sync:?}");
    assert_eq!(sync[0].synced_at, None);
    AccountRepository::new(&connection)
        .delete(account.id)
        .await
        .expect("delete");
    assert!(calendars.servers().await.expect("servers").is_empty());
}

#[tokio::test]
async fn a_calendar_s_default_reminder_is_set_and_cleared() {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;

    calendars
        .set_default_alarm(local, Some(10))
        .await
        .expect("set");
    assert_eq!(
        calendars
            .local()
            .await
            .expect("local")
            .default_alarm_minutes,
        Some(10)
    );
    calendars
        .set_default_alarm(local, None)
        .await
        .expect("clear");
    assert_eq!(
        calendars
            .local()
            .await
            .expect("local")
            .default_alarm_minutes,
        None
    );
}

async fn mail(
    connection: &postio_storage::Connection,
    account: &postio_model::Account,
    mailbox: postio_model::MailboxId,
    subject: &str,
    from: &str,
    hours_ago: i64,
) -> postio_model::MessageId {
    let mut message = postio_model::Message::new(
        account.id,
        mailbox,
        jiff::Timestamp::from_second(1_800_000_000).unwrap()
            - jiff::SignedDuration::from_hours(hours_ago),
    );
    message.subject = Some(subject.to_owned());
    message.from = vec![postio_model::EmailAddress::new(None::<String>, from)];
    let id = postio_storage::repository::MessageRepository::new(connection)
        .create(&mut message)
        .await
        .expect("a message");
    message.id = id;
    postio_storage::repository::ThreadingRepository::new(connection, account.id)
        .thread(&message)
        .await
        .expect("threaded");
    id
}

#[tokio::test]
async fn related_mail_is_the_invitation_s_thread_then_threads_with_its_subject_and_people() {
    let store = test_support::memory().await;
    let connection = store.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let invitation = mail(
        &connection,
        &account,
        inbox,
        "Invitation: Roadmap review",
        "ines@example.org",
        30,
    )
    .await;
    let agenda = mail(
        &connection,
        &account,
        inbox,
        "Roadmap review",
        "ines@example.org",
        5,
    )
    .await;
    let _elsewhere = mail(&connection, &account, inbox, "Lunch", "ines@example.org", 1).await;

    let people = ["ines@example.org".to_owned()];
    let found = CalendarRepository::new(&connection)
        .related_mail(Some(invitation), "Roadmap review", &people, 4)
        .await
        .expect("a read");

    assert_eq!(
        found.iter().map(|mail| mail.message).collect::<Vec<_>>(),
        [invitation, agenda],
        "the invitation first, then the same subject from someone invited; never another subject"
    );
    assert_eq!(found[1].subject, "Roadmap review");
    assert_eq!(found[1].from, "ines@example.org");
}

#[tokio::test]
async fn related_mail_costs_the_same_statements_however_much_mail_shares_the_subject() {
    let store = test_support::memory().await;
    let connection = store.connect().await.expect("checkout");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    for n in 0..40 {
        mail(
            &connection,
            &account,
            inbox,
            &format!("Roadmap review {}", n % 2),
            "ines@example.org",
            n,
        )
        .await;
    }
    let people = ["ines@example.org".to_owned()];
    let read = || async {
        let _ = CalendarRepository::new(&connection)
            .related_mail(None, "Roadmap review 0", &people, 4)
            .await
            .expect("a read");
    };
    let counts = test_support::counting::counted_async(read).await;
    assert!(
        counts.statements <= 5,
        "related mail took {} statements",
        counts.statements
    );
}

#[tokio::test]
async fn recurring_events_are_read_a_page_at_a_time_however_many_the_calendar_holds() {
    use postio_model::calendar::EventStatus;
    use postio_model::ids::EventId;
    use postio_storage::repository::StoredEvent;

    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    let calendars = CalendarRepository::new(&connection);
    let local = calendars.local().await.expect("local").id;
    let at = jiff::Timestamp::UNIX_EPOCH;
    for n in 0..250 {
        calendars
            .put_event(&StoredEvent {
                calendar: local,
                uid: format!("weekly{n}@example.com"),
                href: None,
                etag: None,
                object: b"ours".to_vec(),
                title: format!("Weekly {n}"),
                location: String::new(),
                starts_at: at,
                recurs: true,
                status: EventStatus::Confirmed,
                my_partstat: None,
                source_message: None,
            })
            .await
            .expect("stored");
    }

    let mut seen = 0;
    let mut after = EventId::new(0);
    loop {
        let mut page = Vec::new();
        let counts = test_support::counting::counted_async(|| async {
            page = calendars.recurring_after(after, 100).await.expect("a page");
        })
        .await;
        assert_eq!(counts.statements, 1, "{counts:?}");
        assert!(page.len() <= 100, "a page holds at most its limit");
        assert_eq!(counts.rows, page.len(), "{counts:?}");
        let Some((last, _)) = page.last() else { break };
        after = *last;
        seen += page.len();
    }
    assert_eq!(seen, 250, "every recurring event, once");
}

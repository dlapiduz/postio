use postio_client::protocol::ClientKind;
use postio_core::{Command, Event};
use postio_model::MessageId;
use postio_model::calendar::{
    AgendaAnchor, AgendaEntry, Change, EditScope, EventFields, EventTarget,
};
use postio_storage::repository::{CalendarRepository, FocusListQuery, ThreadRepository};

use crate::tests::{
    World, ahead, calendar, egress, focus_caught_up, folder, invitation_mail, when,
};

fn agenda(world: &World) -> Vec<AgendaEntry> {
    world.rt.block_on(async {
        postio_session::calendar::agenda_page(
            world.database(),
            AgendaAnchor::From(jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24)),
            50,
            &jiff::tz::TimeZone::system(),
            jiff::Timestamp::now(),
        )
        .await
        .expect("a page")
    })
}

pub(crate) fn local_event(world: &World, title: &str, start: jiff::Timestamp, minutes: i64) {
    let ics = calendar(
        "PUBLISH",
        &format!("{title}@example.com"),
        0,
        jiff::Timestamp::now(),
        &when(start, minutes),
    )
    .replace("SUMMARY:Roadmap review", &format!("SUMMARY:{title}"));
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let local = CalendarRepository::new(&connection)
            .local()
            .await
            .expect("local")
            .id;
        postio_session::calendar::store_object_on(
            &connection,
            postio_session::calendar::NewObject {
                calendar: local,
                ics: ics.as_bytes(),
                href: None,
                etag: None,
                my_partstat: None,
                source_message: None,
            },
            &jiff::tz::TimeZone::system(),
            jiff::Timestamp::now(),
        )
        .await
        .expect("stored");
    });
}

fn marker_note(world: &World, message: MessageId) -> Option<String> {
    let inbox = folder(world, postio_model::MailboxRole::Inbox);
    let groups = world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        ThreadRepository::new(&connection)
            .focus_page_at(
                &FocusListQuery {
                    inboxes: vec![(world.account, inbox)],
                    limit: 20,
                    after: None,
                },
                0,
            )
            .await
            .expect("a page")
    });
    let row = groups
        .into_iter()
        .map(|group| group.row)
        .find(|row| {
            row.latest
                .as_ref()
                .is_some_and(|latest| latest.id == message)
        })
        .expect("the invitation's row");
    let marker = row.marker.expect("its marker");
    postio_ui::focus_row::marker_line(
        &marker,
        jiff::Timestamp::now(),
        &jiff::tz::TimeZone::system(),
    )
    .note
}

fn answer(
    world: &World,
    client: &postio_client::Client,
    events: &async_channel::Receiver<postio_core::EventEnvelope>,
    command: Command,
) {
    world.send(client, command);
    let heard = world.hear(events, |event| {
        matches!(
            event,
            Event::ActionCompleted { .. }
                | Event::CommandRejected { .. }
                | Event::UndoPerformed { .. }
        )
    });
    assert!(!matches!(heard, Event::CommandRejected { .. }), "{heard:?}");
}

#[test]
fn an_invitation_overlapping_a_local_event_says_what_it_clashes_with() {
    let world = World::new();
    let start = ahead();
    local_event(
        &world,
        "Standup",
        start - jiff::SignedDuration::from_mins(15),
        30,
    );
    let request = invitation_mail(
        &world,
        jiff::SignedDuration::from_hours(1),
        &calendar(
            "REQUEST",
            "review@example.org",
            0,
            jiff::Timestamp::now(),
            &when(start, 45),
        ),
    );

    focus_caught_up(&world);

    assert_eq!(
        marker_note(&world, request).as_deref(),
        Some("Clashes with Standup")
    );
}

#[test]
fn accepting_puts_the_event_on_this_computer_and_undo_takes_it_off() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let start = ahead();
    let request = invitation_mail(
        &world,
        jiff::SignedDuration::from_hours(1),
        &calendar(
            "REQUEST",
            "review@example.org",
            0,
            jiff::Timestamp::now(),
            &when(start, 45),
        ),
    );
    focus_caught_up(&world);

    let (client, events) = world.frontend(ClientKind::Focus);
    answer(
        &world,
        &client,
        &events,
        Command::AcceptInvite {
            message: Some(request),
        },
    );

    let shown = agenda(&world);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].title, "Roadmap review");
    assert_eq!(shown[0].start, start);
    assert_eq!(shown[0].calendar_name, "On this computer");
    assert_eq!(shown[0].my_partstat.as_deref(), Some("ACCEPTED"));
    assert_eq!(
        marker_note(&world, request),
        None,
        "its own event is no clash"
    );

    answer(&world, &client, &events, Command::Undo);
    assert!(
        agenda(&world).is_empty(),
        "the event is gone with the answer"
    );
}

#[test]
fn an_update_to_an_accepted_event_moves_it_and_says_so() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let request = crate::verbs_tests::invited(&world);
    let start = ahead();
    let moved = start + jiff::SignedDuration::from_hours(2);
    let stamp = jiff::Timestamp::now();
    let (client, events) = world.frontend(ClientKind::Focus);
    answer(
        &world,
        &client,
        &events,
        Command::AcceptInvite {
            message: Some(request),
        },
    );
    assert_eq!(agenda(&world)[0].start, start);

    let update = invitation_mail(
        &world,
        jiff::SignedDuration::from_hours(1),
        &calendar(
            "REQUEST",
            "review@example.org",
            1,
            stamp + jiff::SignedDuration::from_hours(1),
            &when(moved, 30),
        ),
    );
    focus_caught_up(&world);

    let shown = agenda(&world);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].start, moved, "the calendar's copy moved");
    let note = marker_note(&world, update).expect("a note");
    assert!(note.starts_with("Moved to "), "{note}");
}

#[test]
fn a_tentative_answer_puts_the_event_on_the_calendar_as_tentative() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let request = crate::verbs_tests::invited(&world);
    let (client, events) = world.frontend(ClientKind::Focus);

    answer(
        &world,
        &client,
        &events,
        Command::TentativeInvite {
            message: Some(request),
        },
    );

    assert_eq!(
        crate::verbs_tests::answer_on(&world, request),
        Some(postio_model::listing::InviteAnswer::TentativePending)
    );
    let shown = agenda(&world);
    assert_eq!(shown[0].my_partstat.as_deref(), Some("TENTATIVE"));
    assert_eq!(
        postio_ui::calendar::agenda_rows(
            &shown,
            jiff::Timestamp::now(),
            &jiff::tz::TimeZone::system()
        )
        .iter()
        .find_map(|row| match row {
            postio_ui::calendar::AgendaRow::Occurrence(row) =>
                row.chip.as_ref().map(|chip| chip.label()),
            postio_ui::calendar::AgendaRow::Day { .. } => None,
        })
        .as_deref(),
        Some("Tentative")
    );
}

fn stored(world: &World, ics: &str) {
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let local = CalendarRepository::new(&connection)
            .local()
            .await
            .expect("local")
            .id;
        postio_session::calendar::store_object_on(
            &connection,
            postio_session::calendar::NewObject {
                calendar: local,
                ics: ics.as_bytes(),
                href: None,
                etag: None,
                my_partstat: None,
                source_message: None,
            },
            &jiff::tz::TimeZone::system(),
            jiff::Timestamp::now(),
        )
        .await
        .expect("stored");
    });
}

fn daily_standup(world: &World, first: jiff::Timestamp) {
    stored(
        world,
        &format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\n\
             UID:standup@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDTEND:{}\r\n\
             RRULE:FREQ=DAILY;COUNT=4\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            crate::tests::ics_utc(first),
            crate::tests::ics_utc(first + jiff::SignedDuration::from_mins(15)),
        ),
    );
}

fn fields(title: &str, start: jiff::Timestamp, minutes: i64) -> EventFields {
    EventFields {
        title: title.to_owned(),
        start,
        end: start + jiff::SignedDuration::from_mins(minutes),
        all_day: false,
        location: String::new(),
        notes: String::new(),
        attendees: Vec::new(),
        reminders: Change::Keep,
        repeat: Change::Keep,
    }
}

fn target(entry: &AgendaEntry) -> EventTarget {
    EventTarget {
        occurrence: entry.cursor(),
        recurrence_id: entry.recurrence_id.clone(),
    }
}

fn changes(world: &World) -> Vec<String> {
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        postio_storage::sql::all(
            &connection,
            "SELECT kind FROM event_changes ORDER BY id",
            (),
            |row| postio_storage::sql::RowExt::col(row, 0),
        )
        .await
        .expect("a read")
    })
}

fn queued_drafts(world: &World) -> Vec<postio_model::Draft> {
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        postio_storage::repository::DraftRepository::new(&connection)
            .list_for_account(world.account)
            .await
            .expect("drafts")
    })
}

fn refused(
    world: &World,
    client: &postio_client::Client,
    events: &async_channel::Receiver<postio_core::EventEnvelope>,
    command: Command,
) -> String {
    world.send(client, command);
    match world.hear(events, |event| {
        matches!(
            event,
            Event::ActionCompleted { .. } | Event::CommandRejected { .. }
        )
    }) {
        Event::CommandRejected { reason, .. } => reason,
        other => panic!("it ran: {other:?}"),
    }
}

#[test]
fn a_new_event_is_stored_and_logged_with_no_connection_and_undo_removes_it() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    let start = ahead();

    answer(
        &world,
        &client,
        &events,
        Command::SaveEvent {
            event: None,
            calendar: None,
            fields: Some(fields("Dentist", start, 30)),
            scope: None,
        },
    );

    let shown = agenda(&world);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(
        (shown[0].title.as_str(), shown[0].start),
        ("Dentist", start)
    );
    assert!(!shown[0].queued, "On this computer waits on no server");
    assert_eq!(changes(&world), ["create"]);
    assert!(egress(&world).is_empty(), "{:?}", egress(&world));

    answer(&world, &client, &events, Command::Undo);
    assert!(agenda(&world).is_empty());
    assert_eq!(changes(&world), ["create", "delete"]);
}

fn stored_object(world: &World, event: postio_model::ids::EventId) -> String {
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let (object, _) = postio_storage::repository::CalendarRepository::new(&connection)
            .object(event)
            .await
            .expect("a read")
            .expect("the event");
        String::from_utf8(object).expect("utf-8")
    })
}

#[test]
fn a_new_event_takes_its_calendar_s_default_reminder_unless_it_names_its_own() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let calendars = postio_storage::repository::CalendarRepository::new(&connection);
        let local = calendars.local().await.expect("local").id;
        calendars
            .set_default_alarm(local, Some(10))
            .await
            .expect("a default reminder");
    });
    let start = ahead();
    let mut own = fields("Flight", start + jiff::SignedDuration::from_hours(3), 60);
    own.reminders = Change::To(vec![90]);
    for fields in [fields("Dentist", start, 30), own] {
        answer(
            &world,
            &client,
            &events,
            Command::SaveEvent {
                event: None,
                calendar: None,
                fields: Some(fields),
                scope: None,
            },
        );
    }

    let shown = agenda(&world);
    assert_eq!(shown.len(), 2, "{shown:?}");
    let dentist = stored_object(&world, shown[0].event);
    assert!(
        dentist.contains("TRIGGER:-PT10M"),
        "the calendar's 10 minutes: {dentist}"
    );
    let flight = stored_object(&world, shown[1].event);
    assert!(flight.contains("TRIGGER:-PT90M"), "its own 90: {flight}");
    assert!(!flight.contains("-PT10M"), "and only its own: {flight}");
}

#[test]
fn a_recurring_event_asks_which_occurrences_and_each_scope_does_what_it_says() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    let first = ahead();
    daily_standup(&world, first);
    let days = agenda(&world);
    assert_eq!(days.len(), 4, "{days:?}");
    let later = jiff::SignedDuration::from_hours(1);

    let reason = refused(
        &world,
        &client,
        &events,
        Command::MoveEventTo {
            event: target(&days[1]),
            start: days[1].start + later,
            scope: None,
            tell_guests: false,
        },
    );
    assert_eq!(
        reason,
        "Choose this occurrence, this and following, or all of them"
    );

    answer(
        &world,
        &client,
        &events,
        Command::MoveEventTo {
            event: target(&days[1]),
            start: days[1].start + later,
            scope: Some(EditScope::This),
            tell_guests: false,
        },
    );
    let starts: Vec<_> = agenda(&world).iter().map(|entry| entry.start).collect();
    assert_eq!(
        starts,
        [
            days[0].start,
            days[1].start + later,
            days[2].start,
            days[3].start
        ]
    );

    answer(
        &world,
        &client,
        &events,
        Command::SaveEvent {
            event: Some(target(&days[2])),
            calendar: None,
            fields: Some(fields("Standup (new room)", days[2].start, 15)),
            scope: Some(EditScope::ThisAndFollowing),
        },
    );
    let titles: Vec<_> = agenda(&world)
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert_eq!(
        titles,
        [
            "Standup",
            "Standup",
            "Standup (new room)",
            "Standup (new room)"
        ]
    );

    answer(
        &world,
        &client,
        &events,
        Command::DeleteEvent {
            event: target(&agenda(&world)[0]),
            scope: Some(EditScope::All),
            tell_guests: false,
        },
    );
    let left: Vec<_> = agenda(&world)
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert_eq!(
        left,
        ["Standup (new room)", "Standup (new room)"],
        "the split series is its own"
    );
    assert!(egress(&world).is_empty());
}

#[test]
fn saving_with_attendees_sends_nothing() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    let mut planning = fields("Planning", ahead(), 60);
    planning.attendees = vec![postio_model::EmailAddress::new(
        None::<String>,
        "quinn@example.net",
    )];

    answer(
        &world,
        &client,
        &events,
        Command::SaveEvent {
            event: None,
            calendar: None,
            fields: Some(planning),
            scope: None,
        },
    );

    assert_eq!(agenda(&world).len(), 1);
    assert!(
        queued_drafts(&world).is_empty(),
        "{:?}",
        queued_drafts(&world)
    );
    assert!(egress(&world).is_empty());
}

#[test]
fn save_and_send_queues_one_invitation_behind_the_window_and_undo_takes_both_back() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    let mut planning = fields("Planning", ahead(), 60);
    planning.attendees = vec![postio_model::EmailAddress::new(
        None::<String>,
        "quinn@example.net",
    )];

    answer(
        &world,
        &client,
        &events,
        Command::SaveAndSendEvent {
            event: None,
            calendar: None,
            fields: Some(planning),
            scope: None,
        },
    );

    let drafts = queued_drafts(&world);
    assert_eq!(drafts.len(), 1, "{drafts:?}");
    let invitation = &drafts[0];
    assert_eq!(invitation.to[0].address, "quinn@example.net");
    let ics = invitation
        .calendar_reply
        .as_deref()
        .expect("its calendar part");
    assert!(
        ics.contains("METHOD:REQUEST") && ics.contains("SUMMARY:Planning"),
        "{ics}"
    );
    assert_eq!(
        postio_model::outgoing::CalendarMethod::of(ics.as_bytes()),
        postio_model::outgoing::CalendarMethod::Request
    );
    let not_before = world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        postio_storage::repository::OperationQueueRepository::new(&connection)
            .pending_for(postio_model::OperationTarget::Draft(invitation.id))
            .await
            .expect("a read")
            .expect("its send is queued")
            .next_attempt_at
            .expect("held back")
    });
    assert_eq!(
        not_before.duration_since(invitation.updated_at).as_secs(),
        postio_core::command::RSVP_WINDOW.as_secs() as i64,
        "held back for exactly the undo window"
    );
    assert!(
        egress(&world).is_empty(),
        "nothing leaves inside the window"
    );

    answer(&world, &client, &events, Command::Undo);
    assert!(agenda(&world).is_empty());
    assert!(
        queued_drafts(&world)
            .iter()
            .all(|draft| draft.state != postio_model::DraftState::Queued),
        "{:?}",
        queued_drafts(&world)
    );
}

#[test]
fn a_deleted_event_comes_back_on_undo_and_a_duplicate_is_its_own() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    local_event(&world, "Dentist", ahead(), 30);
    let shown = agenda(&world);

    answer(
        &world,
        &client,
        &events,
        Command::DuplicateEventOf {
            event: shown[0].event,
        },
    );
    let both = agenda(&world);
    assert_eq!(both.len(), 2);
    assert_ne!(both[0].event, both[1].event);

    answer(
        &world,
        &client,
        &events,
        Command::DeleteEvent {
            event: target(&shown[0]),
            scope: None,
            tell_guests: false,
        },
    );
    assert_eq!(agenda(&world).len(), 1);

    answer(&world, &client, &events, Command::Undo);
    let back = agenda(&world);
    assert_eq!(back.len(), 2);
    assert!(back.iter().all(|entry| entry.title == "Dentist"));
}

#[test]
fn a_scheduling_server_gets_the_answer_as_its_event_and_no_mail_goes() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let work = world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        CalendarRepository::new(&connection)
            .create(&postio_model::calendar::NewCalendar {
                account: Some(world.account),
                href: Some("work".to_owned()),
                name: "Work".to_owned(),
                colour: None,
                writable: true,
                schedules: true,
            })
            .await
            .expect("a calendar")
    });
    let request = crate::verbs_tests::invited(&world);
    focus_caught_up(&world);
    let (client, events) = world.frontend(ClientKind::Focus);

    answer(
        &world,
        &client,
        &events,
        Command::AcceptInvite {
            message: Some(request),
        },
    );

    assert!(queued_drafts(&world).is_empty(), "no reply by mail");
    assert_eq!(changes(&world), ["create"], "a PUT waits for sync");
    assert!(egress(&world).is_empty());
    let shown = agenda(&world);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].calendar, work);
    assert_eq!(shown[0].my_partstat.as_deref(), Some("ACCEPTED"));
    let object = world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        CalendarRepository::new(&connection)
            .held(shown[0].event)
            .await
            .expect("a read")
            .expect("held")
            .object
    });
    assert!(
        String::from_utf8_lossy(&object).contains("PARTSTAT=ACCEPTED"),
        "the object itself says so"
    );

    answer(&world, &client, &events, Command::Undo);
    assert!(
        agenda(&world).is_empty(),
        "undo takes it back before sync sends it"
    );
}

const ORGANISED: &str = "ORGANIZER;CN=Test User:mailto:test@example.com\r\n\
     ATTENDEE;CN=Test User;PARTSTAT=ACCEPTED:mailto:test@example.com\r\n\
     ATTENDEE;CN=Lena Park;PARTSTAT=ACCEPTED:mailto:lena@example.org\r\n\
     ATTENDEE;CN=Ben;PARTSTAT=NEEDS-ACTION:mailto:ben@example.net";

fn organised_event(world: &World, title: &str, start: jiff::Timestamp) {
    let ics = calendar(
        "PUBLISH",
        &format!("{title}@example.com"),
        0,
        jiff::Timestamp::now(),
        &when(start, 60),
    )
    .replace("SUMMARY:Roadmap review", &format!("SUMMARY:{title}"))
    .replace(
        "ORGANIZER;CN=Ines:mailto:ines@example.org\r\n\
         ATTENDEE;CN=Test User;PARTSTAT=NEEDS-ACTION:mailto:test@example.com",
        ORGANISED,
    );
    store_local(world, &ics);
}

fn store_local(world: &World, ics: &str) {
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let local = CalendarRepository::new(&connection)
            .local()
            .await
            .expect("local")
            .id;
        postio_session::calendar::store_object_on(
            &connection,
            postio_session::calendar::NewObject {
                calendar: local,
                ics: ics.as_bytes(),
                href: None,
                etag: None,
                my_partstat: None,
                source_message: None,
            },
            &jiff::tz::TimeZone::system(),
            jiff::Timestamp::now(),
        )
        .await
        .expect("stored");
    });
}

fn role_of(world: &World, entry: &AgendaEntry) -> postio_model::calendar::EventRole {
    world.rt.block_on(async {
        postio_session::calendar::event_detail(world.database(), entry.cursor())
            .await
            .expect("a read")
            .expect("the event")
            .role
    })
}

fn told(world: &World) -> Vec<postio_model::Draft> {
    queued_drafts(world)
        .into_iter()
        .filter(|draft| draft.state == postio_model::DraftState::Queued)
        .collect()
}

#[test]
fn an_organised_event_counts_its_guests_and_a_guest_s_names_its_organiser() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    organised_event(&world, "Harbor review", ahead());
    local_event(
        &world,
        "Roadmap",
        ahead() + jiff::SignedDuration::from_hours(3),
        30,
    );
    let shown = agenda(&world);
    let [organised, guest] = &shown[..] else {
        panic!("two events: {shown:?}");
    };
    assert_eq!(
        role_of(&world, organised),
        postio_model::calendar::EventRole::Organiser { guests: 2 },
        "everyone on it but the person"
    );
    let postio_model::calendar::EventRole::Guest { organiser } = role_of(&world, guest) else {
        panic!("Ines organises Roadmap");
    };
    assert_eq!(organiser.address, "ines@example.org");
}

#[test]
fn moving_an_organised_event_and_telling_the_guests_queues_one_update_behind_the_window() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    organised_event(&world, "Harbor review", ahead());
    let shown = agenda(&world);

    answer(
        &world,
        &client,
        &events,
        Command::MoveEventTo {
            event: target(&shown[0]),
            start: shown[0].start + jiff::SignedDuration::from_hours(1),
            scope: None,
            tell_guests: true,
        },
    );

    let drafts = told(&world);
    let [update] = &drafts[..] else {
        panic!("one update: {drafts:?}");
    };
    let to: Vec<_> = update.to.iter().map(|to| to.address.as_str()).collect();
    assert_eq!(
        to,
        ["lena@example.org", "ben@example.net"],
        "never the person"
    );
    let ics = update.calendar_reply.as_deref().expect("its calendar part");
    assert_eq!(
        postio_model::outgoing::CalendarMethod::of(ics.as_bytes()),
        postio_model::outgoing::CalendarMethod::Request
    );
    assert!(ics.contains("SEQUENCE:1"), "the guests' copies move: {ics}");
    assert!(
        egress(&world).is_empty(),
        "nothing leaves inside the window"
    );

    answer(&world, &client, &events, Command::Undo);
    assert!(told(&world).is_empty(), "undo takes the update back too");
    assert_eq!(agenda(&world)[0].start, shown[0].start);
}

#[test]
fn deleting_an_organised_event_cancels_it_for_the_guests_only_when_told_to() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    organised_event(&world, "Harbor review", ahead());
    organised_event(
        &world,
        "Quiet review",
        ahead() + jiff::SignedDuration::from_hours(3),
    );
    let shown = agenda(&world);

    answer(
        &world,
        &client,
        &events,
        Command::DeleteEvent {
            event: target(&shown[1]),
            scope: None,
            tell_guests: false,
        },
    );
    assert!(told(&world).is_empty(), "the switch was off");

    answer(
        &world,
        &client,
        &events,
        Command::DeleteEvent {
            event: target(&shown[0]),
            scope: None,
            tell_guests: true,
        },
    );
    let drafts = told(&world);
    let [cancel] = &drafts[..] else {
        panic!("one cancel: {drafts:?}");
    };
    let ics = cancel.calendar_reply.as_deref().expect("its calendar part");
    assert_eq!(
        postio_model::outgoing::CalendarMethod::of(ics.as_bytes()),
        postio_model::outgoing::CalendarMethod::Cancel
    );
    assert!(ics.contains("SUMMARY:Harbor review"), "{ics}");
    assert!(egress(&world).is_empty());
    assert!(agenda(&world).is_empty());
}

#[test]
fn a_guest_s_event_tells_nobody_even_when_asked_to() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    local_event(&world, "Roadmap", ahead(), 30);
    let shown = agenda(&world);

    answer(
        &world,
        &client,
        &events,
        Command::MoveEventTo {
            event: target(&shown[0]),
            start: shown[0].start + jiff::SignedDuration::from_hours(1),
            scope: None,
            tell_guests: true,
        },
    );
    assert!(told(&world).is_empty(), "only the organiser sends updates");
}

fn synced_invitation(world: &World, schedules: bool) -> postio_model::calendar::AgendaEntry {
    let start = ahead();
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let calendar = CalendarRepository::new(&connection)
            .create(&postio_model::calendar::NewCalendar {
                account: Some(world.account),
                href: Some("/work/".to_owned()),
                name: "Work".to_owned(),
                colour: None,
                writable: true,
                schedules,
            })
            .await
            .expect("a synced calendar");
        postio_session::calendar::store_object_on(
            &connection,
            postio_session::calendar::NewObject {
                calendar,
                ics: format!(
                    "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\n\
                     UID:sync-only@example.org\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\n\
                     DTEND:{}\r\nSUMMARY:Design sync\r\n\
                     ORGANIZER;CN=Hollis Varga:mailto:hollis@example.org\r\n\
                     ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:test@example.com\r\n\
                     END:VEVENT\r\nEND:VCALENDAR\r\n",
                    crate::tests::ics_utc(start),
                    crate::tests::ics_utc(start + jiff::SignedDuration::from_mins(30)),
                )
                .as_bytes(),
                href: Some("/work/sync-only.ics".to_owned()),
                etag: Some("\"1\"".to_owned()),
                my_partstat: Some("NEEDS-ACTION".to_owned()),
                source_message: None,
            },
            &jiff::tz::TimeZone::system(),
            jiff::Timestamp::now(),
        )
        .await
        .expect("stored");
    });
    agenda(world).remove(0)
}

#[test]
fn accepting_an_invitation_that_came_only_by_sync_answers_it_by_mail_and_on_the_server() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    let invited = synced_invitation(&world, false);

    answer(
        &world,
        &client,
        &events,
        Command::AcceptEvent {
            event: target(&invited),
        },
    );

    assert_eq!(agenda(&world)[0].my_partstat.as_deref(), Some("ACCEPTED"));
    assert_eq!(changes(&world), ["update"], "the server's copy is updated");
    let drafts = told(&world);
    let [reply] = &drafts[..] else {
        panic!("one reply to the organiser: {drafts:?}");
    };
    assert_eq!(reply.to[0].address, "hollis@example.org");
    let ics = reply.calendar_reply.as_deref().expect("its calendar part");
    assert!(ics.contains("METHOD:REPLY"), "{ics}");
    assert!(ics.contains("PARTSTAT=ACCEPTED"), "{ics}");
    assert!(egress(&world).is_empty(), "nothing sent yet");
}

#[test]
fn a_server_that_schedules_hears_the_answer_without_a_mail() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    let invited = synced_invitation(&world, true);

    answer(
        &world,
        &client,
        &events,
        Command::DeclineEvent {
            event: target(&invited),
        },
    );

    assert_eq!(agenda(&world)[0].my_partstat.as_deref(), Some("DECLINED"));
    assert_eq!(changes(&world), ["update"]);
    assert!(told(&world).is_empty(), "the server tells the organiser");
}

#[test]
fn an_account_with_no_identity_rows_answers_as_its_own_address() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    let invited = synced_invitation(&world, false);

    answer(
        &world,
        &client,
        &events,
        Command::TentativeEvent {
            event: target(&invited),
        },
    );

    let drafts = told(&world);
    let [reply] = &drafts[..] else {
        panic!("one reply: {drafts:?}");
    };
    assert_eq!(reply.subject, "Tentative: Design sync");
    assert_eq!(agenda(&world)[0].my_partstat.as_deref(), Some("TENTATIVE"));
}

#[test]
fn a_scheduling_server_keeps_its_guests_whatever_the_switch_says() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    let object_of = |entry: &AgendaEntry| {
        world.rt.block_on(async {
            let connection = world.database().connect().await.expect("a connection");
            let held = CalendarRepository::new(&connection)
                .held(entry.event)
                .await
                .expect("a read")
                .expect("held");
            String::from_utf8_lossy(&held.object).into_owned()
        })
    };
    world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        let calendars = CalendarRepository::new(&connection);
        let work = calendars
            .create(&postio_model::calendar::NewCalendar {
                account: Some(world.account),
                href: Some("work".to_owned()),
                name: "Work".to_owned(),
                colour: None,
                writable: true,
                schedules: true,
            })
            .await
            .expect("a calendar");
        let ics = calendar(
            "PUBLISH",
            "harbor@example.com",
            0,
            jiff::Timestamp::now(),
            &when(ahead(), 60),
        )
        .replace("SUMMARY:Roadmap review", "SUMMARY:Harbor review")
        .replace(
            "ORGANIZER;CN=Ines:mailto:ines@example.org\r\n\
             ATTENDEE;CN=Test User;PARTSTAT=NEEDS-ACTION:mailto:test@example.com",
            ORGANISED,
        );
        postio_session::calendar::store_object_on(
            &connection,
            postio_session::calendar::NewObject {
                calendar: work,
                ics: ics.as_bytes(),
                href: Some("harbor.ics".to_owned()),
                etag: Some("\"1\"".to_owned()),
                my_partstat: None,
                source_message: None,
            },
            &jiff::tz::TimeZone::system(),
            jiff::Timestamp::now(),
        )
        .await
        .expect("stored");
    });
    let shown = agenda(&world);

    answer(
        &world,
        &client,
        &events,
        Command::MoveEventTo {
            event: target(&shown[0]),
            start: shown[0].start + jiff::SignedDuration::from_hours(1),
            scope: None,
            tell_guests: false,
        },
    );
    let unsaid = object_of(&agenda(&world)[0]);
    assert!(
        !unsaid.contains("SCHEDULE-AGENT"),
        "a guest taken from the server's care is sent a cancellation (RFC 6638 3.2.1.2): {unsaid}"
    );
    assert!(told(&world).is_empty(), "the server sends the update");

    answer(&world, &client, &events, Command::Undo);
    answer(
        &world,
        &client,
        &events,
        Command::MoveEventTo {
            event: target(&agenda(&world)[0]),
            start: shown[0].start + jiff::SignedDuration::from_hours(1),
            scope: None,
            tell_guests: true,
        },
    );
    let said = object_of(&agenda(&world)[0]);
    assert!(!said.contains("SCHEDULE-AGENT"), "{said}");
    assert!(told(&world).is_empty(), "and Postio sends none of its own");
}

#[test]
fn proposing_a_time_queues_one_counter_to_the_organiser_and_leaves_the_event() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    let start = ahead();
    stored(
        &world,
        &format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\n\
             UID:design@example.org\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDTEND:{}\r\n\
             SUMMARY:Design sync\r\nORGANIZER;CN=Hollis Varga:mailto:hollis@example.org\r\n\
             ATTENDEE;PARTSTAT=ACCEPTED:mailto:test@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            crate::tests::ics_utc(start),
            crate::tests::ics_utc(start + jiff::SignedDuration::from_mins(30)),
        ),
    );
    let shown = agenda(&world);
    let later = start + jiff::SignedDuration::from_hours(2);

    answer(
        &world,
        &client,
        &events,
        Command::ProposeTime {
            event: Some(target(&shown[0])),
            start: Some(later),
        },
    );

    let drafts = told(&world);
    assert_eq!(drafts.len(), 1, "one proposal");
    assert_eq!(drafts[0].to[0].address, "hollis@example.org");
    let ics = drafts[0].calendar_reply.clone().expect("a calendar part");
    assert!(ics.contains("METHOD:COUNTER"), "{ics}");
    assert!(
        ics.contains(&format!("DTSTART:{}", crate::tests::ics_utc(later))),
        "{ics}"
    );
    assert_eq!(
        agenda(&world)[0].start,
        start,
        "the event stays where it is"
    );
    assert!(egress(&world).is_empty(), "queued, nothing sent yet");
}

#[test]
fn proposing_on_an_event_the_person_organises_says_to_move_it_instead() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    organised_event(&world, "Harbor review", ahead());
    let (client, events) = world.frontend(ClientKind::Focus);
    let shown = agenda(&world);

    let reason = refused(
        &world,
        &client,
        &events,
        Command::ProposeTime {
            event: Some(target(&shown[0])),
            start: Some(shown[0].start + jiff::SignedDuration::from_hours(1)),
        },
    );

    assert_eq!(reason, "You organise this event, so move it instead");
    assert!(told(&world).is_empty());
}

fn plain_event(world: &World, extra: &str) -> AgendaEntry {
    let start = ahead();
    stored(
        world,
        &format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Postio tests//EN\r\nBEGIN:VEVENT\r\n\
             UID:review@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:{}\r\nDTEND:{}\r\n\
             {extra}SUMMARY:Review\r\nBEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER:-PT5M\r\n\
             END:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            crate::tests::ics_utc(start),
            crate::tests::ics_utc(start + jiff::SignedDuration::from_mins(60)),
        ),
    );
    agenda(world).remove(0)
}

fn as_it_is(world: &World, entry: &AgendaEntry) -> EventFields {
    let detail = world.rt.block_on(async {
        postio_session::calendar::event_detail(world.database(), entry.cursor())
            .await
            .expect("a read")
            .expect("the event")
    });
    EventFields {
        title: entry.title.clone(),
        start: entry.start,
        end: entry.end,
        all_day: entry.all_day,
        location: entry.location.clone(),
        notes: detail.notes,
        attendees: detail
            .attendees
            .into_iter()
            .map(|(address, _)| address)
            .collect(),
        reminders: Change::To(detail.minutes_before),
        repeat: Change::To(detail.repeat),
    }
}

fn save(entry: &AgendaEntry, fields: EventFields, scope: Option<EditScope>) -> Command {
    Command::SaveEvent {
        event: Some(target(entry)),
        calendar: None,
        fields: Some(fields),
        scope,
    }
}

#[test]
fn an_edit_writes_the_repeat_the_reminders_and_the_guests_it_changed() {
    use postio_model::calendar::{Frequency, Repeat};
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    let entry = plain_event(&world, "");
    let mut edit = as_it_is(&world, &entry);
    edit.repeat = Change::To(Some(Repeat {
        frequency: Frequency::Weekly,
        interval: 1,
        weekdays: Vec::new(),
        until: None,
        count: Some(3),
    }));
    edit.reminders = Change::To(vec![15, 60]);
    edit.attendees = vec![postio_model::EmailAddress::new(
        None::<String>,
        "quinn@example.net",
    )];

    answer(&world, &client, &events, save(&entry, edit, None));

    let shown = agenda(&world);
    assert_eq!(shown.len(), 3, "{shown:?}");
    let object = stored_object(&world, shown[0].event);
    assert!(object.contains("RRULE:FREQ=WEEKLY;COUNT=3"), "{object}");
    assert!(
        object.contains("TRIGGER:-PT15M") && object.contains("TRIGGER:-PT60M"),
        "{object}"
    );
    assert!(!object.contains("ACTION:AUDIO"), "{object}");
    assert!(object.contains("mailto:quinn@example.net"), "{object}");
    assert!(
        egress(&world).is_empty(),
        "a save reaches nobody: {:?}",
        egress(&world)
    );

    answer(&world, &client, &events, Command::Undo);
    let shown = agenda(&world);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(!stored_object(&world, shown[0].event).contains("RRULE"));
}

#[test]
fn a_save_that_changes_one_field_leaves_what_postio_cannot_spell() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    let entry = plain_event(&world, "RRULE:FREQ=MONTHLY;BYDAY=2TU;COUNT=2\r\n");
    let mut edit = as_it_is(&world, &entry);
    edit.title = "Review, upstairs".to_owned();

    answer(
        &world,
        &client,
        &events,
        save(&entry, edit, Some(EditScope::All)),
    );

    let object = stored_object(&world, entry.event);
    assert!(object.contains("SUMMARY:Review\\, upstairs"), "{object}");
    assert!(object.contains("BYDAY=2TU"), "{object}");
    assert!(object.contains("ACTION:AUDIO"), "{object}");
}

#[test]
fn one_occurrence_cannot_change_how_the_series_repeats() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    daily_standup(&world, ahead());
    let entry = agenda(&world).remove(1);
    let mut edit = as_it_is(&world, &entry);
    edit.repeat = Change::To(None);

    let reason = refused(
        &world,
        &client,
        &events,
        save(&entry, edit, Some(EditScope::This)),
    );

    assert_eq!(
        reason,
        "Choose this and following, or all of them, to change how it repeats"
    );
}

#[test]
fn an_event_made_all_day_is_kept_as_dates_and_made_timed_again_keeps_its_hour() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    let entry = plain_event(&world, "");
    let zone = jiff::tz::TimeZone::system();
    let day = entry.start.to_zoned_datetime(zone.clone()).date();
    let at = |day: jiff::civil::Date, hour| {
        day.at(hour, 0, 0, 0)
            .to_zoned_datetime(zone.clone())
            .expect("a local time")
            .timestamp()
    };
    let mut edit = as_it_is(&world, &entry);
    edit.all_day = true;
    edit.start = at(day, 0);
    edit.end = at(day.tomorrow().expect("a day after"), 0);

    answer(&world, &client, &events, save(&entry, edit, None));

    let shown = agenda(&world).remove(0);
    assert!(shown.all_day, "{shown:?}");
    let object = stored_object(&world, shown.event);
    assert!(
        object.contains(&format!(
            "DTSTART;VALUE=DATE:{}\r\n",
            day.strftime("%Y%m%d")
        )),
        "{object}"
    );

    let mut edit = as_it_is(&world, &shown);
    edit.all_day = false;
    edit.start = at(day, 15);
    edit.end = edit.start + jiff::SignedDuration::from_mins(30);
    answer(&world, &client, &events, save(&shown, edit, None));

    let shown = agenda(&world).remove(0);
    assert_eq!(
        (shown.all_day, shown.start, shown.end),
        (
            false,
            at(day, 15),
            at(day, 15) + jiff::SignedDuration::from_mins(30)
        )
    );
}

#[test]
fn an_event_moves_whole_to_another_calendar_and_undo_brings_it_back() {
    let world = World::new();
    let (client, events) = world.frontend(ClientKind::Focus);
    let work = world.rt.block_on(async {
        let connection = world.database().connect().await.expect("a connection");
        CalendarRepository::new(&connection)
            .create(&postio_model::calendar::NewCalendar {
                account: Some(world.account),
                href: Some("/work/".to_owned()),
                name: "Work".to_owned(),
                colour: None,
                writable: true,
                schedules: false,
            })
            .await
            .expect("a synced calendar")
    });
    let entry = plain_event(&world, "");
    let home = entry.calendar;
    let moved = |entry: &AgendaEntry, fields| Command::SaveEvent {
        event: Some(target(entry)),
        calendar: Some(work),
        fields: Some(fields),
        scope: None,
    };

    let edit = as_it_is(&world, &entry);
    answer(&world, &client, &events, moved(&entry, edit));

    let shown = agenda(&world);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].calendar, work);
    assert!(
        stored_object(&world, shown[0].event).contains("UID:review@example.com"),
        "the same event, not a copy"
    );
    assert_eq!(changes(&world), ["delete", "create"]);

    answer(&world, &client, &events, Command::Undo);
    let shown = agenda(&world);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].calendar, home);

    organised_event(
        &world,
        "Offsite",
        ahead() + jiff::SignedDuration::from_hours(3),
    );
    let offsite = agenda(&world)
        .into_iter()
        .find(|entry| entry.title == "Offsite")
        .expect("the organised event");
    let edit = as_it_is(&world, &offsite);
    let reason = refused(&world, &client, &events, moved(&offsite, edit));
    assert_eq!(reason, "An event with guests stays on its calendar");
}

#[test]
fn work_hours_are_nine_to_six_until_set_and_kept_once_they_are() {
    let world = World::new();
    let (client, _events) = world.frontend(ClientKind::Focus);
    let read = || world.rt.block_on(client.work_hours()).expect("a read");

    assert_eq!(read(), (9, 18));
    assert_eq!(
        world
            .rt
            .block_on(client.set_work_hours(7, 15))
            .expect("a write"),
        (7, 15)
    );
    assert_eq!(read(), (7, 15));
    assert_eq!(
        world
            .rt
            .block_on(client.set_work_hours(18, 9))
            .expect("an answer"),
        (7, 15),
        "hours that end before they start are not kept"
    );
}

fn detail_of(world: &World, entry: &AgendaEntry) -> postio_model::calendar::EventDetail {
    world.rt.block_on(async {
        postio_session::calendar::event_detail(world.database(), entry.cursor())
            .await
            .expect("a read")
            .expect("the event")
    })
}

#[test]
fn a_guest_s_note_stays_in_the_store_and_their_reminder_in_their_own_copy() {
    let world = World::new();
    crate::verbs_tests::sending(&world);
    let (client, events) = world.frontend(ClientKind::Focus);
    let entry = synced_invitation(&world, true);
    let noted = |note: &str, reminders| Command::NoteEvent {
        event: target(&entry),
        note: note.to_owned(),
        reminders,
    };

    answer(
        &world,
        &client,
        &events,
        noted("Ask about the rate limits", Change::To(vec![30])),
    );

    let detail = detail_of(&world, &entry);
    assert_eq!(
        detail.private_note.as_deref(),
        Some("Ask about the rate limits")
    );
    assert_eq!(detail.minutes_before, [30]);
    let object = stored_object(&world, entry.event);
    assert!(
        !object.contains("rate limits"),
        "the note is in no object a server is sent: {object}"
    );
    assert!(object.contains("TRIGGER:-PT30M"), "{object}");
    assert_eq!(changes(&world), ["update"], "their copy, with its alarm");
    assert!(told(&world).is_empty() && egress(&world).is_empty());

    answer(&world, &client, &events, Command::Undo);
    let detail = detail_of(&world, &entry);
    assert_eq!(
        (detail.private_note, detail.minutes_before),
        (None, Vec::new())
    );

    let before = changes(&world).len();
    answer(&world, &client, &events, noted("Only this", Change::Keep));
    assert_eq!(
        detail_of(&world, &entry).private_note.as_deref(),
        Some("Only this")
    );
    assert_eq!(
        changes(&world).len(),
        before,
        "a note alone queues nothing for the server"
    );
}

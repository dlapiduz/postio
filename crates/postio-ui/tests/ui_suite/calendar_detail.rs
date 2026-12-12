use jiff::civil::Date;
use postio_config::KeyBindings;
use postio_config::paths::Platform;
use postio_core::{CommandId, Keymap};
use postio_model::EmailAddress;
use postio_model::calendar::{AgendaEntry, EventDetail, EventStatus, Participation};
use postio_model::ids::{CalendarId, EventId};
use postio_ui::calendar::detail::{About, Role, invitation, panel, role};
use postio_ui::calendar::grid::{Moment, Occurrence, Reply};

fn day(d: u32) -> Date {
    jiff::civil::date(2026, 9, d as i8)
}

fn at(d: u32, hour: i8, minute: i8) -> jiff::Timestamp {
    day(d)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

static UTC: jiff::tz::TimeZone = jiff::tz::TimeZone::UTC;

fn linux() -> Keymap {
    Keymap::resolve_on(&KeyBindings::default(), Platform::Freedesktop)
}

fn person(name: &str, address: &str) -> EmailAddress {
    EmailAddress::new(Some(name), address)
}

fn detail(partstat: Option<&str>, location: &str) -> EventDetail {
    EventDetail {
        entry: AgendaEntry {
            event: EventId::new(7),
            calendar: CalendarId::new(2),
            calendar_name: "Harbor team".to_owned(),
            colour: Some("#3d6fb0".to_owned()),
            title: "Harbor API review".to_owned(),
            location: location.to_owned(),
            start: at(28, 14, 0),
            end: at(28, 15, 0),
            all_day: false,
            floating: false,
            recurrence_id: None,
            status: EventStatus::Confirmed,
            my_partstat: partstat.map(str::to_owned),
            queued: false,
            conflict: false,
        },
        notes: String::new(),
        organiser: Some(person("Lena Park", "lena@example.com")),
        attendees: vec![
            (
                person("Lena Park", "lena@example.com"),
                Participation::Accepted,
            ),
            (
                person("Ben Adeyemi", "ben@example.com"),
                Participation::Accepted,
            ),
            (
                person("Ana Ruiz", "ana@example.com"),
                Participation::Tentative,
            ),
            (
                EmailAddress::new(None::<String>, "ada@example.com"),
                Participation::NeedsAction,
            ),
        ],
        zone: None,
        repeat: None,
        minutes_before: Vec::new(),
        writable: true,
        role: match partstat {
            Some(_) => postio_model::calendar::EventRole::Guest {
                organiser: person("Lena Park", "lena@example.com"),
            },
            None => postio_model::calendar::EventRole::Alone,
        },
        invitation: None,
        related: Vec::new(),
        call: None,
        private_note: None,
    }
}

fn occurrence(id: &str, title: &str, from: (u16, u16), to: (u16, u16), reply: Reply) -> Occurrence {
    let mut event = Occurrence::timed(
        id,
        title,
        Moment::new(day(28), from.0, from.1),
        Moment::new(day(28), to.0, to.1),
    );
    event.calendar_name = "Work".to_owned();
    event.reply = reply;
    event
}

fn about<'a>(event: &'a Occurrence, detail: &'a EventDetail, me: &'a [String]) -> About<'a> {
    About {
        event,
        detail,
        account: Some("ada@example.com"),
        me,
        now: at(28, 11, 20),
        today: day(28),
        zone: &UTC,
    }
}

#[test]
fn the_role_is_the_host_s_and_an_unanswered_invitation_asks_first() {
    use postio_model::calendar::EventRole;
    let lena = || EventRole::Guest {
        organiser: person("Lena Park", "lena@example.com"),
    };
    let as_ = |host: EventRole, partstat: Option<&str>, writable: bool| {
        let mut shown = detail(partstat, "");
        shown.role = host;
        shown.writable = writable;
        role(&shown)
    };
    let guest = Role::Guest {
        organiser: "Lena Park".to_owned(),
    };
    assert_eq!(as_(lena(), Some("NEEDS-ACTION"), true), Role::Invited);
    assert_eq!(as_(lena(), Some("ACCEPTED"), true), guest);
    assert_eq!(
        as_(lena(), None, true),
        guest,
        "a guest whose answer the server dropped is still a guest"
    );
    assert_eq!(
        as_(EventRole::Organiser { guests: 2 }, Some("ACCEPTED"), true),
        Role::Organiser,
        "the organiser is often on the attendee list too"
    );
    assert_eq!(as_(EventRole::Alone, None, true), Role::Organiser);
    assert_eq!(as_(EventRole::Alone, None, false), Role::ReadOnly);
}

#[test]
fn a_guest_s_panel_carries_the_banner_and_the_organiser_s_does_not() {
    let event = occurrence(
        "api",
        "Harbor API review",
        (14, 0),
        (15, 0),
        Reply::Accepted,
    );
    let me = ["ada@example.com".to_owned()];
    let guest = panel(&about(&event, &detail(Some("ACCEPTED"), ""), &me), &linux());
    assert_eq!(
        guest.banner.as_deref(),
        Some(
            "You\u{2019}re a guest; Lena Park organises this. Your reply, reminders and private \
             note are yours to change. A new time or new guests go to Lena as a proposal."
        )
    );
    let own = panel(&about(&event, &detail(None, ""), &me), &linux());
    assert_eq!(own.banner, None);

    let mut noted = detail(Some("ACCEPTED"), "");
    noted.private_note = Some("Ask about the rate limits".to_owned());
    let note = panel(&about(&event, &noted, &me), &linux())
        .private_note
        .expect("what the guest noted");
    assert_eq!(
        (
            note.heading.as_str(),
            note.text.as_str(),
            note.said.as_str()
        ),
        (
            "Only you see this",
            "Ask about the rate limits",
            "Private note, kept in Postio and never sent"
        )
    );
}

#[test]
fn day_s_panel_says_where_when_who_and_the_verbs_a_guest_has() {
    let mut shown = detail(
        Some("ACCEPTED"),
        "https://meet.example.com/harbor-api \u{b7} Room 3B",
    );
    shown.call = Some("https://meet.example.com/harbor-api".to_owned());
    let event = occurrence(
        "api",
        "Harbor API review",
        (14, 0),
        (15, 0),
        Reply::Accepted,
    );
    let me = ["ada@example.com".to_owned()];
    let panel = panel(&about(&event, &shown, &me), &linux());

    assert_eq!(
        panel.calendar_line,
        "Harbor team \u{b7} ada@example.com \u{b7} you\u{2019}re a guest"
    );
    assert_eq!(panel.when, "Today, 14:00\u{2013}15:00");
    assert_eq!(panel.countdown.as_deref(), Some("starts in 2h 40m"));
    let verbs: Vec<(&str, Option<&str>)> = panel
        .verbs
        .iter()
        .map(|verb| (verb.label.as_str(), verb.key.as_deref()))
        .collect();
    assert_eq!(
        verbs,
        [
            ("Join", Some("ctrl+j")),
            ("Email Lena", Some("E")),
            ("Propose a time", Some("p")),
            ("Private note", Some("ctrl+e")),
            ("Decline", Some("Y"))
        ]
    );
    assert_eq!(panel.private_note, None, "nothing noted yet");
    assert_eq!(panel.people_heading.as_deref(), Some("People \u{b7} 4"));
    let people: Vec<(&str, &str, &str, &str)> = panel
        .people
        .iter()
        .map(|row| {
            (
                row.initials.as_str(),
                row.name.as_str(),
                row.note.as_str(),
                row.answer.as_str(),
            )
        })
        .collect();
    assert_eq!(
        people,
        [
            ("LP", "Lena Park", "organiser", "accepted"),
            ("BA", "Ben Adeyemi", "", "accepted"),
            ("AR", "Ana Ruiz", "", "maybe"),
            ("AD", "You", "", "no reply"),
        ]
    );
    assert!(panel.people[2].tentative, "maybe is drawn as a warning");
    let places: Vec<(bool, &str, &str)> = panel
        .where_rows
        .iter()
        .map(|row| (row.call, row.text.as_str(), row.note.as_str()))
        .collect();
    assert_eq!(
        places,
        [
            (true, "meet.example.com/harbor-api", "Video call"),
            (false, "Room 3B", ""),
        ]
    );
}

#[test]
fn the_panel_of_an_invitation_offers_its_answers_and_one_s_own_event_its_edit() {
    let me: [String; 0] = [];
    let event = occurrence(
        "api",
        "Harbor API review",
        (14, 0),
        (15, 0),
        Reply::NeedsAction,
    );
    let asked = detail(Some("NEEDS-ACTION"), "");
    let labels = |detail: &EventDetail| -> Vec<(CommandId, String)> {
        panel(&about(&event, detail, &me), &linux())
            .verbs
            .into_iter()
            .map(|verb| (verb.command, verb.label))
            .collect()
    };
    assert_eq!(
        labels(&asked),
        [
            (CommandId::AcceptInvite, "Accept".to_owned()),
            (CommandId::TentativeInvite, "Maybe".to_owned()),
            (CommandId::DeclineInvite, "Decline".to_owned()),
            (CommandId::EmailAttendees, "Email attendees".to_owned()),
        ]
    );
    let mut own = detail(None, "Room 2");
    own.organiser = None;
    own.attendees.clear();
    assert_eq!(labels(&own), [(CommandId::EditEvent, "Edit".to_owned())]);
    let own_panel = panel(&about(&event, &own, &me), &linux());
    assert_eq!(
        own_panel.calendar_line,
        "Harbor team \u{b7} ada@example.com"
    );
    assert_eq!(own_panel.people_heading, None);
    assert_eq!(own_panel.empty, None, "it has a place");
    own.entry.location.clear();
    let bare = panel(&about(&event, &own, &me), &linux());
    assert_eq!(bare.empty.as_deref(), Some("No guests and no place set"));
}

#[test]
fn the_countdown_says_how_long_until_it_starts_or_ends_and_nothing_once_over() {
    let me: [String; 0] = [];
    let event = occurrence("api", "Harbor API review", (14, 0), (15, 0), Reply::None);
    let shown = detail(None, "");
    let at_time = |now| {
        panel(
            &About {
                now,
                ..about(&event, &shown, &me)
            },
            &linux(),
        )
        .countdown
    };
    assert_eq!(at_time(at(28, 13, 59)).as_deref(), Some("starts in 1m"));
    assert_eq!(at_time(at(28, 14, 20)).as_deref(), Some("ends in 40m"));
    assert_eq!(at_time(at(28, 15, 0)), None);
    assert_eq!(
        at_time(at(26, 14, 0)),
        None,
        "two days ahead the day says it"
    );
}

#[test]
fn the_invitation_popover_names_the_overlaps_who_is_going_and_its_keys() {
    let me = ["ada@example.com".to_owned()];
    let asked = detail(Some("NEEDS-ACTION"), "Room 3B");
    let event = occurrence(
        "design",
        "Harbor API review",
        (14, 0),
        (15, 0),
        Reply::NeedsAction,
    );
    let events = [
        event.clone(),
        occurrence("platform", "Platform sync", (14, 30), (15, 0), Reply::None),
        occurrence(
            "other",
            "Their standup",
            (13, 30),
            (14, 15),
            Reply::Accepted,
        ),
        occurrence("after", "Debrief", (15, 0), (15, 30), Reply::None),
    ];
    let popover = invitation(&about(&event, &asked, &me), &events, &linux());

    assert_eq!(
        popover.calendar_line,
        "Harbor team \u{b7} ada@example.com \u{b7} invitation, not answered"
    );
    assert_eq!(
        popover.when,
        "Today, 14:00\u{2013}15:00 \u{b7} Room 3B \u{b7} from Lena Park"
    );
    assert_eq!(
        popover.overlaps_heading.as_deref(),
        Some("Overlaps 2 events")
    );
    let overlaps: Vec<(&str, &str, bool)> = popover
        .overlaps
        .iter()
        .map(|overlap| (overlap.title.as_str(), overlap.time.as_str(), overlap.mine))
        .collect();
    assert_eq!(
        overlaps,
        [
            ("Platform sync", "14:30\u{2013}15:00 \u{b7} Work", true),
            ("Their standup", "13:30\u{2013}14:15 \u{b7} Work", false),
        ],
        "an event that only touches its end does not overlap"
    );
    assert_eq!(
        popover.people_heading.as_deref(),
        Some("4 invited \u{b7} 2 going")
    );
    let verbs: Vec<(&str, Option<&str>, bool)> = popover
        .verbs
        .iter()
        .map(|verb| (verb.label.as_str(), verb.key.as_deref(), verb.primary))
        .collect();
    assert_eq!(
        verbs,
        [
            ("Accept", Some("y"), true),
            ("Maybe", Some("alt+y"), false),
            ("Decline", Some("Y"), false),
        ]
    );
    let keys: Vec<(&str, &str)> = popover
        .keys
        .iter()
        .map(|hint| (hint.key.as_str(), hint.label.as_str()))
        .collect();
    assert_eq!(
        keys,
        [
            ("y", "accept"),
            ("alt+y", "maybe"),
            ("Y", "decline"),
            ("v", "move the conflict"),
            ("Escape", "close"),
        ]
    );
    assert_eq!(
        popover
            .move_key
            .as_ref()
            .map(|hint| (hint.key.as_str(), hint.label.as_str())),
        Some(("v", "move it")),
        "the overlap the person organises teaches its key"
    );
}

#[test]
fn day_s_panel_lists_related_mail_and_the_popover_its_invitation() {
    use postio_model::calendar::RelatedMail;
    let me = ["ada@example.com".to_owned()];
    let mail = |id: i64, subject: &str, hour: i8| RelatedMail {
        message: postio_model::ids::MessageId::new(id),
        subject: subject.to_owned(),
        from: "Lena Park".to_owned(),
        at: at(27, hour, 5),
    };
    let mut asked = detail(Some("NEEDS-ACTION"), "Room 3B");
    asked.invitation = Some(postio_model::ids::MessageId::new(4));
    asked.related = vec![
        mail(4, "Invitation: Harbor API review", 9),
        mail(9, "Harbor API review", 16),
    ];
    let event = occurrence(
        "design",
        "Harbor API review",
        (14, 0),
        (15, 0),
        Reply::NeedsAction,
    );

    let shown = panel(&about(&event, &asked, &me), &linux());
    assert_eq!(shown.related_heading.as_deref(), Some("Related mail"));
    assert_eq!(
        shown
            .related
            .iter()
            .map(|row| (row.subject.as_str(), row.detail.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                "Invitation: Harbor API review",
                "Lena Park \u{b7} Yesterday, 09:05"
            ),
            ("Harbor API review", "Lena Park \u{b7} Yesterday, 16:05"),
        ]
    );

    let popover = invitation(
        &about(&event, &asked, &me),
        std::slice::from_ref(&event),
        &linux(),
    );
    assert_eq!(
        popover.mail.map(|row| row.subject),
        Some("Invitation: Harbor API review".to_owned()),
        "In your mail is the invitation itself"
    );

    asked.related.clear();
    let bare = panel(&about(&event, &asked, &me), &linux());
    assert_eq!(bare.related_heading, None, "no heading over nothing");
}

#[test]
fn an_event_with_a_call_offers_join_and_a_plain_link_is_not_a_call() {
    let me = ["ada@example.com".to_owned()];
    let event = occurrence(
        "design",
        "Harbor API review",
        (14, 0),
        (15, 0),
        Reply::Accepted,
    );
    let mut with_call = detail(Some("ACCEPTED"), "Room 3B");
    with_call.call = Some("https://meet.google.com/abc-defg-hij".to_owned());
    let shown = panel(&about(&event, &with_call, &me), &linux());
    let join = shown
        .verbs
        .iter()
        .find(|verb| verb.command == CommandId::JoinCall)
        .expect("Join is offered");
    assert_eq!(join.label, "Join");
    assert_eq!(join.key.as_deref(), Some("ctrl+j"));
    assert_eq!(
        shown
            .where_rows
            .first()
            .map(|row| (row.call, row.text.as_str())),
        Some((true, "meet.google.com/abc-defg-hij"))
    );

    let mut doc = detail(Some("ACCEPTED"), "https://example.com/agenda");
    doc.call = None;
    let shown = panel(&about(&event, &doc, &me), &linux());
    assert!(
        shown
            .verbs
            .iter()
            .all(|verb| verb.command != CommandId::JoinCall),
        "no Join without a call"
    );
    assert!(
        shown.where_rows.iter().all(|row| !row.call),
        "a document link is a place, not a video call: {:?}",
        shown.where_rows
    );
}

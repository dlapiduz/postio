use crate::search_support::{asks, shown};
use postio_config::paths::Platform;
use postio_core::{Command, CommandId};
use postio_focus::{
    Effect, FocusController, Input, Intent, Policy, Reply, Request, RowFacts, Rows, SurfaceKind,
};
use postio_model::listing::{MessageSummary, ThreadSummary};
use postio_model::{
    AddressId, Contact, ContactAddress, ContactArrival, ContactGlance, ContactId, ContactStats,
    EmailAddress, MessageId, OpenItem, OpenSide, ThreadId,
};
use postio_ui::contact_popover::PopoverView;
use postio_ui::focus_list::FocusRow;
use postio_ui::keymap::KeyContext;

struct List;

impl Rows for List {
    fn len(&self) -> u32 {
        1
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        self.row(position).map(|row| RowFacts::of(&row))
    }
    fn position_of(&self, id: MessageId) -> Option<u32> {
        (id == MessageId::new(42)).then_some(0)
    }
    fn row(&self, position: u32) -> Option<FocusRow> {
        (position == 0).then(|| {
            let at = jiff::civil::datetime(2026, 9, 28, 9, 0, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp();
            FocusRow::conversation(ThreadSummary {
                id: Some(ThreadId::new(7)),
                representative: MessageSummary {
                    validation_code: None,
                    id: MessageId::new(42),
                    thread: Some(ThreadId::new(7)),
                    from: Some(EmailAddress::new(Some("Ada Moreno"), "ada@example.com")),
                    subject: Some("Quarterly review".to_owned()),
                    preview: None,
                    received_at: at,
                    seen: false,
                    flagged: false,
                    answered: false,
                    send_state: None,
                    send_at: None,
                    has_attachments: false,
                    thread_count: 1,
                    to: Vec::new(),
                },
                subject: Some("Quarterly review".to_owned()),
                participants: Vec::new(),
                message_count: 1,
                unread_count: 1,
                flagged: false,
                has_attachments: false,
                last_at: at,
                marker: None,
                copies: Vec::new(),
                muted: None,
                blocked: false,
            })
        })
    }
}

fn ready() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Apple,
    )));
    let _ = focus.landed(&List, true);
    focus
}

fn drawn(effects: &[Effect]) -> Option<PopoverView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::ContactPopover(view) => Some(*view),
            _ => None,
        })
}

fn run(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), &List)
}

fn ada(arrival: Option<ContactArrival>) -> ContactGlance {
    let mut person = Contact::new(ContactAddress::new(
        AddressId::new(1),
        EmailAddress::new(Some("Ada Moreno"), "ada@example.com"),
    ));
    person.id = ContactId::new(7);
    person.title = Some("Finance lead".to_owned());
    person.organization = Some("Northwind Partners".to_owned());
    ContactGlance {
        person,
        stats: ContactStats {
            messages: 431,
            from_you: 88,
            opened: 400,
            last: Some(jiff::Timestamp::now()),
            months: Vec::new(),
            recent: Vec::new(),
        },
        open: vec![OpenItem {
            side: OpenSide::WaitingOnYou,
            text: "Approve the Q3 numbers by Friday".to_owned(),
            message: MessageId::new(42),
        }],
        arrival,
        default_arrival: ContactArrival::Inbox,
        introduction: None,
    }
}

fn open(focus: &mut FocusController, arrival: Option<ContactArrival>) -> PopoverView {
    let effects = run(focus, CommandId::ContactPopover);
    let [(ticket, Request::ContactGlance { stamp, .. })] = asks(&effects)[..] else {
        panic!("the host is asked: {effects:?}");
    };
    let effects = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactGlance {
                stamp,
                glance: Ok(Some(Box::new(ada(arrival)))),
            },
        ),
        &List,
    );
    drawn(&effects).expect("the popover is drawn")
}

fn on(view: &PopoverView) -> Vec<&str> {
    view.arrival
        .iter()
        .filter(|option| option.on)
        .map(|option| option.label.as_str())
        .collect()
}

#[test]
fn i_asks_about_the_rows_sender_and_draws_nothing_until_it_is_answered() {
    let mut focus = ready();
    let effects = run(&mut focus, CommandId::ContactPopover);
    assert!(
        matches!(
            &asks(&effects)[..],
            [(_, Request::ContactGlance { address, .. })] if address == "ada@example.com"
        ),
        "{effects:?}"
    );
    assert!(drawn(&effects).is_none(), "nothing to draw yet");
    assert_eq!(focus.key_context(), KeyContext::ContactPopover);
}

#[test]
fn the_answer_is_drawn_with_the_person_their_counts_and_what_is_open() {
    let mut focus = ready();
    let view = open(&mut focus, None);
    assert_eq!(view.name, "Ada Moreno");
    assert_eq!(view.role, "Finance lead, Northwind Partners");
    assert_eq!(view.tiles[0].value, "431");
    assert_eq!(view.open[0].label, "Waiting on you");
    assert_eq!(on(&view), ["Inbox"]);
    assert_eq!(focus.key_context(), KeyContext::ContactPopover);
}

#[test]
fn a_click_on_a_name_asks_about_that_address_whatever_row_the_cursor_is_on() {
    let mut focus = ready();
    let effects = focus.handle_on(
        Input::ContactPopoverAt("grace@example.com".to_owned()),
        &List,
    );
    assert!(
        matches!(
            &asks(&effects)[..],
            [(_, Request::ContactGlance { address, .. })] if address == "grace@example.com"
        ),
        "{effects:?}"
    );
}

#[test]
fn the_arrows_change_where_mail_arrives_at_once_and_stop_at_the_ends() {
    let mut focus = ready();
    let _ = open(&mut focus, None);

    let effects = run(&mut focus, CommandId::ContactArrivalNext);
    assert!(
        matches!(
            &asks(&effects)[..],
            [(_, Request::Post(Command::ContactSetArrival { address, arrival }))]
                if address == "ada@example.com" && *arrival == Some(ContactArrival::Digest)
        ),
        "the change is a command: {effects:?}"
    );
    assert_eq!(on(&drawn(&effects).expect("redrawn at once")), ["Digest"]);

    let effects = run(&mut focus, CommandId::ContactArrivalNext);
    assert_eq!(on(&drawn(&effects).unwrap()), ["Filtered out"]);
    let effects = run(&mut focus, CommandId::ContactArrivalPrev);
    assert_eq!(on(&drawn(&effects).unwrap()), ["Digest"]);

    let mut focus = ready();
    let _ = open(&mut focus, Some(ContactArrival::Blocked));
    let effects = run(&mut focus, CommandId::ContactArrivalNext);
    assert!(
        asks(&effects).is_empty(),
        "Blocked is the line's end: {effects:?}"
    );
}

#[test]
fn blocking_puts_the_popover_away_and_moves_what_they_already_sent_at_once() {
    let mut focus = ready();
    let view = open(&mut focus, Some(ContactArrival::Filtered));
    assert_eq!(
        view.arrival.last().map(|option| option.label.as_str()),
        Some("Blocked")
    );

    let effects = run(&mut focus, CommandId::ContactArrivalNext);
    assert!(
        matches!(
            &asks(&effects)[..],
            [
                (_, Request::Post(Command::ContactSetArrival { address, arrival })),
                (_, Request::Post(Command::BlockSweep { address: swept })),
            ] if address == "ada@example.com"
                && swept == "ada@example.com"
                && *arrival == Some(ContactArrival::Blocked)
        ),
        "the block and the move are made at once: {effects:?}"
    );
    let intents = shown(&effects);
    assert!(
        intents.contains(&Intent::CloseSurface(SurfaceKind::ContactPopover)),
        "{intents:?}"
    );
    assert!(
        !intents
            .iter()
            .any(|intent| matches!(intent, Intent::Confirm(_))),
        "nothing is asked: {intents:?}"
    );
}

#[test]
fn a_click_on_a_segment_does_what_the_arrow_does() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let effects = focus.handle_on(Input::ContactArrival(ContactArrival::Filtered), &List);
    assert!(matches!(
        &asks(&effects)[..],
        [(_, Request::Post(Command::ContactSetArrival { arrival, .. }))]
            if *arrival == Some(ContactArrival::Filtered)
    ));
    assert_eq!(on(&drawn(&effects).unwrap()), ["Filtered out"]);
}

#[test]
fn zero_goes_back_to_the_default_rules() {
    let mut focus = ready();
    let _ = open(&mut focus, Some(ContactArrival::Digest));
    let effects = run(&mut focus, CommandId::ContactSetArrival);
    assert!(matches!(
        &asks(&effects)[..],
        [(_, Request::Post(Command::ContactSetArrival { address, arrival: None }))]
            if address == "ada@example.com"
    ));
    assert_eq!(on(&drawn(&effects).unwrap()), ["Inbox"]);
}

#[test]
fn return_is_all_their_mail_through_the_search_it_would_type() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let effects = run(&mut focus, CommandId::ContactShowMail);
    let intents = shown(&effects);
    assert!(
        intents.contains(&Intent::CloseSurface(SurfaceKind::ContactPopover)),
        "{intents:?}"
    );
    assert!(
        intents.iter().any(|intent| matches!(
            intent,
            Intent::OpenBar { text, .. } if text == "with:ada@example.com"
        )),
        "{intents:?}"
    );
}

#[test]
fn c_writes_to_them_and_the_popover_goes() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let effects = run(&mut focus, CommandId::ContactCompose);
    let intents = shown(&effects);
    assert!(intents.contains(&Intent::WriteTo("ada@example.com".to_owned())));
    assert!(intents.contains(&Intent::CloseSurface(SurfaceKind::ContactPopover)));
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn escape_puts_it_away_and_the_keyboard_goes_home() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let effects = run(&mut focus, CommandId::Back);
    let intents = shown(&effects);
    assert!(intents.contains(&Intent::CloseSurface(SurfaceKind::ContactPopover)));
    assert!(intents.contains(&Intent::KeyboardHome));
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn other_keys_do_nothing_under_the_popover() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    for command in [CommandId::Archive, CommandId::NextMessage] {
        let effects = run(&mut focus, command);
        assert!(
            shown(&effects).is_empty() && asks(&effects).is_empty(),
            "{command:?}: {effects:?}"
        );
        assert_eq!(focus.key_context(), KeyContext::ContactPopover);
    }
}

#[test]
fn nobody_at_that_address_means_no_popover() {
    let mut focus = ready();
    let effects = run(&mut focus, CommandId::ContactPopover);
    let [(ticket, Request::ContactGlance { stamp, .. })] = asks(&effects)[..] else {
        panic!("asked");
    };
    let effects = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactGlance {
                stamp,
                glance: Ok(None),
            },
        ),
        &List,
    );
    assert!(drawn(&effects).is_none());
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn an_answer_for_a_popover_already_put_away_is_dropped() {
    let mut focus = ready();
    let effects = run(&mut focus, CommandId::ContactPopover);
    let [(ticket, Request::ContactGlance { stamp, .. })] = asks(&effects)[..] else {
        panic!("asked");
    };
    let _ = run(&mut focus, CommandId::Back);
    let effects = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactGlance {
                stamp,
                glance: Ok(Some(Box::new(ada(None)))),
            },
        ),
        &List,
    );
    assert!(drawn(&effects).is_none(), "{effects:?}");
    assert_eq!(focus.key_context(), KeyContext::List);
}

#[test]
fn a_click_away_forgets_it_without_a_close_echo() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let _ = focus.handle_on(Input::SurfaceClosed(SurfaceKind::ContactPopover), &List);
    assert_eq!(focus.key_context(), KeyContext::List);
    let effects = run(&mut focus, CommandId::ContactArrivalNext);
    assert!(asks(&effects).is_empty(), "nothing is open to change");
}

#[test]
fn a_sender_the_default_rules_filter_starts_on_filtered_out_and_the_arrow_goes_from_there() {
    let mut focus = ready();
    let effects = run(&mut focus, CommandId::ContactPopover);
    let [(ticket, Request::ContactGlance { stamp, .. })] = asks(&effects)[..] else {
        panic!("asked");
    };
    let mut glance = ada(None);
    glance.default_arrival = ContactArrival::Filtered;
    let effects = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactGlance {
                stamp,
                glance: Ok(Some(Box::new(glance))),
            },
        ),
        &List,
    );
    assert_eq!(on(&drawn(&effects).unwrap()), ["Filtered out"]);
    let effects = run(&mut focus, CommandId::ContactArrivalPrev);
    assert_eq!(on(&drawn(&effects).unwrap()), ["Digest"]);
}

#[test]
fn open_card_is_enabled_and_opens_the_contacts_view_on_the_person() {
    let mut focus = ready();
    let view = open(&mut focus, None);
    let card = view
        .actions
        .iter()
        .find(|action| action.label == "Open card")
        .unwrap();
    assert!(card.enabled, "the Contacts view exists on the Mac");
    let effects = run(&mut focus, CommandId::ContactOpenCard);
    let intents = shown(&effects);
    assert!(intents.contains(&Intent::CloseSurface(SurfaceKind::ContactPopover)));
    assert_eq!(focus.key_context(), KeyContext::Contacts);
    let asked: Vec<Request> = asks(&effects)
        .into_iter()
        .map(|(_, request)| request)
        .collect();
    assert!(asked.contains(&Request::ContactsOverview));
    assert!(
        asked.iter().any(|request| matches!(
            request,
            Request::ContactsFiltered { text, .. } if text == "ada@example.com"
        )),
        "the list is found down to them: {asked:?}"
    );
}

fn jonas() -> ContactGlance {
    let mut glance = ada(None);
    glance.person.saved_at = None;
    glance.introduction = Some(postio_model::Introduction {
        details: postio_model::SignatureDetails {
            name: None,
            title: Some("Partnerships".into()),
            company: Some("Harbor Data Co.".into()),
            phones: vec!["+1 555 0142".into()],
            websites: Vec::new(),
        },
        last_at: Some(jiff::Timestamp::now()),
        with: vec!["Ben Adeyemi".into()],
    });
    glance
}

fn open_jonas(focus: &mut FocusController) -> PopoverView {
    let effects = run(focus, CommandId::ContactPopover);
    let [(ticket, Request::ContactGlance { stamp, .. })] = asks(&effects)[..] else {
        panic!("the host is asked: {effects:?}");
    };
    let effects = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactGlance {
                stamp,
                glance: Ok(Some(Box::new(jonas()))),
            },
        ),
        &List,
    );
    drawn(&effects).expect("the popover is drawn")
}

#[test]
fn a_sender_not_yet_saved_gets_the_introduction_and_its_three_actions() {
    let mut focus = ready();
    let view = open_jonas(&mut focus);
    let intro = view.intro.expect("an introduction");
    assert!(intro.status.starts_with("Not saved yet."));
    assert_eq!(
        view.actions
            .iter()
            .map(|a| a.label.as_str())
            .collect::<Vec<_>>(),
        ["Add contact", "Not now", "Ignore sender"]
    );
}

#[test]
fn add_contact_saves_the_sender_with_their_signature_and_closes() {
    let mut focus = ready();
    open_jonas(&mut focus);
    let effects = run(&mut focus, CommandId::ContactAdd);
    let [
        (
            _,
            Request::Post(Command::ContactEdit {
                action: postio_core::ContactEditAction::AddSender { address, details },
            }),
        ),
    ] = &asks(&effects)[..]
    else {
        panic!("one add is posted: {effects:?}");
    };
    assert_eq!(address, "ada@example.com");
    assert_eq!(details.title.as_deref(), Some("Partnerships"));
    assert!(focus.top_surface().is_none(), "the popover is put away");
}

#[test]
fn ignore_sender_is_a_command_and_not_now_is_escape() {
    let mut focus = ready();
    open_jonas(&mut focus);
    let effects = run(&mut focus, CommandId::ContactIgnore);
    assert!(matches!(
        &asks(&effects)[..],
        [(
            _,
            Request::Post(Command::ContactEdit {
                action: postio_core::ContactEditAction::Ignore { ignored: true, .. }
            })
        )]
    ));
    open_jonas(&mut focus);
    let effects = run(&mut focus, CommandId::Back);
    assert!(asks(&effects).is_empty(), "Not now sends nothing");
    assert!(focus.top_surface().is_none());
}

#[test]
fn add_contact_on_a_saved_person_does_nothing() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let effects = run(&mut focus, CommandId::ContactAdd);
    assert!(asks(&effects).is_empty(), "{effects:?}");
}

#[test]
fn a_change_to_the_people_while_it_is_up_asks_about_the_sender_again() {
    // An undo of the arrival just chosen reaches the people as a change; the popover must say what
    // is true now.
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let effects = focus.handle(Input::Event(postio_core::Event::ContactsChanged {
        names_changed: false,
    }));
    assert!(
        asks(&effects)
            .iter()
            .any(|(_, request)| matches!(request, Request::ContactGlance { address, .. } if address == "ada@example.com")),
        "{effects:?}"
    );
}

#[test]
fn a_late_read_does_not_undo_the_arrow_pressed_after_it_was_asked() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let _ = run(&mut focus, CommandId::ContactArrivalNext);
    let effects = focus.handle(Input::Event(postio_core::Event::ContactsChanged {
        names_changed: false,
    }));
    let [(ticket, Request::ContactGlance { stamp, .. })] = asks(&effects)[..] else {
        panic!("the change is read again: {effects:?}");
    };
    let _ = run(&mut focus, CommandId::ContactArrivalNext);
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactGlance {
                stamp,
                glance: Ok(Some(Box::new(ada(Some(ContactArrival::Digest))))),
            },
        ),
        &List,
    );
    let effects = run(&mut focus, CommandId::ContactArrivalNext);
    assert!(
        asks(&effects)
            .iter()
            .any(|(_, request)| matches!(request, Request::Post(Command::BlockSweep { .. }))),
        "the third arrow reaches Blocked: {effects:?}"
    );
}

#[test]
fn a_read_of_the_first_arrow_s_write_does_not_undo_the_second() {
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let _ = run(&mut focus, CommandId::ContactArrivalNext);
    let _ = run(&mut focus, CommandId::ContactArrivalNext);
    let effects = focus.handle(Input::Event(postio_core::Event::ContactsChanged {
        names_changed: false,
    }));
    let [(ticket, Request::ContactGlance { stamp, .. })] = asks(&effects)[..] else {
        panic!("the change is read again: {effects:?}");
    };
    let effects = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactGlance {
                stamp,
                glance: Ok(Some(Box::new(ada(Some(ContactArrival::Digest))))),
            },
        ),
        &List,
    );
    assert_eq!(
        on(&drawn(&effects).expect("the read is drawn")),
        ["Filtered out"],
        "the second arrow's choice stays"
    );
    let effects = run(&mut focus, CommandId::ContactArrivalNext);
    assert!(
        asks(&effects)
            .iter()
            .any(|(_, request)| matches!(request, Request::Post(Command::BlockSweep { .. }))),
        "the third arrow reaches Blocked: {effects:?}"
    );
}

#[test]
fn undo_over_the_popover_is_the_apps_undo_and_not_swallowed() {
    // The arrival just chosen has a toast whose Undo is this key; the popover
    // is not what undoes it, the app's stack is.
    let mut focus = ready();
    let _ = open(&mut focus, None);
    let effects = run(&mut focus, CommandId::Undo);
    assert!(
        asks(&effects)
            .iter()
            .any(|(_, request)| matches!(request, Request::Post(Command::Undo))),
        "{effects:?}"
    );
}

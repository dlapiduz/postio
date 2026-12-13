use crate::search_support::{asks, shown};
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{
    Effect, FocusController, Input, Intent, NoRows, Policy, Reply, Request, Section, SurfaceKind,
    Ticket,
};
use postio_model::ids::{AccountId, MessageId, ThreadId};
use postio_model::listing::MarkerKind;
use postio_model::today::NeedsYou;
use postio_ui::keymap::KeyContext;
use postio_ui::today::{PartKind, TodayScreen};

fn linux() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    focus
}

fn press(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), &NoRows)
}

fn sections(effects: &[Effect]) -> Vec<Section> {
    shown(effects)
        .into_iter()
        .filter_map(|intent| match intent {
            Intent::Section(section) => Some(section),
            _ => None,
        })
        .collect()
}

#[test]
fn go_to_today_shows_the_today_section_and_keeps_the_list_s_keys() {
    let mut focus = linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    assert_eq!(sections(&opened), [Section::Today]);
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));
    assert_eq!(focus.key_context(), KeyContext::List);
    assert_eq!(focus.section(), Section::Today);
}

#[test]
fn go_to_today_in_today_changes_nothing() {
    let mut focus = linux();
    let _ = press(&mut focus, CommandId::GoToToday);
    let again = press(&mut focus, CommandId::GoToToday);
    assert!(shown(&again).is_empty(), "{again:?}");
}

#[test]
fn mail_and_escape_leave_today_for_mail() {
    for leave in [CommandId::GoToMail, CommandId::Back] {
        let mut focus = linux();
        let _ = press(&mut focus, CommandId::GoToToday);
        let left = press(&mut focus, leave);
        assert!(shown(&left).contains(&Intent::CloseSurface(SurfaceKind::Today)));
        assert_eq!(sections(&left), [Section::Mail], "{leave:?}");
        assert_eq!(focus.top_surface(), None);
    }
}

#[test]
fn calendar_and_today_replace_each_other() {
    let mut focus = linux();
    let _ = press(&mut focus, CommandId::GoToCalendar);
    let today = press(&mut focus, CommandId::GoToToday);
    assert_eq!(focus.section(), Section::Today, "{today:?}");
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));

    let _ = press(&mut focus, CommandId::GoToCalendar);
    assert_eq!(focus.section(), Section::Calendar);
    assert_ne!(focus.top_surface(), Some(SurfaceKind::Today));
}

#[test]
fn a_mac_opens_today_as_linux_does() {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    assert!(
        focus.answers(CommandId::GoToToday),
        "the Mac's list hands the key over"
    );
    let effects = press(&mut focus, CommandId::GoToToday);
    assert!(
        shown(&effects).contains(&Intent::Section(Section::Today)),
        "{effects:?}"
    );
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));
}

fn mail(id: i64, kind: MarkerKind, sent: u32) -> NeedsYou {
    NeedsYou {
        message: MessageId::new(id),
        thread: Some(ThreadId::new(100 + id)),
        account: AccountId::new(1),
        kind,
        due_at: None,
        excerpt: None,
        subject: Some(format!("Subject {id}")),
        received_at: jiff::Timestamp::from_second(1_780_000_000 + id).unwrap(),
        sender: Some("Quinn".to_owned()),
        sender_address: Some("quinn@example.com".to_owned()),
        sender_sent_count: sent,
    }
}

fn asked_today(effects: &[Effect]) -> Option<(Ticket, u64)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::Today { stamp, .. } => Some((ticket, stamp)),
            _ => None,
        })
}

fn drawn(effects: &[Effect]) -> Option<TodayScreen> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Today(screen) => Some(*screen),
            _ => None,
        })
}

fn titles(screen: &TodayScreen, kind: PartKind) -> Vec<String> {
    screen
        .parts
        .iter()
        .find(|part| part.kind == kind)
        .map(|part| part.rows.iter().map(|row| row.title.clone()).collect())
        .unwrap_or_default()
}

fn ringed(screen: &TodayScreen) -> Option<String> {
    screen
        .parts
        .iter()
        .flat_map(|part| part.rows.iter())
        .find(|row| row.cursor)
        .map(|row| row.title.clone())
}

fn opened_with(needs: Vec<NeedsYou>) -> (FocusController, TodayScreen) {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(needs),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&answered).expect("drawn");
    (focus, screen)
}

#[test]
fn opening_draws_at_once_and_reads_the_store_for_what_needs_the_person() {
    let mut focus = linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    let screen = drawn(&opened).expect("drawn before the read comes back");
    assert!(!screen.loaded);
    assert!(asked_today(&opened).is_some());
}

#[test]
fn the_rows_arrive_in_the_rule_order_with_the_ring_on_the_first() {
    let (_, screen) = opened_with(vec![
        mail(1, MarkerKind::Todo, 0),
        mail(2, MarkerKind::Question, 0),
        mail(3, MarkerKind::Question, 5),
    ]);
    assert_eq!(
        titles(&screen, PartKind::NeedsYou),
        ["Subject 3", "Subject 2", "Subject 1"]
    );
    assert_eq!(ringed(&screen).as_deref(), Some("Subject 3"));
}

#[test]
fn j_and_k_walk_the_rows_and_stop_at_the_ends() {
    let (mut focus, _) = opened_with(vec![
        mail(1, MarkerKind::Question, 0),
        mail(2, MarkerKind::Question, 0),
    ]);
    let next = drawn(&press(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(ringed(&next).as_deref(), Some("Subject 2"));
    let end = drawn(&press(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(ringed(&end).as_deref(), Some("Subject 2"));
    let back = drawn(&press(&mut focus, CommandId::PrevMessage)).expect("redrawn");
    assert_eq!(ringed(&back).as_deref(), Some("Subject 1"));
}

#[test]
fn a_change_in_the_mail_reads_again_and_an_old_answer_is_ignored() {
    let (mut focus, _) = opened_with(vec![mail(1, MarkerKind::Question, 0)]);
    let changed = focus.handle_on(
        Input::Event(postio_core::Event::MessagesChanged {
            account: AccountId::new(1),
            messages: vec![MessageId::new(1)],
        }),
        &NoRows,
    );
    let (ticket, stamp) = asked_today(&changed).expect("asked again");
    let stale = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp: stamp - 1,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    assert!(drawn(&stale).is_none(), "an older read changes nothing");
    let fresh = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&fresh).expect("drawn");
    assert!(titles(&screen, PartKind::NeedsYou).is_empty());
}

#[test]
fn return_opens_the_row_s_message_and_escape_comes_back_to_today() {
    let (mut focus, _) = opened_with(vec![mail(7, MarkerKind::Question, 0)]);
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(
        shown(&opened)
            .iter()
            .any(|intent| matches!(intent, Intent::OpenMessage { message, .. } if *message == MessageId::new(7))),
        "{opened:?}"
    );
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Message));
    let _ = press(&mut focus, CommandId::Back);
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));
}

#[test]
fn a_verb_acts_on_the_row_the_ring_is_on_and_not_on_the_list_underneath() {
    let (mut focus, _) = opened_with(vec![
        mail(1, MarkerKind::Question, 0),
        mail(2, MarkerKind::Question, 0),
    ]);
    let _ = press(&mut focus, CommandId::NextMessage);
    let effects = press(&mut focus, CommandId::Archive);
    let acted = format!("{effects:?}");
    assert!(acted.contains("Threads([ThreadId(102)])"), "{acted}");
}

fn set_clock(focus: &mut FocusController, day: i8, hour: i8) {
    let at = jiff::civil::date(2026, 12, day)
        .at(hour, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a local time");
    let _ = focus.handle(Input::Clock(Some(at.clone())));
    let _ = focus.handle(Input::ClockTick(at));
}

#[test]
fn return_on_an_event_opens_it_in_calendar() {
    let mut focus = linux();
    set_clock(&mut focus, 7, 9);
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("asked");
    let start = jiff::civil::date(2026, 12, 7)
        .at(15, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("local")
        .timestamp();
    let event = postio_model::calendar::AgendaEntry {
        event: postio_model::ids::EventId::new(1),
        calendar: postio_model::ids::CalendarId::new(1),
        calendar_name: "Work".to_owned(),
        colour: None,
        title: "Vendor call".to_owned(),
        location: String::new(),
        start,
        end: start + jiff::SignedDuration::from_mins(45),
        all_day: false,
        floating: false,
        recurrence_id: None,
        status: postio_model::calendar::EventStatus::Confirmed,
        my_partstat: None,
        queued: false,
        conflict: false,
    };
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![mail(1, MarkerKind::Question, 0)]),
                events: Ok(vec![event]),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );

    let _ = press(&mut focus, CommandId::LastMessage);
    let calendar = press(&mut focus, CommandId::OpenMessage);
    assert_eq!(
        sections(&calendar),
        [Section::Calendar],
        "opening an event transitions straight to Calendar without flashing Mail: {calendar:?}"
    );
    assert_ne!(focus.section(), Section::Today);
}

#[test]
fn the_count_row_opens_mail_on_what_needs_the_person() {
    let many: Vec<NeedsYou> = (1..=22)
        .map(|id| mail(id, MarkerKind::Question, 0))
        .collect();
    let (mut focus, screen) = opened_with(many);
    assert_eq!(titles(&screen, PartKind::NeedsYou).len(), 21);
    let _ = press(&mut focus, CommandId::LastMessage);
    let more = press(&mut focus, CommandId::OpenMessage);
    assert_eq!(sections(&more).last(), Some(&Section::Mail), "{more:?}");
    assert_eq!(focus.top_surface(), None);
}

#[test]
fn a_new_day_reads_again_without_a_restart() {
    let mut focus = linux();
    set_clock(&mut focus, 7, 23);
    let _ = press(&mut focus, CommandId::GoToToday);
    let at = jiff::civil::date(2026, 12, 8)
        .at(0, 1, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a local time");
    let rolled = focus.handle(Input::ClockTick(at));
    assert!(asked_today(&rolled).is_some(), "{rolled:?}");
}

#[test]
fn pointing_at_a_row_moves_the_ring_there() {
    let (mut focus, _) = opened_with(vec![
        mail(1, MarkerKind::Question, 0),
        mail(2, MarkerKind::Question, 0),
    ]);
    let pointed = drawn(&focus.handle_on(Input::TodayPoint(1), &NoRows)).expect("redrawn");
    assert_eq!(ringed(&pointed).as_deref(), Some("Subject 2"));
    let past = focus.handle_on(Input::TodayPoint(9), &NoRows);
    assert!(drawn(&past).is_none());
}

fn asked_why(effects: &[Effect]) -> Option<(Ticket, u64, Vec<MessageId>)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::TodayWhy { stamp, messages } => Some((ticket, stamp, messages)),
            _ => None,
        })
}

#[test]
fn once_the_rows_are_read_the_why_is_asked_for_them_and_fills_in_when_it_arrives() {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![mail(1, MarkerKind::Question, 0)]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let first = drawn(&read).expect("the rows draw without waiting for the model");
    assert!(first.parts[0].rows[0].why.is_none());
    let (ticket, stamp, messages) = asked_why(&read).expect("the why is asked after the read");
    assert_eq!(messages, [MessageId::new(1)]);

    let filled = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::TodayWhy {
                stamp,
                lines: Ok(vec![(
                    MessageId::new(1),
                    postio_model::today::WhyLine {
                        why: "Asks for the slides".to_owned(),
                        quote: "Send the slides.".to_owned(),
                    },
                )]),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&filled).expect("redrawn");
    assert_eq!(
        screen.parts[0].rows[0].why.as_deref(),
        Some("Asks for the slides")
    );
}

#[test]
fn a_why_that_arrives_after_the_screen_was_read_again_is_ignored() {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let stale = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::TodayWhy {
                stamp: stamp + 1,
                lines: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    assert!(drawn(&stale).is_none());
}

#[test]
fn today_teaches_its_keys_in_a_footer_like_the_other_sections() {
    let (_, screen) = opened_with(vec![mail(1, MarkerKind::Question, 0)]);
    let labels: Vec<&str> = screen
        .footer
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert_eq!(
        labels,
        ["move", "open", "reply", "archive", "snooze", "back"]
    );
}

#[test]
fn pressing_a_row_with_a_why_opens_the_message_at_the_passage_it_quotes() {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![mail(7, MarkerKind::Question, 0)]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let (ticket, stamp, _) = asked_why(&read).expect("the why is asked");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::TodayWhy {
                stamp,
                lines: Ok(vec![(
                    MessageId::new(7),
                    postio_model::today::WhyLine {
                        why: "Asks for the slides".to_owned(),
                        quote: "Could you send me the slides?".to_owned(),
                    },
                )]),
            },
        ),
        &NoRows,
    );

    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(shown(&opened).contains(&Intent::Passage {
        message: MessageId::new(7),
        quote: "Could you send me the slides?".to_owned(),
    }));

    let (mut focus, _) = opened_with(vec![mail(7, MarkerKind::Question, 0)]);
    let plain = press(&mut focus, CommandId::OpenMessage);
    assert!(
        !shown(&plain)
            .iter()
            .any(|intent| matches!(intent, Intent::Passage { .. })),
        "a row with no why opens as any message does"
    );
}

fn parcel() -> postio_model::Order {
    postio_model::Order {
        id: postio_model::OrderId::new(1),
        account: AccountId::new(1),
        domain: "lamp-shop.example.test".to_owned(),
        merchant: None,
        number: Some("4821".to_owned()),
        status: postio_model::OrderStatus::Shipped,
        status_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
        latest: MessageId::new(55),
        arrival: None,
        dismissed_at: None,
        subject: None,
    }
}

#[test]
fn an_order_is_a_row_the_ring_reaches_and_opens_on_its_latest_message() {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(vec![parcel()]),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&read).expect("drawn");
    let kinds: Vec<_> = screen.parts.iter().map(|part| part.kind).collect();
    assert!(
        kinds.contains(&postio_ui::today::PartKind::OnTheWay),
        "{kinds:?}"
    );

    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(
        shown(&opened)
            .iter()
            .any(|intent| matches!(intent, Intent::OpenMessage { message, .. } if *message == MessageId::new(55))),
        "{:?}",
        shown(&opened)
    );
}

#[test]
fn done_on_an_order_dismisses_it_and_a_changed_store_reads_again() {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(vec![parcel()]),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );

    let done = press(&mut focus, CommandId::Archive);

    assert!(
        asks(&done).iter().any(|(_, request)| matches!(
            request,
            Request::Post(postio_core::Command::DismissOrder { order, dismissed: true })
                if *order == postio_model::OrderId::new(1)
        )),
        "{:?}",
        asks(&done)
    );
    let heard = focus.handle_on(
        Input::Event(postio_core::Event::ActionCompleted {
            description: "Dismissed 1 order".to_owned(),
            undoable: true,
        }),
        &NoRows,
    );
    assert!(asked_today(&heard).is_some(), "Today reads again");
}

fn today_read(
    needs: Vec<NeedsYou>,
    orders: Vec<postio_model::Order>,
) -> (FocusController, Vec<Effect>) {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(needs),
                events: Ok(Vec::new()),
                orders: Ok(orders),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    (focus, read)
}

fn asked_order(effects: &[Effect]) -> Option<(Ticket, u64, Vec<MessageId>)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::TodayOrder { stamp, messages } => Some((ticket, stamp, messages)),
            _ => None,
        })
}

#[test]
fn the_model_s_order_is_asked_after_the_rows_draw_and_reorders_them_when_it_arrives() {
    let (mut focus, read) = today_read(
        vec![
            mail(1, MarkerKind::Question, 5),
            mail(2, MarkerKind::Question, 1),
        ],
        Vec::new(),
    );
    let first = drawn(&read).expect("the rows draw without waiting for the model");
    assert_eq!(
        titles(&first, PartKind::NeedsYou),
        ["Subject 1", "Subject 2"]
    );
    let (ticket, stamp, messages) = asked_order(&read).expect("the order is asked after the read");
    assert_eq!(messages, [MessageId::new(1), MessageId::new(2)]);

    let reordered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::TodayOrder {
                stamp,
                order: Ok(vec![MessageId::new(2), MessageId::new(1)]),
            },
        ),
        &NoRows,
    );

    let screen = drawn(&reordered).expect("redrawn");
    assert_eq!(
        titles(&screen, PartKind::NeedsYou),
        ["Subject 2", "Subject 1"]
    );
    assert_eq!(
        ringed(&screen).as_deref(),
        Some("Subject 1"),
        "the ring stays on its row"
    );
}

#[test]
fn an_order_for_other_mail_than_is_on_screen_changes_nothing() {
    let (mut focus, read) = today_read(
        vec![
            mail(1, MarkerKind::Question, 5),
            mail(2, MarkerKind::Question, 1),
        ],
        Vec::new(),
    );
    let (ticket, stamp, _) = asked_order(&read).expect("asked");

    for order in [
        vec![MessageId::new(2)],
        vec![MessageId::new(2), MessageId::new(9)],
        Vec::new(),
    ] {
        let heard = focus.handle_on(
            Input::Reply(
                ticket,
                Reply::TodayOrder {
                    stamp,
                    order: Ok(order),
                },
            ),
            &NoRows,
        );
        assert!(drawn(&heard).is_none());
    }
    let stale = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::TodayOrder {
                stamp: stamp + 1,
                order: Ok(vec![MessageId::new(2), MessageId::new(1)]),
            },
        ),
        &NoRows,
    );
    assert!(drawn(&stale).is_none());
}

#[test]
fn an_order_row_draws_what_the_mail_says_about_arrival_when_it_is_read() {
    let (mut focus, read) = today_read(Vec::new(), vec![parcel()]);
    let (ticket, stamp, orders) = asks(&read)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::OrderReading { stamp, orders } => Some((ticket, stamp, orders)),
            _ => None,
        })
        .expect("the reading is asked after the read");
    assert_eq!(
        orders,
        [(postio_model::OrderId::new(1), MessageId::new(55))]
    );
    let before = drawn(&read).expect("drawn");
    assert!(!on_the_way(&before).contains("Friday"));

    let filled = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::OrderReading {
                stamp,
                lines: Ok(vec![(
                    postio_model::OrderId::new(1),
                    postio_model::OrderWords {
                        arrival: "arrive on Friday 12 June".to_owned(),
                        items: "a desk lamp".to_owned(),
                    },
                )]),
            },
        ),
        &NoRows,
    );

    let screen = drawn(&filled).expect("redrawn");
    let detail = on_the_way(&screen);
    assert!(detail.contains("arrive on Friday 12 June"), "{detail}");
    assert!(
        detail.ends_with("a desk lamp"),
        "the items sit beside the arrival: {detail}"
    );
    assert!(
        detail.contains("Shipped") || detail.contains("shipped"),
        "{detail}"
    );
}

fn on_the_way(screen: &TodayScreen) -> &str {
    let part = screen
        .parts
        .iter()
        .find(|part| part.kind == PartKind::OnTheWay)
        .expect("an On the way part");
    &part.rows[0].detail
}

fn owed() -> postio_model::Bill {
    postio_model::Bill {
        account: AccountId::new(1),
        message: MessageId::new(77),
        domain: "power.example.test".to_owned(),
        biller: None,
        amount: None,
        sent_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
        due: jiff::civil::date(2027, 1, 24),
    }
}

fn with_a_bill() -> (FocusController, Vec<Effect>) {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(vec![owed()]),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    (focus, read)
}

#[test]
fn a_bill_is_a_row_the_ring_reaches_and_opens_on_its_statement() {
    let (mut focus, read) = with_a_bill();
    let screen = drawn(&read).expect("drawn");
    assert!(
        screen
            .parts
            .iter()
            .any(|part| part.kind == postio_ui::today::PartKind::BillsDue)
    );

    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(
        shown(&opened)
            .iter()
            .any(|intent| matches!(intent, Intent::OpenMessage { message, .. } if *message == MessageId::new(77))),
        "{:?}",
        shown(&opened)
    );
}

#[test]
fn done_on_a_bill_dismisses_it_and_a_changed_store_reads_again() {
    let (mut focus, _) = with_a_bill();

    let done = press(&mut focus, CommandId::Archive);

    assert!(
        asks(&done).iter().any(|(_, request)| matches!(
            request,
            Request::Post(postio_core::Command::DismissBill { message, dismissed: true })
                if *message == MessageId::new(77)
        )),
        "{:?}",
        asks(&done)
    );
    let heard = focus.handle_on(
        Input::Event(postio_core::Event::ActionCompleted {
            description: "Dismissed 1 bill".to_owned(),
            undoable: true,
        }),
        &NoRows,
    );
    assert!(asked_today(&heard).is_some(), "Today reads again");
}

#[test]
fn when_the_row_under_the_cursor_goes_the_cursor_stays_near_it() {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![
                    mail(1, MarkerKind::Todo, 1),
                    mail(2, MarkerKind::Todo, 2),
                ]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(vec![owed()]),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    for _ in 0..3 {
        let _ = press(&mut focus, CommandId::NextMessage);
    }
    let _ = press(&mut focus, CommandId::Archive);
    let asked = focus.handle_on(
        Input::Event(postio_core::Event::ActionCompleted {
            description: "Dismissed 1 bill".to_owned(),
            undoable: true,
        }),
        &NoRows,
    );
    let (ticket, stamp) = asked_today(&asked).expect("Today reads again");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![
                    mail(1, MarkerKind::Todo, 1),
                    mail(2, MarkerKind::Todo, 2),
                ]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&read).expect("drawn");
    let on = screen
        .parts
        .iter()
        .flat_map(|part| part.rows.iter())
        .position(|row| row.cursor);
    assert_eq!(on, Some(1), "the cursor stays on the last row, not the top");
}

const MODEL: &str =
    "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n";

fn catching_up_linux() -> FocusController {
    let mut focus = linux();
    let config = postio_config::Config::from_toml_str(MODEL)
        .expect("a config")
        .focus;
    let _ = focus.handle(Input::Config(config));
    focus
}

fn asked_to_catch_up(effects: &[Effect]) -> Option<(Ticket, u64, bool)> {
    asks(effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::CatchUp { stamp, away } => Some((ticket, stamp, away)),
            _ => None,
        })
}

fn line(
    kind: postio_model::summary::ThreadKind,
    text: &str,
    number: u32,
    message: i64,
) -> postio_model::summary::ThreadStatement {
    postio_model::summary::ThreadStatement {
        kind,
        text: text.to_owned(),
        reference: postio_model::summary::SummaryReference {
            number,
            message: MessageId::new(message),
            excerpt: format!("passage {number}"),
        },
    }
}

fn a_brief() -> postio_client::protocol::CatchUpReply {
    use postio_model::summary::ThreadKind::{AskedOfYou, Decided};
    postio_client::protocol::CatchUpReply::Written {
        synopsis: postio_model::summary::ThreadSynopsis {
            statements: vec![
                line(AskedOfYou, "Budget \u{b7} Ada: Send the budget.", 2, 201),
                line(Decided, "Launch \u{b7} Grace: It moves to May.", 1, 200),
            ],
            newest: MessageId::new(201),
            used: 2,
            messages: 2,
        },
        model: "a-small-model".to_owned(),
        sources: Vec::new(),
        threads: Vec::new(),
        since: "2026-12-03T09:00:00Z".parse().expect("a time"),
        covered: 2,
        total: 2,
    }
}

fn answered_catch_up(
    focus: &mut FocusController,
    asking: &[Effect],
    answer: postio_client::protocol::CatchUpReply,
) -> Vec<Effect> {
    let (ticket, stamp, _) = asked_to_catch_up(asking).expect("the brief is asked for");
    focus.handle_on(
        Input::Reply(
            ticket,
            Reply::CaughtUp {
                stamp,
                answer: Ok(answer),
            },
        ),
        &NoRows,
    )
}

#[test]
fn without_a_model_today_asks_for_no_brief() {
    let mut focus = linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    assert!(asked_to_catch_up(&opened).is_none(), "{opened:?}");
}

#[test]
fn with_a_model_opening_today_asks_for_the_brief_only_if_the_person_was_away() {
    let mut focus = catching_up_linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    let (_, _, away) = asked_to_catch_up(&opened).expect("asked beside the store read");
    assert!(away, "the host stays quiet inside a day");
    assert!(
        drawn(&opened)
            .expect("drawn at once")
            .parts
            .iter()
            .all(|part| part.kind != PartKind::CatchUp),
        "nothing to show while it is read"
    );
}

#[test]
fn a_brief_lands_at_the_top_and_the_ring_stays_on_the_row_it_was_on() {
    let mut focus = catching_up_linux();
    set_clock(&mut focus, 7, 9);
    let opened = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&opened).expect("Today reads the store");
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![mail(1, MarkerKind::Question, 0)]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    assert_eq!(
        ringed(&drawn(&read).expect("drawn")).as_deref(),
        Some("Subject 1")
    );

    let landed = answered_catch_up(&mut focus, &opened, a_brief());
    let screen = drawn(&landed).expect("redrawn");
    assert_eq!(screen.parts[0].kind, PartKind::CatchUp);
    assert_eq!(screen.parts[0].note, "Since Thu: 1 decided, 1 asked of you");
    assert_eq!(
        titles(&screen, PartKind::CatchUp),
        [
            "Launch \u{b7} Grace: It moves to May.",
            "Budget \u{b7} Ada: Send the budget."
        ]
    );
    assert_eq!(screen.parts[0].rows[0].detail, "Decided");
    assert_eq!(
        ringed(&screen).as_deref(),
        Some("Subject 1"),
        "the ring did not jump when the brief came in above it"
    );
}

#[test]
fn nothing_new_or_a_model_that_is_not_answering_leaves_no_part() {
    for answer in [
        postio_client::protocol::CatchUpReply::Nothing {
            since: "2026-12-03T09:00:00Z".parse().expect("a time"),
            total: 0,
        },
        postio_client::protocol::CatchUpReply::NotAnswering {
            at: "the model".to_owned(),
        },
        postio_client::protocol::CatchUpReply::Off,
    ] {
        let mut focus = catching_up_linux();
        let opened = press(&mut focus, CommandId::GoToToday);
        let answered = answered_catch_up(&mut focus, &opened, answer.clone());
        let screen = drawn(&answered);
        assert!(
            screen.is_none_or(|screen| screen
                .parts
                .iter()
                .all(|part| part.kind != PartKind::CatchUp)),
            "{answer:?}"
        );
    }
}

#[test]
fn return_on_a_line_opens_its_message_at_the_passage_it_quotes() {
    let mut focus = catching_up_linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    let _ = answered_catch_up(&mut focus, &opened, a_brief());
    let _ = press(&mut focus, CommandId::FirstMessage);
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(
        shown(&opened).contains(&Intent::Passage {
            message: MessageId::new(200),
            quote: "passage 1".to_owned(),
        }),
        "{opened:?}"
    );
}

#[test]
fn leaving_and_coming_back_keeps_the_brief_without_asking_again() {
    let mut focus = catching_up_linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    let _ = answered_catch_up(&mut focus, &opened, a_brief());
    let _ = press(&mut focus, CommandId::Back);
    let again = press(&mut focus, CommandId::GoToToday);
    assert!(
        asked_to_catch_up(&again).is_none(),
        "the host moved its mark when it wrote the brief"
    );
    assert_eq!(
        titles(&drawn(&again).expect("drawn"), PartKind::CatchUp).len(),
        2
    );
}

#[test]
fn a_brief_that_arrives_after_the_person_left_waits_for_the_next_time() {
    let mut focus = catching_up_linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    let _ = press(&mut focus, CommandId::Back);
    let late = answered_catch_up(&mut focus, &opened, a_brief());
    assert!(drawn(&late).is_none(), "Today is closed: {late:?}");

    let again = press(&mut focus, CommandId::GoToToday);
    assert!(asked_to_catch_up(&again).is_none());
    assert_eq!(
        titles(&drawn(&again).expect("drawn"), PartKind::CatchUp).len(),
        2,
        "the host's mark had already moved"
    );
}

#[test]
fn return_on_the_row_for_the_rest_leaves_today_and_opens_the_whole_brief() {
    use postio_model::summary::ThreadKind::Context;
    let mut brief = a_brief();
    if let postio_client::protocol::CatchUpReply::Written { synopsis, .. } = &mut brief {
        synopsis.statements = (0..7)
            .map(|at| {
                line(
                    Context,
                    &format!("Thread {at}"),
                    at + 1,
                    300 + i64::from(at),
                )
            })
            .collect();
    }
    let mut focus = catching_up_linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    let landed = answered_catch_up(&mut focus, &opened, brief);
    let screen = drawn(&landed).expect("drawn");
    assert_eq!(titles(&screen, PartKind::CatchUp).len(), 6);

    let _ = press(&mut focus, CommandId::LastMessage);
    let more = press(&mut focus, CommandId::OpenMessage);
    assert!(shown(&more).contains(&Intent::CloseSurface(SurfaceKind::Today)));
    let (_, _, away) = asked_to_catch_up(&more).expect("the whole brief is asked for");
    assert!(!away, "asked for outright, as g h does");
}

fn a_wait(message: i64, subject: &str) -> postio_model::today::FollowUp {
    postio_model::today::FollowUp {
        message: MessageId::new(message),
        thread: ThreadId::new(message),
        subject: Some(subject.to_owned()),
        to: "Grace".to_owned(),
        sent_at: jiff::Timestamp::from_second(1_780_000_000).unwrap(),
    }
}

fn opened_with_follow_ups(
    waits: Vec<postio_model::today::FollowUp>,
) -> (FocusController, TodayScreen) {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(waits),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&answered).expect("drawn");
    (focus, screen)
}

#[test]
fn replies_still_awaited_are_a_part_that_hides_while_none_is() {
    let (_, none) = opened_with_follow_ups(Vec::new());
    assert!(
        none.parts
            .iter()
            .all(|part| part.kind != PartKind::FollowUps)
    );

    let (_, shown) = opened_with_follow_ups(vec![a_wait(7, "Venue")]);
    assert_eq!(titles(&shown, PartKind::FollowUps), ["Venue"]);
    assert_eq!(
        ringed(&shown).as_deref(),
        Some("Venue"),
        "the only row has the ring"
    );
}

#[test]
fn return_on_a_follow_up_opens_the_thread_it_waits_in() {
    let (mut focus, _) = opened_with_follow_ups(vec![a_wait(7, "Venue")]);
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(
        format!("{opened:?}").contains("MessageId(7)"),
        "the message the question was sent in opens: {opened:?}"
    );
}

#[test]
fn on_an_event_the_footer_offers_only_what_acts_on_an_event() {
    let mut focus = linux();
    set_clock(&mut focus, 7, 9);
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("asked");
    let start = jiff::civil::date(2026, 12, 7)
        .at(15, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("local")
        .timestamp();
    let event = postio_model::calendar::AgendaEntry {
        event: postio_model::ids::EventId::new(1),
        calendar: postio_model::ids::CalendarId::new(1),
        calendar_name: "Work".to_owned(),
        colour: None,
        title: "Vendor call".to_owned(),
        location: String::new(),
        start,
        end: start + jiff::SignedDuration::from_mins(45),
        all_day: false,
        floating: false,
        recurrence_id: None,
        status: postio_model::calendar::EventStatus::Confirmed,
        my_partstat: None,
        queued: false,
        conflict: false,
    };
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![mail(1, MarkerKind::Question, 0)]),
                events: Ok(vec![event]),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let labels = |screen: &TodayScreen| -> Vec<String> {
        screen
            .footer
            .iter()
            .map(|hint| hint.label.clone())
            .collect()
    };
    let on_mail = drawn(&press(&mut focus, CommandId::FirstMessage)).expect("drawn");
    assert!(
        labels(&on_mail).contains(&"reply".to_owned()),
        "{on_mail:?}"
    );
    let on_event = drawn(&press(&mut focus, CommandId::LastMessage)).expect("drawn");
    assert_eq!(labels(&on_event), ["move", "open", "back"]);
}

fn footer_labels(screen: &TodayScreen) -> Vec<String> {
    screen
        .footer
        .iter()
        .map(|hint| hint.label.clone())
        .collect()
}

#[test]
fn on_a_bill_the_footer_says_what_done_does() {
    let (_, read) = with_a_bill();
    let screen = drawn(&read).expect("drawn");
    let labels = footer_labels(&screen);
    assert_eq!(labels, ["move", "open", "dismiss bill", "back"]);
    let keys = screen
        .footer
        .iter()
        .find(|hint| hint.label == "dismiss bill")
        .map(|hint| hint.key.clone());
    assert_eq!(keys.as_deref(), Some("e"), "the key Done is on");
}

#[test]
fn on_an_order_the_footer_says_what_done_does() {
    let (_, read) = today_read(Vec::new(), vec![parcel()]);
    let screen = drawn(&read).expect("drawn");
    let labels = footer_labels(&screen);
    assert_eq!(labels, ["move", "open", "dismiss order", "back"]);
}

#[test]
fn a_message_opened_from_today_shows_the_reader_s_footer_not_today_s() {
    let (mut focus, _) = opened_with(vec![mail(7, MarkerKind::Question, 0)]);
    let opened = press(&mut focus, CommandId::OpenMessage);
    let footer = shown(&opened)
        .into_iter()
        .find_map(|intent| match intent {
            Intent::Footer(footer) => Some(footer),
            _ => None,
        })
        .expect("the open message draws its own footer over Today's");
    let labels: Vec<_> = footer
        .keys
        .iter()
        .map(|(_, label)| label.as_str())
        .collect();
    assert!(labels.contains(&"reply"), "{labels:?}");
    assert!(!labels.contains(&"open"), "{labels:?}");
}

fn a_booking(message: i64) -> postio_model::today::ComingUp {
    postio_model::today::ComingUp {
        message: MessageId::new(message),
        kind: postio_model::today::ComingKind::Flight,
        title: "Flight to Lisbon".to_owned(),
        start: jiff::Timestamp::now() + jiff::SignedDuration::from_hours(48),
        place: String::new(),
        detail: String::new(),
    }
}

fn opened_with_a_booking() -> (FocusController, Vec<Effect>) {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let answered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let (ticket, request) = asks(&answered)
        .into_iter()
        .find(|(_, request)| matches!(request, Request::ComingUp { .. }))
        .expect("Today asks what is coming up, apart from its own read");
    let Request::ComingUp { stamp, .. } = request else {
        unreachable!()
    };
    let shown = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Coming {
                stamp,
                answer: Ok(vec![a_booking(9)]),
            },
        ),
        &NoRows,
    );
    (focus, shown)
}

#[test]
fn what_is_coming_up_fills_in_after_the_screen_is_drawn() {
    let (_, shown) = opened_with_a_booking();
    let screen = drawn(&shown).expect("drawn");
    assert_eq!(titles(&screen, PartKind::ComingUp), ["Flight to Lisbon"]);
}

#[test]
fn return_on_a_booking_opens_its_message_and_asks_for_the_event() {
    let (mut focus, _) = opened_with_a_booking();
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert!(
        format!("{opened:?}").contains("EventFromProse"),
        "the event offer is asked for on the message: {opened:?}"
    );
    assert!(format!("{opened:?}").contains("MessageId(9)"), "{opened:?}");
}

#[test]
fn verbs_on_needs_you_act_on_the_ringed_message_when_a_brief_sits_above_it() {
    let mut focus = catching_up_linux();
    set_clock(&mut focus, 7, 9);
    let opened = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&opened).expect("Today reads the store");
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![
                    mail(1, MarkerKind::Question, 5),
                    mail(2, MarkerKind::Question, 3),
                    mail(3, MarkerKind::Question, 1),
                ]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let landed = answered_catch_up(&mut focus, &opened, a_brief());
    let screen = drawn(&landed).expect("redrawn with brief above Needs you");
    assert_eq!(titles(&screen, PartKind::CatchUp).len(), 2);
    assert_eq!(ringed(&screen).as_deref(), Some("Subject 1"));

    let open = press(&mut focus, CommandId::OpenMessage);
    assert!(
        shown(&open)
            .iter()
            .any(|intent| matches!(intent, Intent::OpenMessage { message, .. } if *message == MessageId::new(1))),
        "open must target MessageId(1), not shift by brief rows: {open:?}"
    );
    let _ = press(&mut focus, CommandId::Back);

    let reply = press(&mut focus, CommandId::Reply);
    assert!(
        format!("{reply:?}").contains("MessageId(1)"),
        "reply must target MessageId(1), not shift by brief rows: {reply:?}"
    );
    let _ = press(&mut focus, CommandId::Back);

    let archive = press(&mut focus, CommandId::Archive);
    assert!(
        format!("{archive:?}").contains("Threads([ThreadId(101)])"),
        "archive must target ThreadId(101), not shift by brief rows: {archive:?}"
    );
}

#[test]
fn more_than_twenty_waiting_messages_asks_order_for_the_twenty_shown_and_reorders_only_them() {
    let many: Vec<NeedsYou> = (1..=22)
        .map(|id| mail(id, MarkerKind::Question, (30 - id) as u32))
        .collect();
    let (mut focus, read) = today_read(many, Vec::new());
    let (ticket, stamp, messages) = asked_order(&read).expect("TodayOrder is asked");
    assert_eq!(messages.len(), postio_ui::today::NEEDS_YOU_SHOWN);
    assert_eq!(messages, (1..=20).map(MessageId::new).collect::<Vec<_>>());

    let moved = drawn(&press(&mut focus, CommandId::NextMessage)).expect("redrawn");
    assert_eq!(ringed(&moved).as_deref(), Some("Subject 2"));

    let reversed: Vec<MessageId> = (1..=20).rev().map(MessageId::new).collect();
    let reordered = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::TodayOrder {
                stamp,
                order: Ok(reversed),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&reordered).expect("redrawn in model order");
    let shown_titles = titles(&screen, PartKind::NeedsYou);
    assert_eq!(shown_titles.len(), 21);
    assert_eq!(shown_titles[0], "Subject 20");
    assert_eq!(shown_titles[19], "Subject 1");
    assert_eq!(shown_titles[20], "2 more are waiting on you");
    assert_eq!(
        ringed(&screen).as_deref(),
        Some("Subject 2"),
        "cursor follows its row when the top 20 reorder"
    );
}

#[test]
fn leaving_today_and_coming_back_restores_the_cursor_when_the_row_still_exists() {
    let items = vec![
        mail(1, MarkerKind::Question, 5),
        mail(2, MarkerKind::Question, 3),
        mail(3, MarkerKind::Question, 1),
    ];
    let (mut focus, _) = opened_with(items.clone());
    let moved = drawn(&press(&mut focus, CommandId::NextMessage)).expect("moved");
    assert_eq!(ringed(&moved).as_deref(), Some("Subject 2"));

    let _ = press(&mut focus, CommandId::GoToMail);
    let reopened = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&reopened).expect("reads again");
    let restored = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(items),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    assert_eq!(
        ringed(&drawn(&restored).expect("drawn")).as_deref(),
        Some("Subject 2")
    );

    let _ = press(&mut focus, CommandId::GoToMail);
    let reopened = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&reopened).expect("reads again");
    let gone = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(vec![
                    mail(1, MarkerKind::Question, 5),
                    mail(3, MarkerKind::Question, 1),
                ]),
                events: Ok(Vec::new()),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    assert_eq!(
        ringed(&drawn(&gone).expect("drawn")).as_deref(),
        Some("Subject 1"),
        "falls back cleanly when the remembered row is gone"
    );
}

fn reader_footer_title(effects: &[Effect]) -> Option<String> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::Footer(footer) => Some(footer.title),
        _ => None,
    })
}

#[test]
fn opening_a_coming_up_brief_order_or_bill_row_shows_its_title_in_the_reader_footer() {
    let (mut focus, _) = opened_with_a_booking();
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert_eq!(
        reader_footer_title(&opened).as_deref(),
        Some("Flight to Lisbon")
    );

    let mut focus = catching_up_linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let _ = answered_catch_up(&mut focus, &asked, a_brief());
    let _ = press(&mut focus, CommandId::FirstMessage);
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert_eq!(
        reader_footer_title(&opened).as_deref(),
        Some("Launch \u{b7} Grace: It moves to May.")
    );

    let (mut focus, _) = today_read(Vec::new(), vec![parcel()]);
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert_eq!(
        reader_footer_title(&opened).as_deref(),
        Some("lamp-shop.example.test")
    );

    let (mut focus, _) = with_a_bill();
    let opened = press(&mut focus, CommandId::OpenMessage);
    assert_eq!(
        reader_footer_title(&opened).as_deref(),
        Some("power.example.test")
    );
}

#[test]
fn calendar_event_with_needs_action_offers_and_runs_rsvp_from_today() {
    let mut focus = linux();
    let asked = press(&mut focus, CommandId::GoToToday);
    let (ticket, stamp) = asked_today(&asked).expect("Today reads the store");
    let start = jiff::Timestamp::now() + jiff::SignedDuration::from_mins(30);
    let invite = postio_model::calendar::AgendaEntry {
        event: postio_model::ids::EventId::new(10),
        calendar: postio_model::ids::CalendarId::new(1),
        calendar_name: "Work".to_owned(),
        colour: Some("#2563eb".to_owned()),
        title: "Design review".to_owned(),
        location: String::new(),
        start,
        end: start + jiff::SignedDuration::from_mins(30),
        all_day: false,
        floating: false,
        recurrence_id: None,
        status: postio_model::calendar::EventStatus::Confirmed,
        my_partstat: Some("NEEDS-ACTION".to_owned()),
        queued: false,
        conflict: false,
    };
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Today {
                stamp,
                needs: Ok(Vec::new()),
                events: Ok(vec![invite]),
                orders: Ok(Vec::new()),
                bills: Ok(Vec::new()),
                follow_ups: Ok(Vec::new()),
            },
        ),
        &NoRows,
    );
    let screen = drawn(&read).expect("drawn");
    let labels: Vec<&str> = screen
        .footer
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert!(labels.contains(&"accept"), "{labels:?}");
    assert!(labels.contains(&"decline"), "{labels:?}");

    let accepted = press(&mut focus, CommandId::AcceptInvite);
    assert!(
        asks(&accepted)
            .iter()
            .any(|(_, req)| matches!(req, Request::Post(postio_core::Command::AcceptEvent { .. }))),
        "accepting an invited event on Today posts AcceptEvent: {accepted:?}"
    );
}

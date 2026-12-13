use jiff::tz::TimeZone;
use postio_model::calendar::{AgendaEntry, EventStatus};
use postio_model::ids::{AccountId, CalendarId, EventId, MessageId};
use postio_model::listing::MarkerKind;
use postio_model::today::NeedsYou;
use postio_ui::today::{self, PartKind, RowKey};

fn at(day: i8, hour: i8, minute: i8) -> jiff::Timestamp {
    jiff::civil::date(2026, 12, day)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn now() -> jiff::Timestamp {
    at(7, 9, 0)
}

fn mail(id: i64, kind: MarkerKind) -> NeedsYou {
    NeedsYou {
        message: MessageId::new(id),
        thread: None,
        account: AccountId::new(1),
        kind,
        due_at: None,
        excerpt: None,
        subject: Some(format!("Subject {id}")),
        received_at: at(3, 10, 0) + jiff::SignedDuration::from_mins(id),
        sender: Some("Quinn".to_owned()),
        sender_address: Some("quinn@example.com".to_owned()),
        sender_sent_count: 0,
    }
}

fn event(id: i64, title: &str, start: jiff::Timestamp, minutes: i64) -> AgendaEntry {
    AgendaEntry {
        event: EventId::new(id),
        calendar: CalendarId::new(1),
        calendar_name: "Work".to_owned(),
        colour: None,
        title: title.to_owned(),
        location: String::new(),
        start,
        end: start + jiff::SignedDuration::from_mins(minutes),
        all_day: false,
        floating: false,
        recurrence_id: None,
        status: EventStatus::Confirmed,
        my_partstat: None,
        queued: false,
        conflict: false,
    }
}

fn order(mut rows: Vec<NeedsYou>) -> Vec<i64> {
    postio_model::today::rule_order(&mut rows);
    rows.iter().map(|row| row.message.get()).collect()
}

#[test]
fn a_due_date_comes_first_soonest_first_then_questions_then_to_dos() {
    let mut late = mail(1, MarkerKind::Todo);
    late.due_at = Some(at(9, 12, 0));
    let mut soon = mail(2, MarkerKind::Todo);
    soon.due_at = Some(at(8, 12, 0));
    let question = mail(3, MarkerKind::Question);
    let todo = mail(4, MarkerKind::Todo);

    assert_eq!(order(vec![todo, question, late, soon]), [2, 1, 3, 4]);
}

#[test]
fn people_the_person_writes_to_most_come_before_the_oldest_mail() {
    let mut often = mail(5, MarkerKind::Question);
    often.sender_sent_count = 9;
    let older = mail(1, MarkerKind::Question);
    let newer = mail(2, MarkerKind::Question);

    assert_eq!(order(vec![newer, often, older]), [5, 1, 2]);
}

#[test]
fn the_order_is_the_same_whatever_order_the_store_answered_in() {
    let rows: Vec<NeedsYou> = (1..=6)
        .map(|id| {
            let mut row = mail(
                id,
                if id % 2 == 0 {
                    MarkerKind::Todo
                } else {
                    MarkerKind::Question
                },
            );
            row.sender_sent_count = (id % 3) as u32;
            row
        })
        .collect();
    let mut reversed = rows.clone();
    reversed.reverse();

    assert_eq!(order(rows), order(reversed));
}

fn screen(needs: &[NeedsYou], events: &[AgendaEntry]) -> today::TodayScreen {
    today::screen(&today::Inputs {
        needs,
        events,
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &Default::default(),
        orders: &[],
        bills: &[],
        follow_ups: &[],
        readings: &Default::default(),
        brief: None,
        coming: &[],
    })
}

fn part(screen: &today::TodayScreen, kind: PartKind) -> &today::TodayPart {
    screen
        .parts
        .iter()
        .find(|part| part.kind == kind)
        .unwrap_or_else(|| panic!("no {kind:?} part in {:?}", screen.parts))
}

#[test]
fn with_nothing_to_do_each_part_says_so_and_on_the_way_is_hidden() {
    let screen = screen(&[], &[]);
    let kinds: Vec<PartKind> = screen.parts.iter().map(|part| part.kind).collect();
    assert_eq!(kinds, [PartKind::NeedsYou, PartKind::Calendar]);
    assert_eq!(
        part(&screen, PartKind::NeedsYou).empty,
        "Nothing is waiting on you."
    );
    assert_eq!(
        part(&screen, PartKind::Calendar).empty,
        "Nothing else today."
    );
}

#[test]
fn a_needs_you_row_names_what_is_asked_who_asked_and_what_is_due() {
    let mut row = mail(1, MarkerKind::Question);
    row.due_at = Some(at(7, 12, 0));
    row.excerpt = Some("Can you send the slides?".to_owned());
    let screen = screen(&[row], &[]);
    let shown = &part(&screen, PartKind::NeedsYou).rows[0];

    assert_eq!(shown.key, RowKey::Message(MessageId::new(1)));
    assert_eq!(shown.title, "Subject 1");
    assert_eq!(shown.detail, "Quinn · due today 12:00");
    assert_eq!(shown.mark, "Question");
}

#[test]
fn only_the_twenty_most_pressing_show_and_the_rest_are_counted() {
    let rows: Vec<NeedsYou> = (1..=27).map(|id| mail(id, MarkerKind::Question)).collect();
    let screen = screen(&rows, &[]);
    let needs = part(&screen, PartKind::NeedsYou);

    assert_eq!(needs.rows.len(), 21);
    let more = needs.rows.last().expect("a last row");
    assert_eq!(more.key, RowKey::More);
    assert_eq!(more.title, "7 more are waiting on you");
    assert_eq!(more.detail, "Show all");
}

#[test]
fn the_calendar_part_holds_what_is_left_of_today_and_tomorrow_s_first() {
    let over = event(1, "Standup", at(7, 8, 0), 30);
    let running = event(2, "Design review", at(7, 8, 30), 60);
    let later = event(3, "Vendor call", at(7, 15, 0), 45);
    let tomorrow = event(4, "Planning", at(8, 10, 0), 60);
    let after = event(5, "Retro", at(8, 14, 0), 60);
    let screen = screen(&[], &[over, running, later, tomorrow, after]);
    let titles: Vec<&str> = part(&screen, PartKind::Calendar)
        .rows
        .iter()
        .map(|row| row.title.as_str())
        .collect();

    assert_eq!(titles, ["Design review", "Vendor call", "Planning"]);
    let planning = &part(&screen, PartKind::Calendar).rows[2];
    assert!(
        planning.detail.starts_with("Tomorrow "),
        "{}",
        planning.detail
    );
}

#[test]
fn an_event_says_when_it_is_and_whether_it_overlaps_another() {
    let mut clash = event(1, "Vendor call", at(7, 15, 0), 45);
    clash.conflict = true;
    let mut holiday = event(2, "Out of office", at(7, 0, 0), 24 * 60);
    holiday.all_day = true;
    let screen = screen(&[], &[holiday, clash]);
    let rows = &part(&screen, PartKind::Calendar).rows;

    assert_eq!(rows[0].detail, "All day");
    assert_eq!(rows[1].detail, "15:00–15:45 · overlaps another");
}

#[test]
fn the_cursor_is_one_row_across_both_parts() {
    let needs = [mail(1, MarkerKind::Question), mail(2, MarkerKind::Todo)];
    let events = [event(3, "Vendor call", at(7, 15, 0), 45)];
    let rows = today::row_count(
        &needs,
        &events,
        &[],
        &[],
        &[],
        &[],
        None,
        now(),
        &TimeZone::UTC,
    );
    assert_eq!(rows, 3);

    let screen = today::screen(&today::Inputs {
        needs: &needs,
        events: &events,
        now: now(),
        zone: &TimeZone::UTC,
        cursor: Some(2),
        whys: &Default::default(),
        orders: &[],
        bills: &[],
        follow_ups: &[],
        readings: &Default::default(),
        brief: None,
        coming: &[],
        loaded: true,
    });
    let ringed: Vec<&str> = screen
        .parts
        .iter()
        .flat_map(|part| part.rows.iter())
        .filter(|row| row.cursor)
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(ringed, ["Vendor call"]);
}

#[test]
fn a_row_carries_the_models_why_only_when_it_has_one() {
    let rows = vec![mail(1, MarkerKind::Question), mail(2, MarkerKind::Question)];
    let whys = std::collections::HashMap::from([(
        postio_model::MessageId::new(2),
        "Asks for the slides before Thursday".to_owned(),
    )]);
    let screen = today::screen(&today::Inputs {
        needs: &rows,
        events: &[],
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &whys,
        orders: &[],
        bills: &[],
        follow_ups: &[],
        readings: &Default::default(),
        brief: None,
        coming: &[],
    });
    let shown = &part(&screen, PartKind::NeedsYou).rows;
    let said: Vec<Option<&str>> = shown.iter().map(|row| row.why.as_deref()).collect();
    assert_eq!(said, [None, Some("Asks for the slides before Thursday")]);
}

fn parcel(id: i64, status: postio_model::OrderStatus, number: Option<&str>) -> postio_model::Order {
    postio_model::Order {
        id: postio_model::OrderId::new(id),
        account: postio_model::AccountId::new(1),
        domain: "lamp-shop.example.test".to_owned(),
        merchant: None,
        number: number.map(str::to_owned),
        status,
        status_at: at(6, 9, 0),
        latest: postio_model::MessageId::new(100 + id),
        arrival: None,
        dismissed_at: None,
        subject: None,
    }
}

fn with_orders(orders: &[postio_model::Order]) -> today::TodayScreen {
    today::screen(&today::Inputs {
        needs: &[],
        events: &[],
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &Default::default(),
        orders,
        bills: &[],
        follow_ups: &[],
        readings: &Default::default(),
        brief: None,
        coming: &[],
    })
}

#[test]
fn on_the_way_is_a_part_only_while_an_order_is_on_its_way() {
    assert!(
        with_orders(&[])
            .parts
            .iter()
            .all(|part| part.kind != PartKind::OnTheWay)
    );
    let screen = with_orders(&[parcel(1, postio_model::OrderStatus::Shipped, Some("4821"))]);
    let kinds: Vec<PartKind> = screen.parts.iter().map(|part| part.kind).collect();
    assert_eq!(
        kinds,
        [PartKind::NeedsYou, PartKind::Calendar, PartKind::OnTheWay]
    );
}

#[test]
fn what_has_arrived_is_counted_apart_from_what_is_still_moving() {
    use postio_model::OrderStatus::{Delivered, OutForDelivery, Shipped};
    let said = |orders: &[postio_model::Order]| {
        let screen = with_orders(orders);
        (
            part(&screen, PartKind::OnTheWay).subtitle.clone(),
            screen
                .header
                .glance
                .iter()
                .find(|chip| chip.kind == today::GlanceKind::Package)
                .map(|chip| chip.label.clone())
                .unwrap_or_default(),
        )
    };
    assert_eq!(
        said(&[
            parcel(1, Shipped, Some("1")),
            parcel(2, Delivered, None),
            parcel(3, Delivered, None),
        ]),
        (
            "1 in transit \u{b7} 2 delivered".to_owned(),
            "1 package \u{b7} 2 delivered".to_owned()
        )
    );
    assert_eq!(
        said(&[
            parcel(1, Shipped, Some("1")),
            parcel(2, OutForDelivery, Some("2")),
        ]),
        (
            "2 in transit \u{b7} 1 out today".to_owned(),
            "2 packages \u{b7} 1 out today".to_owned()
        )
    );
    assert_eq!(
        said(&[parcel(2, Delivered, None)]),
        ("1 delivered".to_owned(), "1 delivered".to_owned()),
        "nothing is in transit once everything has arrived"
    );
}

#[test]
fn an_order_with_no_number_is_told_apart_by_what_its_mail_says_it_is() {
    use postio_model::OrderStatus::Delivered;
    let about = |subject: Option<&str>, number: Option<&str>| {
        let mut order = parcel(1, Delivered, number);
        order.subject = subject.map(str::to_owned);
        part(&with_orders(&[order]), PartKind::OnTheWay).rows[0]
            .title
            .clone()
    };
    assert_eq!(
        about(Some("Delivered 2 items: Clothing, Swimwear"), None),
        "lamp-shop.example.test \u{b7} Clothing, Swimwear"
    );
    assert_eq!(
        about(Some("Your order has been delivered"), None),
        "lamp-shop.example.test",
        "a subject that names nothing adds nothing"
    );
    assert_eq!(
        about(Some("Order 4821: order shipped"), Some("4821")),
        "lamp-shop.example.test \u{b7} order 4821",
        "a number already tells it apart"
    );
    assert_eq!(about(Some("Delivered: "), None), "lamp-shop.example.test");
}

#[test]
fn an_order_is_one_row_with_its_merchant_number_and_status() {
    let screen = with_orders(&[
        parcel(1, postio_model::OrderStatus::OutForDelivery, Some("4821")),
        parcel(2, postio_model::OrderStatus::Ordered, None),
    ]);
    let rows = &part(&screen, PartKind::OnTheWay).rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "lamp-shop.example.test \u{b7} order 4821");
    assert_eq!(rows[0].detail, "Out for delivery");
    assert_eq!(rows[1].title, "lamp-shop.example.test");
    assert_eq!(rows[1].detail, "Ordered");
    assert_eq!(
        rows[0].key,
        today::RowKey::Order(
            postio_model::OrderId::new(1),
            postio_model::MessageId::new(101)
        )
    );
}

#[test]
fn the_ring_walks_on_into_the_orders() {
    let events = [event(3, "Vendor call", at(7, 15, 0), 45)];
    let orders = [parcel(1, postio_model::OrderStatus::Shipped, Some("4821"))];
    assert_eq!(
        today::row_count(
            &[],
            &events,
            &orders,
            &[],
            &[],
            &[],
            None,
            now(),
            &TimeZone::UTC
        ),
        2
    );
}

#[test]
fn what_the_mail_says_about_arrival_follows_the_status() {
    let orders = [parcel(1, postio_model::OrderStatus::Shipped, Some("4821"))];
    let readings = std::collections::HashMap::from([(
        postio_model::OrderId::new(1),
        "arrive on Friday 12 June".to_owned(),
    )]);
    let screen = today::screen(&today::Inputs {
        needs: &[],
        events: &[],
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &Default::default(),
        orders: &orders,
        bills: &[],
        follow_ups: &[],
        readings: &readings,
        brief: None,
        coming: &[],
    });
    assert_eq!(
        part(&screen, PartKind::OnTheWay).rows[0].detail,
        "Shipped \u{b7} arrive on Friday 12 June"
    );
}

fn owed(message: i64, domain: &str, due: jiff::civil::Date) -> postio_model::Bill {
    postio_model::Bill {
        account: postio_model::AccountId::new(1),
        message: postio_model::MessageId::new(message),
        domain: domain.to_owned(),
        biller: None,
        amount: None,
        sent_at: at(1, 9, 0),
        due,
    }
}

fn with_bills(bills: &[postio_model::Bill]) -> today::TodayScreen {
    today::screen(&today::Inputs {
        needs: &[],
        events: &[],
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &Default::default(),
        orders: &[],
        bills,
        follow_ups: &[],
        readings: &Default::default(),
        brief: None,
        coming: &[],
    })
}

#[test]
fn bills_due_is_a_part_only_while_one_is_unpaid_and_comes_last() {
    assert!(
        with_bills(&[])
            .parts
            .iter()
            .all(|part| part.kind != PartKind::BillsDue)
    );
    let screen = with_bills(&[owed(
        7,
        "power.example.test",
        jiff::civil::date(2026, 12, 24),
    )]);
    assert_eq!(
        screen.parts.last().map(|part| part.kind),
        Some(PartKind::BillsDue)
    );
    assert_eq!(PartKind::BillsDue.title(), "Bills due");
}

#[test]
fn a_bill_says_who_and_when_in_words_a_person_uses() {
    let today = now().to_zoned_datetime(TimeZone::UTC).date();
    let screen = with_bills(&[
        owed(1, "late.example.test", today.yesterday().unwrap()),
        owed(2, "now.example.test", today),
        owed(3, "soon.example.test", today.tomorrow().unwrap()),
        owed(4, "later.example.test", jiff::civil::date(2026, 12, 24)),
    ]);
    let rows = &part(&screen, PartKind::BillsDue).rows;
    let details: Vec<&str> = rows.iter().map(|row| row.detail.as_str()).collect();
    assert_eq!(rows[0].title, "late.example.test");
    assert!(details[0].starts_with("Overdue"), "{details:?}");
    assert_eq!(details[1], "Due today");
    assert_eq!(details[2], "Due tomorrow");
    assert_eq!(details[3], "Due Thu 24 Dec");
    assert_eq!(
        rows[0].key,
        today::RowKey::Bill(postio_model::MessageId::new(1))
    );
}

#[test]
fn the_ring_walks_on_into_the_bills() {
    let bills = [owed(
        7,
        "power.example.test",
        jiff::civil::date(2026, 12, 24),
    )];
    assert_eq!(
        today::row_count(&[], &[], &[], &bills, &[], &[], None, now(), &TimeZone::UTC),
        1
    );
}

fn the_brief() -> today::Brief {
    today::Brief {
        title: "Since Tuesday: 1 decided, 1 asked of you".to_owned(),
        lines: vec![
            today::BriefLine {
                message: MessageId::new(41),
                group: "Decided",
                text: "Launch date \u{b7} Grace: The launch moves to May.".to_owned(),
                excerpt: "May works for me".to_owned(),
            },
            today::BriefLine {
                message: MessageId::new(42),
                group: "Asked of you",
                text: "Budget \u{b7} Ada: Send the revised budget.".to_owned(),
                excerpt: "by Friday".to_owned(),
            },
        ],
    }
}

fn with_brief(brief: Option<&today::Brief>, cursor: Option<usize>) -> today::TodayScreen {
    let needs = [mail(1, MarkerKind::Question)];
    today::screen(&today::Inputs {
        needs: &needs,
        events: &[],
        now: now(),
        zone: &TimeZone::UTC,
        cursor,
        loaded: true,
        whys: &Default::default(),
        orders: &[],
        bills: &[],
        follow_ups: &[],
        readings: &Default::default(),
        brief,
        coming: &[],
    })
}

#[test]
fn a_brief_is_the_first_part_with_its_heading_and_a_line_to_open_each() {
    let brief = the_brief();
    let screen = with_brief(Some(&brief), None);
    let kinds: Vec<PartKind> = screen.parts.iter().map(|part| part.kind).collect();
    assert_eq!(
        kinds,
        [PartKind::CatchUp, PartKind::NeedsYou, PartKind::Calendar]
    );
    let shown = part(&screen, PartKind::CatchUp);
    assert_eq!(PartKind::CatchUp.title(), "Catch me up");
    assert_eq!(shown.note, "Since Tuesday: 1 decided, 1 asked of you");
    assert_eq!(shown.rows.len(), 2);
    assert_eq!(
        shown.rows[0].title,
        "Launch date \u{b7} Grace: The launch moves to May."
    );
    assert_eq!(shown.rows[0].detail, "Decided");
    assert_eq!(
        shown.rows[0].key,
        RowKey::Brief(MessageId::new(41), "May works for me".to_owned())
    );
}

#[test]
fn with_no_brief_there_is_no_part_and_the_rows_count_the_same_way() {
    let screen = with_brief(None, None);
    assert!(
        screen
            .parts
            .iter()
            .all(|part| part.kind != PartKind::CatchUp)
    );
    assert_eq!(
        today::row_count(
            &[mail(1, MarkerKind::Question)],
            &[],
            &[],
            &[],
            &[],
            &[],
            None,
            now(),
            &TimeZone::UTC
        ),
        1
    );
    let brief = the_brief();
    assert_eq!(
        today::row_count(
            &[mail(1, MarkerKind::Question)],
            &[],
            &[],
            &[],
            &[],
            &[],
            Some(&brief),
            now(),
            &TimeZone::UTC
        ),
        3
    );
}

#[test]
fn the_ring_runs_down_through_the_brief_and_on_into_needs_you() {
    let brief = the_brief();
    let screen = with_brief(Some(&brief), Some(2));
    let ringed: Vec<&str> = screen
        .parts
        .iter()
        .flat_map(|part| part.rows.iter())
        .filter(|row| row.cursor)
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(ringed, ["Subject 1"], "the third row is Needs you's first");
}

#[test]
fn a_long_brief_shows_a_few_lines_and_a_row_for_the_rest_so_the_other_parts_stay_in_view() {
    let mut brief = the_brief();
    brief.lines = (0..8)
        .map(|at| today::BriefLine {
            message: MessageId::new(100 + at),
            group: "Arrived",
            text: format!("Thread {at}"),
            excerpt: String::new(),
        })
        .collect();
    let screen = with_brief(Some(&brief), None);
    let shown = part(&screen, PartKind::CatchUp);
    assert_eq!(shown.rows.len(), today::BRIEF_SHOWN + 1);
    let last = shown.rows.last().expect("a row for the rest");
    assert_eq!(last.key, RowKey::BriefMore);
    assert_eq!(last.title, "3 more lines");
    assert_eq!(
        today::row_count(
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            Some(&brief),
            now(),
            &TimeZone::UTC
        ),
        today::BRIEF_SHOWN + 1
    );
}

fn waiting(
    message: i64,
    subject: &str,
    to: &str,
    sent: jiff::Timestamp,
) -> postio_model::today::FollowUp {
    postio_model::today::FollowUp {
        message: MessageId::new(message),
        thread: postio_model::ThreadId::new(message),
        subject: Some(subject.to_owned()),
        to: to.to_owned(),
        sent_at: sent,
    }
}

fn with_follow_ups(waits: &[postio_model::today::FollowUp]) -> today::TodayScreen {
    today::screen(&today::Inputs {
        needs: &[],
        events: &[],
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &Default::default(),
        orders: &[],
        bills: &[],
        follow_ups: waits,
        readings: &Default::default(),
        brief: None,
        coming: &[],
    })
}

#[test]
fn follow_ups_are_a_part_of_questions_still_unanswered_and_hidden_while_none_waits() {
    let none = with_follow_ups(&[]);
    assert!(
        none.parts
            .iter()
            .all(|part| part.kind != PartKind::FollowUps)
    );

    let screen = with_follow_ups(&[waiting(7, "Venue for the launch", "Grace", at(4, 10, 0))]);
    let shown = part(&screen, PartKind::FollowUps);
    assert_eq!(PartKind::FollowUps.title(), "Follow-ups");
    assert_eq!(shown.rows.len(), 1);
    assert_eq!(shown.rows[0].title, "Venue for the launch");
    assert_eq!(shown.rows[0].detail, "To Grace \u{b7} sent Fri 4 Dec");
    assert_eq!(shown.rows[0].key, RowKey::FollowUp(MessageId::new(7)));
    assert_eq!(
        today::row_count(
            &[],
            &[],
            &[],
            &[],
            &[waiting(7, "x", "Grace", at(4, 10, 0))],
            &[],
            None,
            now(),
            &TimeZone::UTC
        ),
        1
    );
}

#[test]
fn a_follow_up_dates_what_was_sent_one_way_however_old_it_is() {
    let old = jiff::civil::date(2026, 5, 14)
        .at(8, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp();
    let last_year = jiff::civil::date(2025, 12, 30)
        .at(8, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp();
    let screen = with_follow_ups(&[
        waiting(1, "Budget", "Grace", at(6, 8, 0)),
        waiting(2, "Venue", "Grace", old),
        waiting(3, "Offsite", "Grace", last_year),
    ]);
    let details: Vec<_> = part(&screen, PartKind::FollowUps)
        .rows
        .iter()
        .map(|row| row.detail.as_str())
        .collect();
    assert_eq!(
        details,
        [
            "To Grace \u{b7} sent Sun 6 Dec",
            "To Grace \u{b7} sent Thu 14 May",
            "To Grace \u{b7} sent Tue 30 Dec 2025",
        ]
    );
}

fn booked(message: i64, title: &str, day: i8, place: &str) -> postio_model::today::ComingUp {
    postio_model::today::ComingUp {
        message: MessageId::new(message),
        kind: postio_model::today::ComingKind::Event,
        title: title.to_owned(),
        start: at(day, 9, 30),
        place: place.to_owned(),
        detail: String::new(),
    }
}

fn with_coming(coming: &[postio_model::today::ComingUp]) -> today::TodayScreen {
    today::screen(&today::Inputs {
        needs: &[],
        events: &[],
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &Default::default(),
        orders: &[],
        bills: &[],
        follow_ups: &[],
        readings: &Default::default(),
        brief: None,
        coming,
    })
}

#[test]
fn coming_up_is_a_part_only_while_something_falls_in_the_week() {
    let quiet = with_coming(&[]);
    assert!(quiet.parts.iter().all(|p| p.kind != PartKind::ComingUp));
    let busy = with_coming(&[booked(5, "Flight to Lisbon", 12, "Gate 4")]);
    assert_eq!(busy.parts.last().map(|p| p.kind), Some(PartKind::ComingUp));
}

#[test]
fn a_booking_says_what_when_and_where_and_offers_to_add_it() {
    let screen = with_coming(&[booked(5, "Flight to Lisbon", 12, "Gate 4")]);
    let row = &part(&screen, PartKind::ComingUp).rows[0];
    assert_eq!(row.title, "Flight to Lisbon");
    assert_eq!(row.detail, "Sat 12 Dec 09:30 \u{b7} Gate 4");
    assert_eq!(row.mark, "Add to calendar");
    assert_eq!(row.key, RowKey::Coming(MessageId::new(5)));
}

#[test]
fn the_soonest_booking_comes_first_and_only_the_week_ahead_shows() {
    let screen = with_coming(&[
        booked(1, "Later", 13, ""),
        booked(2, "Sooner", 11, ""),
        booked(3, "Too far", 25, ""),
    ]);
    let titles: Vec<_> = part(&screen, PartKind::ComingUp)
        .rows
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(titles, ["Sooner", "Later"]);
}

#[test]
fn on_a_booking_the_footer_names_what_return_does() {
    let keymap = postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Freedesktop,
    );
    let key = today::RowKey::Coming(MessageId::new(5));
    let on_booking = today::footer(&keymap, Some(&key));
    let open = on_booking
        .iter()
        .find(|hint| hint.key == "Return")
        .expect("a key for Return");
    assert_eq!(open.label, "open to add to calendar");
    let elsewhere = today::footer(&keymap, None);
    let open = elsewhere
        .iter()
        .find(|hint| hint.key == "Return")
        .expect("a key for Return");
    assert_eq!(open.label, "open");
}

#[test]
fn footer_advertises_only_the_verbs_each_row_kind_answers() {
    let keymap = postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Freedesktop,
    );
    let cases: &[(Option<RowKey>, &[&str])] = &[
        (
            Some(RowKey::Message(MessageId::new(1))),
            &["move", "open", "reply", "archive", "snooze", "back"],
        ),
        (
            Some(RowKey::Order(
                postio_model::OrderId::new(1),
                MessageId::new(2),
            )),
            &["move", "open", "dismiss order", "back"],
        ),
        (
            Some(RowKey::Bill(MessageId::new(3))),
            &["move", "open", "dismiss bill", "back"],
        ),
        (
            Some(RowKey::Coming(MessageId::new(4))),
            &["move", "open to add to calendar", "back"],
        ),
        (
            Some(RowKey::Event(EventId::new(5), at(7, 15, 0))),
            &["move", "open", "back"],
        ),
        (
            Some(RowKey::FollowUp(MessageId::new(6))),
            &["move", "open", "back"],
        ),
        (
            Some(RowKey::Brief(MessageId::new(7), "quote".to_owned())),
            &["move", "open", "back"],
        ),
        (Some(RowKey::BriefMore), &["move", "open", "back"]),
        (Some(RowKey::More), &["move", "open", "back"]),
        (None, &["move", "open", "back"]),
    ];
    for (on, expected) in cases {
        let labels: Vec<String> = today::footer(&keymap, on.as_ref())
            .into_iter()
            .map(|hint| hint.label)
            .collect();
        assert_eq!(labels, *expected, "for {on:?}");
    }
}

#[test]
fn row_count_matches_the_rows_drawn_by_screen() {
    let long_needs: Vec<NeedsYou> = (1..=25).map(|id| mail(id, MarkerKind::Question)).collect();
    let short_needs: Vec<NeedsYou> = (1..=3).map(|id| mail(id, MarkerKind::Todo)).collect();
    let events = vec![
        event(1, "Over", at(7, 8, 0), 30),
        event(2, "Now", at(7, 8, 30), 60),
        event(3, "Later", at(7, 15, 0), 45),
        event(4, "Tomorrow 1", at(8, 10, 0), 60),
        event(5, "Tomorrow 2", at(8, 14, 0), 60),
        event(6, "Day after", at(9, 10, 0), 60),
    ];
    let orders = vec![parcel(1, postio_model::OrderStatus::Shipped, Some("1"))];
    let bills = vec![owed(
        1,
        "power.example.test",
        jiff::civil::date(2026, 12, 24),
    )];
    let follow_ups = vec![waiting(7, "Venue", "Grace", at(4, 10, 0))];
    let coming = vec![
        booked(1, "Past", 6, ""),
        booked(2, "Soon", 11, ""),
        booked(3, "Too far", 25, ""),
    ];
    let short_brief = the_brief();
    let mut long_brief = the_brief();
    long_brief.lines = (0..8)
        .map(|i| today::BriefLine {
            message: MessageId::new(100 + i),
            group: "Arrived",
            text: format!("Line {i}"),
            excerpt: String::new(),
        })
        .collect();
    let empty_brief = today::Brief {
        title: String::new(),
        lines: Vec::new(),
    };

    for (needs, brief) in [
        (&[][..], None),
        (&short_needs[..], Some(&empty_brief)),
        (&short_needs[..], Some(&short_brief)),
        (&long_needs[..], Some(&long_brief)),
    ] {
        let count = today::row_count(
            needs,
            &events,
            &orders,
            &bills,
            &follow_ups,
            &coming,
            brief,
            now(),
            &TimeZone::UTC,
        );
        let built = today::screen(&today::Inputs {
            needs,
            events: &events,
            now: now(),
            zone: &TimeZone::UTC,
            cursor: None,
            loaded: true,
            whys: &Default::default(),
            orders: &orders,
            bills: &bills,
            follow_ups: &follow_ups,
            coming: &coming,
            readings: &Default::default(),
            brief,
        });
        let drawn: usize = built.parts.iter().map(|part| part.rows.len()).sum();
        assert_eq!(count, drawn);
    }
}

#[test]
fn header_glance_and_row_metadata_reflect_packages_bills_flights_and_rsvp() {
    let mut pkg = parcel(1, postio_model::OrderStatus::OutForDelivery, Some("4821"));
    pkg.merchant = Some("Harbor Goods".to_owned());
    pkg.arrival = Some("Arriving today by 6:00 PM".to_owned());

    let mut bill = owed(2, "power.example.test", jiff::civil::date(2026, 12, 10));
    bill.biller = Some("Lantern Power".to_owned());
    bill.amount = Some("$142.50".to_owned());

    let mut flight = booked(3, "Flight AA 142 · JFK → SFO", 11, "Terminal 4, Gate B12");
    flight.kind = postio_model::today::ComingKind::Flight;

    let mut meeting = event(10, "Design review", at(7, 10, 30), 30);
    meeting.my_partstat = Some("NEEDS-ACTION".to_owned());
    meeting.colour = Some("#2563eb".to_owned());

    let screen = today::screen(&today::Inputs {
        needs: &[],
        events: &[meeting],
        now: now(),
        zone: &TimeZone::UTC,
        cursor: None,
        loaded: true,
        whys: &Default::default(),
        orders: &[pkg],
        bills: &[bill],
        follow_ups: &[],
        coming: &[flight],
        readings: &Default::default(),
        brief: None,
    });

    assert!(!screen.header.date_line.is_empty());
    assert!(
        screen
            .header
            .glance
            .iter()
            .any(|chip| chip.kind == today::GlanceKind::Flight && chip.label == "1 flight")
    );
    assert!(
        screen
            .header
            .glance
            .iter()
            .any(|chip| chip.kind == today::GlanceKind::Package && chip.label.contains("out today"))
    );
    assert!(
        screen
            .header
            .glance
            .iter()
            .any(|chip| chip.kind == today::GlanceKind::Bill && chip.label.contains("$142.50"))
    );

    let cal = part(&screen, today::PartKind::Calendar);
    assert_eq!(
        cal.rows[0].badge.as_ref().map(|b| b.label.as_str()),
        Some("RSVP")
    );
    assert_eq!(cal.rows[0].accent_color.as_deref(), Some("#2563eb"));

    let orders = part(&screen, today::PartKind::OnTheWay);
    assert_eq!(orders.rows[0].title, "Harbor Goods \u{b7} order 4821");
    assert_eq!(orders.rows[0].progress, Some(3));
    assert!(orders.rows[0].detail.contains("Arriving today by 6:00 PM"));

    let bills = part(&screen, today::PartKind::BillsDue);
    assert_eq!(bills.rows[0].title, "Lantern Power");
    assert_eq!(bills.rows[0].meta, "$142.50");

    let coming = part(&screen, today::PartKind::ComingUp);
    assert_eq!(
        coming.rows[0].badge.as_ref().map(|b| b.label.as_str()),
        Some("Flight")
    );
}

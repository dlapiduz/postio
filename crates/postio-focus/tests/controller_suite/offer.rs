use crate::search_support::{asks, shown};
use crate::threads::{List, member_id, run, window_on_harbor};
use postio_client::protocol::{ContactProposal, EventProposal};
use postio_config::Config;
use postio_core::{Command, CommandId, ContactEditAction};
use postio_focus::{Effect, FocusController, Input, Intent, Reply, Request};
use postio_model::{SignatureDetails, ThreadId};
use postio_ui::thread_bar::BannerView;

const SHOWN: usize = 4;

fn with_a_message_open(model: bool) -> (FocusController, List) {
    let (mut focus, rows, _) = window_on_harbor(2);
    if model {
        let config = Config::from_toml_str(
            "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n",
        )
        .expect("a config")
        .focus;
        let _ = focus.handle(Input::Config(config));
    }
    (focus, rows)
}

fn thursday() -> EventProposal {
    EventProposal {
        title: "Coffee with Ben".to_owned(),
        day: jiff::civil::date(2026, 6, 4),
        start: jiff::civil::time(15, 0, 0, 0),
        end: None,
        location: "the harbour cafe".to_owned(),
        quote: "Can we meet Thursday at 3 at the harbour cafe?".to_owned(),
    }
}

fn signed() -> ContactProposal {
    ContactProposal {
        sender: "ben@example.com".to_owned(),
        details: SignatureDetails {
            name: Some("Ben Ortiz".into()),
            title: Some("Harbour engineer".into()),
            ..SignatureDetails::default()
        },
        quotes: vec!["Ben Ortiz".to_owned(), "Harbour engineer".to_owned()],
    }
}

fn offer_of(effects: &[Effect]) -> Option<Option<BannerView>> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::Offer(banner) => Some(banner),
        _ => None,
    })
}

fn toast_of(effects: &[Effect]) -> Option<String> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::Toast { text, .. } => Some(text),
        _ => None,
    })
}

fn event_asked(focus: &mut FocusController, rows: &List) -> (postio_focus::Ticket, u64) {
    let effects = run(focus, CommandId::EventFromMessage, rows);
    asks(&effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::EventFromProse { message, stamp }
                if message == member_id(ThreadId::new(500), SHOWN) =>
            {
                Some((ticket, stamp))
            }
            _ => None,
        })
        .expect("the shown message is asked about")
}

fn answered_event(
    focus: &mut FocusController,
    rows: &List,
    answer: Result<Option<EventProposal>, String>,
) -> Vec<Effect> {
    let (ticket, stamp) = event_asked(focus, rows);
    focus.handle_on(
        Input::Reply(ticket, Reply::EventOffer { stamp, answer }),
        rows,
    )
}

#[test]
fn an_event_in_the_prose_is_offered_as_a_notice_on_the_message_and_nothing_is_saved() {
    let (mut focus, rows) = with_a_message_open(true);

    let effects = answered_event(&mut focus, &rows, Ok(Some(thursday())));

    let banner = offer_of(&effects).flatten().expect("a notice");
    assert!(banner.text.contains("Thursday 4 June, 15:00"), "{banner:?}");
    assert!(
        banner.text.contains("Can we meet Thursday at 3"),
        "{banner:?}"
    );
    assert_eq!(banner.action, "Add event");
    assert_eq!(banner.key.as_deref(), Some("Return"));
    assert!(
        asks(&effects)
            .iter()
            .all(|(_, request)| !matches!(request, Request::Post(_))),
        "nothing is saved before Return: {effects:?}"
    );
}

#[test]
fn return_adds_the_event_through_the_calendar_s_own_save_and_takes_the_notice_away() {
    let (mut focus, rows) = with_a_message_open(true);
    let _ = answered_event(&mut focus, &rows, Ok(Some(thursday())));

    let effects = run(&mut focus, CommandId::OpenMessage, &rows);

    let saved = asks(&effects)
        .into_iter()
        .find_map(|(_, request)| match request {
            Request::Post(Command::SaveEvent {
                event: None,
                fields: Some(fields),
                ..
            }) => Some(fields),
            _ => None,
        })
        .expect("the event is saved");
    assert_eq!(saved.title, "Coffee with Ben");
    assert_eq!(saved.location, "the harbour cafe");
    assert!(!saved.all_day);
    assert_eq!(saved.end - saved.start, jiff::SignedDuration::from_hours(1));
    assert_eq!(offer_of(&effects), Some(None), "the notice goes");

    let again = run(&mut focus, CommandId::OpenMessage, &rows);
    assert!(asks(&again).is_empty(), "a second Return saves nothing");
}

#[test]
fn a_message_with_no_event_says_so_and_offers_nothing() {
    let (mut focus, rows) = with_a_message_open(true);

    let effects = answered_event(&mut focus, &rows, Ok(None));

    assert_eq!(
        toast_of(&effects).as_deref(),
        Some(postio_ui::offer::NO_EVENT)
    );
    assert_eq!(offer_of(&effects).flatten(), None);
}

#[test]
fn a_refusal_is_said_in_its_own_words() {
    let (mut focus, rows) = with_a_message_open(true);

    let effects = answered_event(
        &mut focus,
        &rows,
        Err("The model is not running".to_owned()),
    );

    assert_eq!(
        toast_of(&effects).as_deref(),
        Some("The model is not running")
    );
}

#[test]
fn without_a_model_the_key_says_what_is_needed_and_asks_nothing() {
    let (mut focus, rows) = with_a_message_open(false);

    for command in [CommandId::EventFromMessage, CommandId::ContactFromSignature] {
        let effects = run(&mut focus, command, &rows);

        assert!(asks(&effects).is_empty(), "{command:?}: {effects:?}");
        assert_eq!(
            toast_of(&effects).as_deref(),
            Some(postio_ui::offer::NEEDS_A_MODEL),
            "{command:?}"
        );
    }
}

#[test]
fn moving_to_another_message_drops_the_notice_and_a_late_answer_is_not_shown() {
    let (mut focus, rows) = with_a_message_open(true);
    let (ticket, stamp) = event_asked(&mut focus, &rows);

    let moved = run(&mut focus, CommandId::PrevInConversation, &rows);
    assert_eq!(offer_of(&moved), Some(None), "the notice is cleared");
    let late = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::EventOffer {
                stamp,
                answer: Ok(Some(thursday())),
            },
        ),
        &rows,
    );

    assert_eq!(offer_of(&late).flatten(), None, "{late:?}");
    assert!(toast_of(&late).is_none());
}

#[test]
fn a_signature_is_offered_and_return_adds_the_sender_with_its_details() {
    let (mut focus, rows) = with_a_message_open(true);
    let effects = run(&mut focus, CommandId::ContactFromSignature, &rows);
    let (ticket, stamp) = asks(&effects)
        .into_iter()
        .find_map(|(ticket, request)| match request {
            Request::ContactFromSignature { stamp, .. } => Some((ticket, stamp)),
            _ => None,
        })
        .expect("the signature is asked about");

    let shown_offer = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ContactOffer {
                stamp,
                answer: Ok(Some(signed())),
            },
        ),
        &rows,
    );
    let banner = offer_of(&shown_offer).flatten().expect("a notice");
    assert!(banner.text.contains("Ben Ortiz"), "{banner:?}");
    assert_eq!(banner.action, "Add contact");

    let effects = run(&mut focus, CommandId::AcceptOffer, &rows);
    let added = asks(&effects)
        .into_iter()
        .find_map(|(_, request)| match request {
            Request::Post(Command::ContactEdit {
                action: ContactEditAction::AddSender { address, details },
            }) => Some((address, details)),
            _ => None,
        })
        .expect("the sender is added");
    assert_eq!(added.0, "ben@example.com");
    assert_eq!(added.1, signed().details);
    assert_eq!(offer_of(&effects), Some(None));
}

#[test]
fn the_offer_s_commands_are_the_controller_s_only_over_an_open_message() {
    let (reading, _) = with_a_message_open(true);
    let (mut listing, rows, _) = window_on_harbor(2);
    let _ = run(&mut listing, CommandId::Back, &rows);
    for id in [
        CommandId::EventFromMessage,
        CommandId::ContactFromSignature,
        CommandId::AcceptOffer,
    ] {
        assert!(reading.answers(id), "{id:?} over the open message");
        assert!(!listing.answers(id), "{id:?} over the list");
    }
}

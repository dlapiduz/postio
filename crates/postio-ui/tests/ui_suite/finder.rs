use postio_ui::finder::*;

fn person(name: &str, addresses: &[&str]) -> postio_model::Contact {
    let owned = |id: i64, name: Option<&str>, address: &str| {
        postio_model::ContactAddress::new(
            postio_model::AddressId::new(id),
            postio_model::EmailAddress::new(name, address),
        )
    };
    let mut person = postio_model::Contact::new(owned(1, Some(name), addresses[0]));
    for (at, address) in addresses.iter().enumerate().skip(1) {
        person.addresses.push(owned(at as i64 + 1, None, address));
    }
    person
}

#[test]
fn a_person_with_two_addresses_is_found_by_either_and_offered_once() {
    let ada = person(
        "Ada Lovelace",
        &["ada@work.example", "lovelace@home.example"],
    );
    for query in ["ada", "work.example", "home.example"] {
        let hits = contacts(std::slice::from_ref(&ada), query);
        assert_eq!(hits.len(), 1, "{query} finds ada once");
        assert_eq!(hits[0].name, "Ada Lovelace");
        assert_eq!(
            hits[0].addresses,
            ["ada@work.example", "lovelace@home.example"],
            "the hit carries every address, preferred first"
        );
        assert_eq!(
            contact_query(&hits[0]),
            "with:ada@work.example,lovelace@home.example",
            "picking them searches every address, not the first"
        );
    }
}

#[test]
fn every_mode_has_a_marker_and_a_purpose() {
    assert!(
        !MODES.is_empty(),
        "a table nobody filled in explains nothing"
    );
    for mode in MODES {
        assert!(!mode.marker.is_empty(), "{mode:?} has no marker");
        assert!(!mode.purpose.is_empty(), "{mode:?} says nothing it is for");
    }
}

#[test]
fn prefixes_are_unique_and_exactly_one_mode_has_none() {
    let mut prefixes: Vec<char> = MODES.iter().filter_map(|mode| mode.prefix).collect();
    let before = prefixes.len();
    prefixes.sort_unstable();
    prefixes.dedup();
    assert_eq!(
        prefixes.len(),
        before,
        "two modes answer to the same character, so one of them is unreachable"
    );
    assert_eq!(
        MODES.iter().filter(|mode| mode.prefix.is_none()).count(),
        1,
        "exactly one mode is what the box already is; the rest are typed into it"
    );
}

#[test]
fn the_modes_the_box_ships_are_all_here() {
    let purpose_of = |prefix: Option<char>| {
        MODES
            .iter()
            .find(|mode| mode.prefix == prefix)
            .map(|mode| mode.purpose)
    };
    assert_eq!(purpose_of(None), Some("Search all mail"));
    assert_eq!(purpose_of(Some('>')), Some("Run a command"));
    assert_eq!(purpose_of(Some('#')), Some("Go to a folder"));
    assert_eq!(purpose_of(Some('+')), Some("Add a label"));
    assert_eq!(purpose_of(Some('@')), Some("Find a correspondent"));
}

use postio_core::aim::{RowFacts, RowKind};
use postio_core::{
    ActionId, Availability, Command, CommandId, Context, Keymap, MessageTarget, Scope, Selection,
};
use postio_model::ids::{AccountId, LabelId, MailboxId, MessageId, ThreadId};

fn defaults() -> Keymap {
    Keymap::resolve(&postio_config::KeyBindings::default())
}

fn an_account() -> Availability {
    Availability::open(Scope::Account(AccountId::new(1)))
}

fn places() -> Vec<Place> {
    let place = |kind, name: &str, count, go, destination| Place {
        kind,
        name: name.to_owned(),
        count: Some(count),
        go,
        destination,
    };
    vec![
        place(
            PlaceKind::Mailbox,
            "Inbox",
            312,
            Some(ActionId::Builtin(CommandId::GoToInbox)),
            Destination::Mailbox(MailboxId::new(1)),
        ),
        place(
            PlaceKind::Mailbox,
            "Archive",
            18_204,
            None,
            Destination::Mailbox(MailboxId::new(2)),
        ),
        place(
            PlaceKind::Folder,
            "Receipts",
            214,
            None,
            Destination::Mailbox(MailboxId::new(3)),
        ),
        place(
            PlaceKind::Label,
            "Travel",
            12,
            None,
            Destination::Label(LabelId::new(1)),
        ),
        place(
            PlaceKind::SavedSearch,
            "Waiting on reply",
            5,
            None,
            Destination::Search("is:unread".to_owned()),
        ),
    ]
}

fn named<'a>(hits: &'a [PlaceHit<'_>]) -> Vec<&'a str> {
    hits.iter().map(|hit| hit.place.name.as_str()).collect()
}

#[test]
fn typing_arch_gives_the_three_groups_screen_09_draws() {
    let places = places();
    let found = blend("arch", &places, &defaults(), Context::List, an_account());

    let first = found.commands.first().expect("a command matches arch");
    assert_eq!(first.id, ActionId::Builtin(CommandId::Archive));
    assert_eq!(first.binding.as_deref(), Some("e"));
    assert_eq!(
        found.commands,
        postio_ui::palette::entries(&defaults(), Context::List, an_account(), "arch"),
        "the commands are the palette's own, ranked as it ranks them"
    );

    assert_eq!(named(&found.places), ["Archive"]);
    assert_eq!(found.places[0].place.count, Some(18_204));

    assert_eq!(found.search.as_deref(), Some("arch"));
}

#[test]
fn places_are_ranked_and_carry_the_key_that_goes_there() {
    let places = places();
    let found = blend("in", &places, &defaults(), Context::List, an_account());
    assert_eq!(named(&found.places), ["Inbox", "Waiting on reply"]);
    assert_eq!(found.places[0].binding.as_deref(), Some("g i"));
    assert_eq!(found.places[1].binding, None);
}

#[test]
fn a_leading_chevron_narrows_the_bar_to_commands() {
    let places = places();
    let only = blend(">arch", &places, &defaults(), Context::List, an_account());
    assert!(!only.commands.is_empty(), "no command matched >arch");
    assert_eq!(
        only.commands,
        blend("arch", &places, &defaults(), Context::List, an_account()).commands
    );
    assert!(only.places.is_empty(), "{:?}", only.places);
    assert_eq!(only.search, None);
    assert_eq!(
        Some(COMMANDS_ONLY),
        MODES
            .iter()
            .find(|mode| mode.purpose == "Run a command")
            .and_then(|mode| mode.prefix),
        "the bar's prefix for commands is the finder's"
    );
}

#[test]
fn an_empty_bar_blends_nothing() {
    let places = places();
    assert_eq!(
        blend("  ", &places, &defaults(), Context::List, an_account()),
        Blend::default()
    );
    assert_ne!(
        blend("in", &places, &defaults(), Context::List, an_account()),
        Blend::default(),
        "and something typed is something to blend"
    );
}

/// "tide" is a word to search for; a command whose letters contain it in order must not lead.
#[test]
fn a_word_that_names_no_command_leads_with_the_search() {
    let places = places();
    let found = blend("tide", &places, &defaults(), Context::List, an_account());
    assert!(found.search_first(), "{:?}", found.commands);
    let found = blend("harbour", &places, &defaults(), Context::List, an_account());
    assert!(found.search_first());
}

#[test]
fn a_word_that_names_a_command_leaves_it_first() {
    let places = places();
    let found = blend("arch", &places, &defaults(), Context::List, an_account());
    assert!(!found.search_first());
    let found = blend("always", &places, &defaults(), Context::List, an_account());
    assert!(!found.search_first(), "a word of its title names it");
}

#[test]
fn naming_is_by_the_start_of_words_not_scattered_letters() {
    assert!(is_named_by("arch", "Archive"));
    assert!(is_named_by("mark read", "Mark as read"));
    assert!(is_named_by("IMAGES", "Always show images from this sender"));
    assert!(!is_named_by("tide", "Always show images from this sender"));
    assert!(!is_named_by("", "Archive"));
    assert!(!is_named_by("chive", "Archive"));
}

struct Conversations;

impl RowFacts for Conversations {
    fn row_kind(&self, message: MessageId) -> RowKind {
        RowKind::Thread(ThreadId::new(message.get()))
    }
}

#[test]
fn a_command_from_the_bar_acts_on_what_it_opened_over() {
    let held = Held {
        scope: None,
        selection: Selection::These(vec![
            MessageId::new(1),
            MessageId::new(2),
            MessageId::new(3),
        ]),
        cursor: Some(MessageId::new(4)),
    };
    let places = places();
    let run = blend("arch", &places, &defaults(), Context::List, an_account()).commands[0].id;
    let ActionId::Builtin(id) = run;
    assert_eq!(
        held.aimed(Command::default_for(id), &Conversations),
        Command::Archive {
            target: MessageTarget::Threads(vec![
                ThreadId::new(1),
                ThreadId::new(2),
                ThreadId::new(3),
            ]),
        }
    );
    let cursor = Held {
        selection: Selection::default(),
        ..held
    };
    assert_eq!(
        cursor.aimed(Command::default_for(id), &Conversations),
        Command::Archive {
            target: MessageTarget::Thread(ThreadId::new(4)),
        }
    );
}

use postio_model::contact_group::RecipientCandidate;
use postio_model::{Contact, EmailAddress};

use postio_model::{AddressId, ContactAddress};
use postio_ui::recipients::*;

fn owned(id: i64, name: Option<&str>, address: &str) -> ContactAddress {
    ContactAddress::new(AddressId::new(id), EmailAddress::new(name, address))
}

fn person(name: &str, addresses: &[&str]) -> Contact {
    let base = addresses[0].len() as i64 * 100;
    let mut person = Contact::new(owned(base, Some(name), addresses[0]));
    for (i, address) in addresses.iter().enumerate().skip(1) {
        person.addresses.push(owned(base + i as i64, None, address));
    }
    person
}

fn correspondent(name: &str, address: &str, seen: u32, days_ago: i64, sent: u32) -> Correspondent {
    let mut contact = person(name, &[address]);
    contact.times_seen = seen;
    contact.last_seen_at = Some(
        jiff::civil::datetime(2026, 9, 26, 16, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp()
            - jiff::SignedDuration::from_hours(24 * days_ago),
    );
    Correspondent {
        contact,
        sent_count: sent,
    }
}

fn addresses(candidates: &[RecipientCandidate]) -> Vec<String> {
    candidates
        .iter()
        .map(|candidate| match candidate {
            RecipientCandidate::Contact(address) => address.address.clone(),
            RecipientCandidate::Group { name, .. } => format!("group:{name}"),
        })
        .collect()
}

#[test]
fn an_address_written_to_ranks_above_one_only_seen() {
    let rows = [
        correspondent("Grant Holloway", "grant@example.com", 100, 0, 0),
        correspondent("Grace Abara", "grace@example.net", 50, 30, 42),
    ];
    assert_eq!(
        addresses(&suggest(&[], &rows, "gra", 8)),
        ["grace@example.net", "grant@example.com"]
    );
}

#[test]
fn equals_are_ranked_by_the_later_seen_then_the_more_seen() {
    let rows = [
        correspondent("Ada One", "ada.one@example.com", 5, 10, 3),
        correspondent("Ada Two", "ada.two@example.com", 5, 2, 3),
        correspondent("Ada Three", "ada.three@example.com", 9, 10, 3),
        correspondent("Ada Four", "ada.four@example.com", 99, 0, 7),
    ];
    assert_eq!(
        addresses(&suggest(&[], &rows, "ada", 8)),
        [
            "ada.four@example.com",
            "ada.two@example.com",
            "ada.three@example.com",
            "ada.one@example.com",
        ]
    );
}

#[test]
fn a_letter_written_outranks_the_band_and_the_band_outranks_sightings() {
    let mut made = correspondent("Grace Made", "grace@example.org", 0, 0, 0);
    made.contact.source = postio_model::ContactSource::User;
    made.contact.last_seen_at = None;
    let rows = [
        correspondent("Grant Robot", "grant@example.com", 400, 0, 0),
        made,
        correspondent("Graham Friend", "graham@example.net", 3, 60, 2),
    ];
    assert_eq!(
        addresses(&suggest(&[], &rows, "gra", 8)),
        [
            "graham@example.net",
            "grace@example.org",
            "grant@example.com"
        ]
    );
}

#[test]
fn groups_come_first() {
    let rows = [
        correspondent("Grace Abara", "grace@example.net", 5, 3, 1),
        correspondent("Lin Graham", "lin@example.com", 1, 9, 0),
        correspondent("Ada Lovelace", "ada@example.com", 90, 0, 90),
    ];
    let groups = [
        (
            "Gravel run".to_owned(),
            vec![EmailAddress::new(None::<String>, "ada@example.com")],
        ),
        ("Grand empty".to_owned(), Vec::new()),
    ];
    assert_eq!(
        addresses(&suggest(&groups, &rows, "gra", 8)),
        ["group:Gravel run", "grace@example.net", "lin@example.com"]
    );
    assert_eq!(addresses(&suggest(&groups, &rows, "gra", 2)).len(), 2);
}

#[test]
fn a_person_is_offered_once_per_address_under_one_name() {
    let mut ada = person("Ada Lovelace", &["ada@work.example", "ada@home.example"]);
    ada.name = Some("Ada Lovelace".to_owned());
    ada.seen_name = Some("A. King".to_owned());
    let rows = [Correspondent::from(ada)];
    let offered = suggest(&[], &rows, "ada@home", 8);
    assert_eq!(
        addresses(&offered),
        ["ada@work.example", "ada@home.example"],
        "a match on any address offers the person, preferred address first"
    );
    assert!(offered.iter().all(|candidate| matches!(
        candidate,
        RecipientCandidate::Contact(address) if address.name.as_deref() == Some("Ada Lovelace")
    )));
}

#[test]
fn accepting_keeps_what_came_before() {
    let ada = RecipientCandidate::Contact(EmailAddress::new(Some("Ada"), "ada@example.com"));
    assert_eq!(
        accepted("grace@example.net, ada@", &ada),
        "grace@example.net, Ada <ada@example.com>, "
    );
}

#[test]
fn a_group_is_its_members() {
    let group = RecipientCandidate::Group {
        name: "Tide".into(),
        members: vec![
            EmailAddress::new(None::<String>, "ada@example.com"),
            EmailAddress::new(None::<String>, "grace@example.net"),
        ],
    };
    assert_eq!(
        accepted("tide", &group),
        "ada@example.com, grace@example.net, "
    );
}

#[test]
fn three_letters_are_not_enough_to_look_up() {
    assert_eq!(prefix("x@example.com, ada"), None);
    assert_eq!(prefix("x@example.com, ada@"), Some("ada@"));
}

#[test]
fn ranked_by_kind_a_robot_or_a_list_never_outranks_a_person_unless_you_write_to_it() {
    let mut noisy = correspondent("Alpha Alerts", "alerts@alpha.example", 900, 0, 0);
    noisy.contact.kind = postio_model::ContactKind::Automated;
    let mut list = correspondent("Alpha List", "list@alpha.example", 800, 0, 0);
    list.contact.kind = postio_model::ContactKind::List;
    let mut posted_to = correspondent("Alpha Dev List", "dev@alpha.example", 5, 90, 3);
    posted_to.contact.kind = postio_model::ContactKind::List;
    let mut quiet = correspondent("Alpha Person", "person@alpha.example", 2, 300, 0);
    quiet.contact.kind = postio_model::ContactKind::Person;
    let directory = [noisy, list, posted_to, quiet];
    let order = |by_kind: bool| -> Vec<String> {
        suggest_ranked(&[], &directory, "alpha", 10, by_kind)
            .into_iter()
            .filter_map(|c| match c {
                RecipientCandidate::Contact(c) => Some(c.address),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        order(false),
        [
            "dev@alpha.example",
            "alerts@alpha.example",
            "list@alpha.example",
            "person@alpha.example"
        ],
        "unranked: written-to first, then recency"
    );
    assert_eq!(
        order(true),
        [
            "dev@alpha.example",
            "person@alpha.example",
            "alerts@alpha.example",
            "list@alpha.example"
        ],
        "ranked: the person before the robot and the list nobody writes to"
    );
    assert_eq!(
        suggest(&[], &directory, "alpha", 10),
        suggest_ranked(&[], &directory, "alpha", 10, false)
    );
}

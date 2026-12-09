use postio_ffi::{ContactTabFfi, Session, SessionOptions, SurfaceKindFfi, UiEvent};
use postio_model::EmailAddress;
use postio_storage::repository::ContactRepository;
use postio_storage::test_support;

use crate::focus::heard;

async fn with_people() -> std::sync::Arc<Session> {
    with_people_in(test_support::memory().await).await
}

async fn with_people_in(database: postio_storage::Store) -> std::sync::Arc<Session> {
    {
        let connection = database.connect().await.expect("a connection");
        let contacts = ContactRepository::new(&connection);
        for (name, email) in [
            ("Ada Moreno", "ada@example.org"),
            ("Adam Okoro", "adam@example.net"),
            ("Ben Adeyemi", "ben@example.net"),
        ] {
            contacts
                .create(Some(name), &[EmailAddress::new(None::<String>, email)])
                .await
                .expect("a person");
        }
    }
    Session::open(SessionOptions::in_memory_with(database)).expect("a session")
}

async fn row_when_ready(
    session: &std::sync::Arc<Session>,
    index: u32,
) -> postio_ffi::ContactRowViewFfi {
    loop {
        let s = session.clone();
        if let Some(row) = tokio::task::spawn_blocking(move || s.focus_contacts_row(index))
            .await
            .expect("the read")
        {
            return row;
        }
        assert!(
            heard(session, 20, |event| {
                matches!(event, UiEvent::FocusContactsRows { .. })
            })
            .await,
            "row {index} never landed"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn g_c_draws_the_frame_rows_in_letters_and_the_card_of_the_cursor() {
    let session = with_people().await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("open_contacts"))
        .await
        .expect("g c");

    let mut counted = None;
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusContacts { view } if view.loaded => {
                counted = Some(view.clone());
                true
            }
            _ => false,
        })
        .await,
        "the frame is drawn once the counts are read"
    );
    let view = counted.expect("seen");
    assert_eq!(view.total, 3);
    assert_eq!(view.strip.total, "3");
    assert_eq!(view.strip.tabs.len(), 5);
    assert!(view.strip.review.is_none());

    let first = row_when_ready(&session, 0).await;
    assert_eq!(
        (first.name.as_str(), first.letter.as_deref()),
        ("Ada Moreno", Some("A"))
    );
    assert_eq!(first.avatar.text, "AM");
    let third = row_when_ready(&session, 2).await;
    assert_eq!(
        (third.name.as_str(), third.letter.as_deref()),
        ("Ben Adeyemi", Some("B"))
    );

    let mut card = None;
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusContactsCard { card: Some(shown) } => {
                card = Some(shown.clone());
                true
            }
            _ => false,
        })
        .await,
        "the card of the first row"
    );
    let card = card.expect("seen");
    assert_eq!(card.name, "Ada Moreno");
    assert_eq!(card.addresses[0].address, "ada@example.org");
    assert_eq!(card.tiles.len(), 4);
    assert_eq!(card.months.bars.len(), 12);

    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("next_message"))
        .await
        .expect("j");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusContactsCursor { index: Some(1) }
        ))
        .await
    );

    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_contacts_filter("ben".into()))
        .await
        .expect("typed");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusContacts { view } if view.total == 1 && view.filter == "ben"
        ))
        .await,
        "the list is the filter's"
    );
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.focus_contacts_tab(ContactTabFfi::Companies))
        .await
        .expect("a tab");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusContacts { view } if view.strip.tabs.iter().any(|t| t.on && t.title == "Companies")
        ))
        .await
    );

    let s = session.clone();
    tokio::task::spawn_blocking(move || {
        s.invoke("back");
        s.invoke("back");
    })
    .await
    .expect("escape");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusCloseSurface {
                kind: SurfaceKindFfi::Contacts
            }
        ))
        .await,
        "Escape clears the filter, then leaves"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn cmd_e_edits_the_person_and_cmd_s_saves_what_was_typed() {
    use postio_ffi::EditChangeFfi;

    let database = test_support::memory().await;
    let session = with_people_in(database.clone()).await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("open_contacts"))
        .await
        .expect("g c");
    row_when_ready(&session, 0).await;
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusContactsCard { card: Some(_) }
        ))
        .await,
        "the card is read before it is edited"
    );

    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("contact_edit"))
        .await
        .expect("cmd e");
    let mut opened = None;
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusContactEdit { view: Some(view) } => {
                opened = Some(view.clone());
                true
            }
            _ => false,
        })
        .await,
        "the form is drawn"
    );
    let form = opened.expect("seen");
    assert_eq!(form.title, "Editing Ada Moreno");
    assert_eq!(form.addresses[0].text, "ada@example.org");

    let s = session.clone();
    tokio::task::spawn_blocking(move || {
        s.focus_contact_edit_change(EditChangeFfi::Title {
            text: "Finance lead".into(),
        });
        s.invoke("back");
    })
    .await
    .expect("typed, then Esc");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusContactEdit { view: Some(view) } if view.armed.is_some()
        ))
        .await,
        "the first Esc on an edited form arms"
    );
    assert!(session.focus_contact_edit().is_some(), "and the form stays");

    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("contact_save"))
        .await
        .expect("cmd s");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusContactEdit { view: None }
        ))
        .await,
        "Save puts the form away"
    );
    let title = tokio::time::timeout(
        postio_test_support::scaled(std::time::Duration::from_secs(10)),
        async {
            loop {
                let connection = database.connect().await.expect("a connection");
                let found = ContactRepository::new(&connection)
                    .by_address("ada@example.org")
                    .await
                    .expect("a read")
                    .and_then(|saved| saved.title);
                if found.is_some() {
                    return found;
                }
                session.next_event().await?;
            }
        },
    )
    .await
    .ok()
    .flatten();
    assert_eq!(title.as_deref(), Some("Finance lead"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_lists_the_keys_known_for_the_person_and_where_each_came_from() {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let keys = postio_storage::repository::KeyRepository::new(&connection);
        let ada = EmailAddress::new(None::<String>, "ada@example.org");
        for key in postio_signature::keys_in(include_bytes!(
            "../../../postio-model/tests/corpus/keys/ada-a.asc"
        )) {
            keys.record(&postio_storage::repository::NewKey {
                fingerprint: &key.fingerprint,
                kind: postio_storage::repository::KeyKind::OpenPgp,
                keyblock: &key.keyblock,
                primary_uid: key.primary_uid.as_deref(),
                revoked: false,
                addresses: std::slice::from_ref(&ada),
                source: postio_storage::repository::KeySource::Autocrypt,
                message: None,
                at: 1_772_528_400,
            })
            .await
            .expect("a key");
        }
    }
    let session = with_people_in(database).await;
    let s = session.clone();
    tokio::task::spawn_blocking(move || s.invoke("open_contacts"))
        .await
        .expect("g c");
    assert!(
        heard(&session, 20, |event| matches!(
            event,
            UiEvent::FocusContacts { view } if view.loaded
        ))
        .await
    );
    let _ = row_when_ready(&session, 0).await;

    let mut keyed = None;
    assert!(
        heard(&session, 20, |event| match event {
            UiEvent::FocusContactsCard { card: Some(shown) } if !shown.keys.is_empty() => {
                keyed = Some(shown.clone());
                true
            }
            _ => false,
        })
        .await,
        "the card of the first row"
    );
    let card = keyed.expect("seen");
    assert_eq!(card.name, "Ada Moreno");
    assert_eq!(card.keys_title.as_deref(), Some("Keys"));
    assert_eq!(card.keys[0].text, "From ada@example.org's Autocrypt header");
    assert!(
        card.keys[0]
            .fingerprint
            .split(' ')
            .all(|group| group.len() == 4),
        "grouped in fours: {}",
        card.keys[0].fingerprint
    );
    session.shutdown();
}

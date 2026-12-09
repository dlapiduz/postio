use std::sync::Arc;
use std::time::Duration;

use postio_ffi::{Session, SessionOptions, ThreadBannerFfi, UiEvent};
use postio_model::Message;
use postio_storage::repository::{MessageRepository, StoredBody};
use postio_storage::test_support;

use crate::focus::{cursor_on_the_first_row, heard};

const LETTER: &str =
    "The crane is booked for Monday.\n\n-- \nAda Byron\nChief Engineer\n+1 555 0100";

#[derive(Debug)]
struct ReadsSignatures;

impl postio_ai::SystemModel for ReadsSignatures {
    fn ask(
        &self,
        _: &str,
        _: &str,
        schema: &serde_json::Value,
        _: Duration,
    ) -> Result<String, postio_ai::SystemRefusal> {
        if !schema.to_string().contains("\"details\"") {
            return Err(postio_ai::SystemRefusal::Declined);
        }
        Ok(r#"{"details":[{"kind":"name","value":"Ada Byron"},{"kind":"title","value":"Chief Engineer"},{"kind":"phone","value":"+1 555 0100"}]}"#.to_owned())
    }

    fn is_available(&self) -> bool {
        true
    }

    fn identity(&self) -> String {
        "scripted".to_owned()
    }
}

async fn offer(session: &Session) -> Option<Option<ThreadBannerFfi>> {
    let mut shown = None;
    heard(session, 5, |event| match event {
        UiEvent::FocusMessageOffer { banner } => {
            shown = Some(banner.clone());
            true
        }
        _ => false,
    })
    .await;
    shown
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signature_s_details_are_offered_on_the_message_and_taken_only_when_accepted() {
    let database = test_support::memory().await;
    {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        message.subject = Some("The crane".to_owned());
        message.from = vec![postio_model::EmailAddress::new(
            Some("Ada"),
            "ada@example.com",
        )];
        let id = repository.create(&mut message).await.expect("a message");
        repository
            .set_body(
                id,
                &StoredBody {
                    text: Some(LETTER.to_owned()),
                    html: None,
                    headers: None,
                    headers_truncated: false,
                    encoding_problems: false,
                },
                postio_model::message::BodyState::Full,
            )
            .await
            .expect("the body is stored");
    }
    let session = Session::open(
        SessionOptions::in_memory_with(database)
            .with_config_for_test("[focus.model]\nendpoint = \"system\"\n")
            .with_system_model(Arc::new(ReadsSignatures)),
    )
    .expect("a session");
    cursor_on_the_first_row(&session).await;
    session.focus_activate(0);
    session.focus_surface_opened(postio_ffi::SurfaceKindFfi::Message);

    session.invoke("contact_from_signature");

    let banner = offer(&session)
        .await
        .flatten()
        .expect("the offer is handed to the app to draw");
    assert_eq!(
        banner.text,
        "Ada Byron \u{b7} Chief Engineer \u{b7} +1 555 0100 \u{2014} from the signature"
    );
    assert_eq!(banner.action, "Add contact");
    assert_eq!(banner.key.as_deref(), Some("Return"));

    session.invoke("accept_offer");

    assert_eq!(
        offer(&session).await,
        Some(None),
        "accepted, the offer is put away"
    );
    session.shutdown();
}

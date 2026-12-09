use std::sync::{Arc, Mutex};

use std::time::Duration;

use postio_ffi::{Session, SessionOptions, TranslationFfi, TranslatorFfi, UiEvent};

use crate::focus::heard;
use postio_model::{EmailAddress, Message};
use postio_storage::repository::{MessageRepository, StoredBody};
use postio_storage::test_support;

struct Mac {
    installed: bool,
    asked: Mutex<Vec<String>>,
}

impl TranslatorFfi for Mac {
    fn language_of(&self, text: String) -> Option<String> {
        Some(
            if text.starts_with("Hello") {
                "en"
            } else {
                "de"
            }
            .to_owned(),
        )
    }

    fn installed(&self, _: String, _: String) -> bool {
        self.installed
    }

    fn translate(&self, text: String, _: String, _: String) -> Option<String> {
        self.asked.lock().unwrap().push(text);
        Some("Hello, the invoice is attached.".to_owned())
    }
}

async fn a_store_with(
    text: Option<&str>,
    html: Option<&str>,
    translator: Option<Arc<dyn TranslatorFfi>>,
) -> (Arc<Session>, i64, postio_storage::Store) {
    let database = test_support::memory().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let blobs =
        postio_storage::BlobStore::open(scratch.path(), &postio_storage::test_support::blob_keys())
            .expect("a blob store");
    let id = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let mut message = Message::new(account.id, inbox, jiff::Timestamp::now());
        message.from = vec![EmailAddress::new(Some("Lena"), "lena@example.com")];
        let id = repository.create(&mut message).await.expect("a message");
        repository
            .set_body(
                id,
                &StoredBody {
                    text: text.map(str::to_owned),
                    html: html.map(str::to_owned),
                    headers: None,
                    headers_truncated: false,
                    encoding_problems: false,
                },
                postio_model::message::BodyState::Full,
            )
            .await
            .expect("the body is stored");
        id.get()
    };
    let mut options =
        SessionOptions::in_memory_with(database.clone()).with_blobs_for_test(blobs, scratch);
    if let Some(translator) = translator {
        options = options.with_translator_ffi(translator);
    }
    (Session::open(options).expect("a session"), id, database)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_in_german_is_translated_to_plain_text_and_the_stored_body_is_unchanged() {
    let mac = Arc::new(Mac {
        installed: true,
        asked: Mutex::default(),
    });
    let (session, message, database) = a_store_with(
        Some("Hallo, die Rechnung ist angehängt."),
        None,
        Some(mac.clone()),
    )
    .await;
    assert!(session.can_translate());
    let row: Vec<String> = session
        .focus_message_view(message, 0, 1)
        .actions
        .into_iter()
        .map(|verb| verb.command)
        .collect();
    assert!(
        row.contains(&postio_core::CommandId::TranslateMessage.to_string()),
        "the open message offers Translate: {row:?}"
    );
    assert_eq!(
        session.translate_message(message, "en".to_owned()).await,
        TranslationFfi::Translated {
            text: "Hello, the invoice is attached.".to_owned(),
            from: "de".to_owned(),
            to: "en".to_owned(),
        }
    );
    assert_eq!(
        *mac.asked.lock().unwrap(),
        ["Hallo, die Rechnung ist angehängt."]
    );
    let connection = database.connect().await.expect("a connection");
    let stored = MessageRepository::new(&connection)
        .body(postio_model::MessageId::new(message))
        .await
        .expect("read")
        .expect("a body");
    assert_eq!(
        stored.text.as_deref(),
        Some("Hallo, die Rechnung ist angehängt.")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mail_with_only_html_is_translated_from_its_words_not_its_markup() {
    let mac = Arc::new(Mac {
        installed: true,
        asked: Mutex::default(),
    });
    let (session, message, _) =
        a_store_with(None, Some("<p>Hallo <b>Welt</b></p>"), Some(mac.clone())).await;
    session.translate_message(message, "en".to_owned()).await;
    let asked = mac.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].contains("Hallo") && !asked[0].contains('<'),
        "{asked:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pair_that_is_not_installed_is_reported_for_the_apps_own_sheet() {
    let mac = Arc::new(Mac {
        installed: false,
        asked: Mutex::default(),
    });
    let (session, message, _) = a_store_with(Some("Hallo"), None, Some(mac.clone())).await;
    assert_eq!(
        session.translate_message(message, "en".to_owned()).await,
        TranslationFfi::NotInstalled {
            from: "de".to_owned(),
            to: "en".to_owned()
        }
    );
    assert!(mac.asked.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_translator_translate_is_not_offered() {
    let (session, message, _) = a_store_with(Some("Hallo"), None, None).await;
    assert!(!session.can_translate());
    assert_eq!(
        session.translate_message(message, "en".to_owned()).await,
        TranslationFfi::Unavailable
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn translate_on_the_open_message_draws_the_translation_and_escape_puts_the_original_back() {
    let mac = Arc::new(Mac {
        installed: true,
        asked: Mutex::default(),
    });
    let (session, message, _) = a_store_with(
        Some("Hallo, die Rechnung ist angehängt."),
        None,
        Some(mac.clone()),
    )
    .await;
    session.set_translation_language("en".to_owned());
    session.open_focus(postio_ffi::FocusScopeFfi::Inbox);
    let deadline = std::time::Instant::now() + postio_test_support::scaled(Duration::from_secs(10));
    while session.focus_row_at(0).is_none() {
        assert!(std::time::Instant::now() < deadline, "the row never landed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    session.focus_activate(0);
    session.focus_surface_opened(postio_ffi::SurfaceKindFfi::Message);

    session.invoke("translate_message");
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusTranslation { message: shown, shown: Some(TranslationFfi::Translated { text, from, to }) }
                if *shown == message
                    && text == "Hello, the invoice is attached."
                    && from == "de"
                    && to == "en"
        ))
        .await,
        "the translation is handed to the app to draw"
    );

    session.invoke("back");
    assert!(
        heard(&session, 10, |event| matches!(
            event,
            UiEvent::FocusTranslation { message: shown, shown: None } if *shown == message
        ))
        .await,
        "Esc shows the original"
    );
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_translated_words_are_a_plain_text_document_marked_with_the_way_back() {
    let (session, message, _) = a_store_with(None, Some("<p>Hallo <b>Welt</b></p>"), None).await;
    assert_eq!(
        session
            .focus_reader_document(message, postio_ffi::RemoteImagesFfi::Blocked, None, 1440)
            .translation,
        None,
        "the original is not marked"
    );

    let document =
        session.focus_translated_document(message, "Hello <b>world</b>".to_owned(), 1440);

    assert!(
        document.html.contains("Hello &lt;b&gt;world") && !document.html.contains("Hallo"),
        "the translator's words are text, never markup: {}",
        document.html
    );
    assert_eq!(document.render_mode, None);
    let words = document.translation.expect("a translated document says so");
    assert_eq!(words.note, "Translated on this Mac");
    assert_eq!(
        (words.verb.label.as_str(), words.verb.command.as_str()),
        ("Original", "back")
    );
    assert_eq!(words.replaces, "translate_message");
}

#[test]
fn a_translation_that_did_not_happen_says_why_except_where_macos_asks() {
    use postio_ffi::translation_refusal;
    let pair = || ("de".to_owned(), "en".to_owned());
    for shown in [
        TranslationFfi::SameLanguage,
        TranslationFfi::UnknownLanguage,
        TranslationFfi::Failed,
        TranslationFfi::Unavailable,
    ] {
        let said = translation_refusal(shown.clone());
        assert!(
            said.as_deref().is_some_and(|said| !said.is_empty()),
            "{shown:?} is silent"
        );
    }
    assert_eq!(
        translation_refusal(TranslationFfi::SameLanguage).as_deref(),
        Some("This message is already in your language")
    );
    let (from, to) = pair();
    assert_eq!(
        translation_refusal(TranslationFfi::NotInstalled { from, to }),
        None
    );
    let (from, to) = pair();
    assert_eq!(
        translation_refusal(TranslationFfi::Translated {
            text: String::new(),
            from,
            to
        }),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_is_translated_into_the_letter_s_language_and_waits_in_the_suggestion_until_tab() {
    let mac = Arc::new(Mac {
        installed: true,
        asked: Mutex::default(),
    });
    let (session, message, _) = a_store_with(
        Some("Hallo, die Rechnung ist angehängt."),
        None,
        Some(mac.clone()),
    )
    .await;
    crate::focus::cursor_on_the_first_row(&session).await;
    session.invoke("reply");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusComposer { .. }
        ))
        .await
    );

    let pressed = session.key(
        Some("l"),
        None,
        postio_ffi::ModifiersFfi {
            control: false,
            option: false,
            shift: true,
            command: true,
        },
        postio_ffi::UiContext::Composer,
        true,
    );
    assert_eq!(
        pressed,
        postio_ffi::KeyOutcomeFfi::Command {
            id: "translate_reply".to_owned()
        },
        "Cmd+Shift+L is its key while writing"
    );
    session.invoke("translate_reply");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusTranslateReplyWanted
        ))
        .await,
        "what is written is asked for first"
    );
    let mut draft = session
        .reply_draft_ffi(message, false)
        .expect("a reply draft");
    draft.body = "Hello, I will pay on Friday.".to_owned();
    draft.body_html = None;
    draft.rich = false;
    session.focus_translate_reply(draft);

    let mut shown = None;
    assert!(
        heard(&session, 5, |event| match event {
            UiEvent::FocusSuggestion { view: Some(view) } => {
                shown = Some(view.clone());
                true
            }
            _ => false,
        })
        .await,
        "the translation waits beside the draft"
    );
    let view = shown.expect("a suggestion");
    assert_eq!(
        view.title,
        "Your reply in German \u{b7} translated on this computer"
    );
    assert_eq!(view.choices.len(), 1);
    assert_eq!(
        view.choices[0].paragraphs,
        ["Hello, the invoice is attached."],
        "the translator's words, as the fake gives them"
    );
    assert_eq!(
        mac.asked.lock().unwrap().as_slice(),
        ["Hello, I will pay on Friday."],
        "only what the person wrote went to the translator"
    );

    session.invoke("use_suggestion");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusInsertSuggestion {
                replacing: postio_ffi::ReplacingFfi::Draft,
                ..
            }
        ))
        .await,
        "Tab replaces the draft with it"
    );
    session.shutdown();
}

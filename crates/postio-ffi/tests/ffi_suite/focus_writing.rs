use std::sync::{Arc, Mutex};
use std::time::Duration;

use postio_ffi::{
    DraftEditFfi, DraftFfi, EditorDoc, KeyOutcomeFfi, ModifiersFfi, ReplacingFfi, RewriteStyleFfi,
    Session, SessionOptions, SuggestionFfi, UiContext, UiEvent,
};
use postio_model::Message;
use postio_storage::repository::{MessageRepository, StoredBody};
use postio_storage::test_support;

use crate::focus::{cursor_on_the_first_row, heard, heard_within};

const SYSTEM: &str = "[focus.model]\nendpoint = \"system\"\nneeds_action = false\n\
                      digest_summary = false\nlike_this = false\n";

const ASKED: &str = "Can you approve the Atlas budget by Friday?";

#[derive(Debug, Default)]
struct Scripted {
    short: bool,
    asked: Mutex<Vec<String>>,
}

impl Scripted {
    fn heard(&self, words: &str) -> bool {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .any(|data| data.contains(words))
    }
}

impl postio_ai::SystemModel for Scripted {
    fn ask(
        &self,
        _: &str,
        data: &str,
        schema: &serde_json::Value,
        _: Duration,
    ) -> Result<String, postio_ai::SystemRefusal> {
        self.asked.lock().unwrap().push(data.to_owned());
        let schema = schema.to_string();
        let has = |field: &str| schema.contains(&format!("\"{field}\""));
        Ok(if has("simple") && self.short {
            r#"{"simple":"yes","one":"Yes, I will.","two":"Sorry, I cannot.","three":""}"#
        } else if has("simple") {
            r#"{"simple":"no","one":"","two":"","three":""}"#
        } else if has("reply") {
            r#"{"reply":"Yes, I will approve it.\n\nExpect it on Friday."}"#
        } else if has("subject") {
            r#"{"subject":"Slides for Thursday"}"#
        } else if has("unanswered") {
            r#"{"attachment":"The slides are attached.","unanswered":""}"#
        } else if has("text") {
            r#"{"text":"Hi Tove.\n\nWhich bits?"}"#
        } else {
            return Err(postio_ai::SystemRefusal::Declined);
        }
        .to_owned())
    }

    fn is_available(&self) -> bool {
        true
    }

    fn identity(&self) -> String {
        "scripted".to_owned()
    }
}

async fn asked_by_ada(config: &str, model: Arc<Scripted>) -> (Arc<Session>, i64) {
    let database = test_support::memory().await;
    let id = {
        let connection = database.connect().await.expect("a connection");
        let (account, inbox) = test_support::account_with_inbox(&connection).await;
        let repository = MessageRepository::new(&connection);
        let at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1);
        let mut message = Message::new(account.id, inbox, at);
        message.subject = Some("Atlas Q3 budget".to_owned());
        message.date = Some(at);
        message.from = vec![postio_model::EmailAddress::new(
            Some("Ada"),
            "ada@example.com",
        )];
        message.to = vec![account.address.clone()];
        let id = repository.create(&mut message).await.expect("a message");
        let threads = postio_storage::repository::ThreadRepository::new(&connection);
        let mut thread = postio_model::Thread::new(account.id);
        thread.subject = message.subject.clone();
        threads.create(&mut thread).await.expect("a thread");
        threads.add_message(thread.id, id).await.expect("threaded");
        repository
            .set_body(
                id,
                &StoredBody {
                    text: Some(ASKED.to_owned()),
                    html: None,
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
    let session = Session::open(
        SessionOptions::in_memory_with(database)
            .with_config_for_test(config)
            .with_system_model(model),
    )
    .expect("a session");
    (session, id)
}

async fn opened(session: &Session, command: &str) {
    cursor_on_the_first_row(session).await;
    session.invoke(command);
    assert!(
        heard(session, 5, |event| matches!(
            event,
            UiEvent::FocusComposer { .. }
        ))
        .await,
        "{command} opens the composer"
    );
}

fn saying(session: &Session, message: i64, words: &str) -> DraftFfi {
    let mut draft = session
        .reply_draft_ffi(message, false)
        .expect("a reply draft");
    draft.body = words.to_owned();
    draft.body_html = None;
    draft.rich = false;
    draft
}

async fn suggestion(session: &Session) -> Option<Option<SuggestionFfi>> {
    let mut shown = None;
    heard(session, 5, |event| match event {
        UiEvent::FocusSuggestion { view } => {
            shown = Some(view.clone());
            true
        }
        _ => false,
    })
    .await;
    shown
}

async fn offered(session: &Session, message: i64) -> SuggestionFfi {
    session.invoke("suggest_reply");
    assert!(
        heard(session, 5, |event| matches!(
            event,
            UiEvent::FocusSuggestReplyWanted
        ))
        .await,
        "the draft is asked for first"
    );
    session.focus_suggest_reply(saying(session, message, "Sounds good."));
    suggestion(session)
        .await
        .flatten()
        .expect("a suggestion is shown")
}

const BARE: ModifiersFfi = ModifiersFfi {
    control: false,
    option: false,
    shift: false,
    command: false,
};

fn tab(session: &Session) -> KeyOutcomeFfi {
    session.key(None, Some("Tab"), BARE, UiContext::Composer, true)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_suggested_reply_is_drawn_beside_the_draft_and_tab_takes_it() {
    let model = Arc::new(Scripted::default());
    let (session, message) = asked_by_ada(SYSTEM, Arc::clone(&model)).await;
    opened(&session, "reply").await;
    assert_eq!(
        tab(&session),
        KeyOutcomeFfi::Unhandled,
        "Tab is the field's"
    );

    let view = offered(&session, message).await;

    assert_eq!(view.title, "Suggested reply");
    assert_eq!(view.choices.len(), 1);
    assert_eq!(
        view.choices[0].paragraphs,
        ["Yes, I will approve it.", "Expect it on Friday."]
    );
    assert_eq!(
        (view.used.key.as_str(), view.used.label.as_str()),
        ("Tab", "Use it")
    );
    assert_eq!(
        (view.dismissed.key.as_str(), view.dismissed.label.as_str()),
        ("Esc", "Dismiss")
    );
    assert!(model.heard("Sounds good."), "the draft so far went along");
    assert_eq!(
        tab(&session),
        KeyOutcomeFfi::Command {
            id: "use_suggestion".to_owned()
        },
        "while one is shown Tab takes it, typing or not"
    );

    session.invoke("use_suggestion");
    let mut inserted = None;
    assert!(
        heard(&session, 5, |event| match event {
            UiEvent::FocusInsertSuggestion {
                paragraphs,
                replacing,
            } => {
                inserted = Some((paragraphs.clone(), *replacing));
                true
            }
            _ => false,
        })
        .await
    );
    assert_eq!(
        inserted,
        Some((
            vec![
                "Yes, I will approve it.".to_owned(),
                "Expect it on Friday.".to_owned()
            ],
            ReplacingFfi::Nothing
        ))
    );
    assert_eq!(suggestion(&session).await, Some(None), "and it is put away");
    assert_eq!(tab(&session), KeyOutcomeFfi::Unhandled);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_puts_the_suggestion_away_and_the_composer_stays() {
    let model = Arc::new(Scripted::default());
    let (session, message) = asked_by_ada(SYSTEM, model).await;
    opened(&session, "reply").await;
    let _ = offered(&session, message).await;

    session.invoke("back");

    let mut closed = false;
    let mut put_away = false;
    heard(&session, 5, |event| match event {
        UiEvent::FocusCloseSurface { .. } => {
            closed = true;
            true
        }
        UiEvent::FocusSuggestion { view: None } => {
            put_away = true;
            true
        }
        _ => false,
    })
    .await;
    assert!(
        put_away && !closed,
        "Esc dismisses; the draft is still open"
    );
    assert_eq!(tab(&session), KeyOutcomeFfi::Unhandled);
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn short_answers_are_choices_and_a_click_takes_that_one() {
    let model = Arc::new(Scripted {
        short: true,
        ..Scripted::default()
    });
    let (session, message) = asked_by_ada(SYSTEM, model).await;
    opened(&session, "reply").await;

    let view = offered(&session, message).await;
    let lines: Vec<&str> = view
        .choices
        .iter()
        .map(|choice| choice.line.as_str())
        .collect();
    assert_eq!(lines, ["Yes, I will.", "Sorry, I cannot."]);

    session.focus_use_choice(1);
    let mut inserted = None;
    assert!(
        heard(&session, 5, |event| match event {
            UiEvent::FocusInsertSuggestion { paragraphs, .. } => {
                inserted = Some(paragraphs.clone());
                true
            }
            _ => false,
        })
        .await
    );
    assert_eq!(inserted, Some(vec!["Sorry, I cannot.".to_owned()]));
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rewrite_asks_for_the_text_and_says_what_tab_replaces() {
    for (selected, replacing, sent) in [
        (None, ReplacingFfi::Draft, "hi tove wich bits"),
        (
            Some("wich bits".to_owned()),
            ReplacingFfi::Selection,
            "wich bits",
        ),
        (
            Some("  ".to_owned()),
            ReplacingFfi::Draft,
            "hi tove wich bits",
        ),
    ] {
        let model = Arc::new(Scripted::default());
        let (session, message) = asked_by_ada(SYSTEM, Arc::clone(&model)).await;
        opened(&session, "reply").await;

        session.invoke("fix_grammar");
        let mut style = None;
        assert!(
            heard(&session, 5, |event| match event {
                UiEvent::FocusRewriteWanted { style: wanted } => {
                    style = Some(*wanted);
                    true
                }
                _ => false,
            })
            .await
        );
        assert_eq!(style, Some(RewriteStyleFfi::Grammar));
        session.focus_rewrite(
            RewriteStyleFfi::Grammar,
            selected,
            Some(saying(&session, message, "hi tove wich bits")),
        );

        let view = suggestion(&session).await.flatten().expect("a rewrite");
        assert_eq!(view.title, "Spelling and grammar");
        assert_eq!(view.choices[0].paragraphs, ["Hi Tove.", "Which bits?"]);
        assert!(model.heard(sent), "the model read {sent:?}");

        session.invoke("use_suggestion");
        let mut replaced = None;
        assert!(
            heard(&session, 5, |event| match event {
                UiEvent::FocusInsertSuggestion { replacing, .. } => {
                    replaced = Some(*replacing);
                    true
                }
                _ => false,
            })
            .await
        );
        assert_eq!(replaced, Some(replacing));
        session.shutdown();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_document_to_rewrite_it_says_so_and_asks_nothing() {
    let model = Arc::new(Scripted::default());
    let (session, _) = asked_by_ada(SYSTEM, Arc::clone(&model)).await;
    opened(&session, "reply").await;
    session.invoke("rewrite_shorter");
    assert!(
        heard(&session, 5, |event| matches!(
            event,
            UiEvent::FocusRewriteWanted { .. }
        ))
        .await
    );

    session.focus_rewrite(RewriteStyleFfi::Shorter, None, None);

    let mut said = None;
    assert!(
        heard(&session, 5, |event| match event {
            UiEvent::FocusToast { text, .. } => {
                said = Some(text.clone());
                true
            }
            _ => false,
        })
        .await
    );
    assert_eq!(said.as_deref(), Some("Nothing written to rewrite"));
    assert!(model.asked.lock().unwrap().is_empty());
    session.shutdown();
}

async fn draft_wanted(session: &Session, within: Duration) -> Option<DraftEditFfi> {
    let mut wanted = None;
    heard_within(session, within, |event| match event {
        UiEvent::FocusComposerDraftWanted { edit } => {
            wanted = Some(*edit);
            true
        }
        _ => false,
    })
    .await;
    wanted
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subject_is_suggested_from_the_body_with_its_keys() {
    let model = Arc::new(Scripted::default());
    let (session, message) = asked_by_ada(SYSTEM, Arc::clone(&model)).await;
    opened(&session, "reply").await;

    session.invoke("suggest_subject");
    let patience = postio_test_support::scaled(Duration::from_secs(5));
    assert_eq!(
        draft_wanted(&session, patience).await,
        Some(DraftEditFfi::SuggestSubject)
    );
    session.focus_composer_draft(
        DraftEditFfi::SuggestSubject,
        saying(&session, message, "Here are the slides for Thursday."),
    );

    let mut suggested = None;
    assert!(
        heard(&session, 5, |event| match event {
            UiEvent::FocusSubjectSuggested { text, keys, spoken } => {
                suggested = Some((text.clone(), keys.clone(), spoken.clone()));
                true
            }
            _ => false,
        })
        .await
    );
    let (text, keys, spoken) = suggested.expect("a subject");
    assert_eq!(spoken, format!("{text}. {keys}"));
    assert_eq!(text, "Slides for Thursday");
    assert_eq!(
        keys,
        "Suggestion from your model \u{b7} Tab use \u{b7} Esc dismiss"
    );
    assert!(model.heard("Here are the slides for Thursday."));
    session.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_in_writing_checks_the_draft_and_the_answer_is_a_line() {
    let model = Arc::new(Scripted::default());
    let (session, message) = asked_by_ada(SYSTEM, model).await;
    opened(&session, "reply").await;

    session.focus_composer_edited();
    let patience = postio_test_support::scaled(Duration::from_secs(5));
    assert_eq!(
        draft_wanted(&session, patience).await,
        Some(DraftEditFfi::CheckDraft)
    );
    session.focus_composer_draft(
        DraftEditFfi::CheckDraft,
        saying(&session, message, "The slides are attached."),
    );

    let mut line = None;
    assert!(
        heard(&session, 5, |event| match event {
            UiEvent::FocusDraftNote { line: said } => {
                line = Some(said.clone());
                true
            }
            _ => false,
        })
        .await
    );
    assert_eq!(
        line.flatten().as_deref(),
        Some(
            "You mention an attachment (\u{201c}The slides are attached.\u{201d}) but none is attached"
        )
    );
    session.shutdown();
}

#[test]
fn a_suggestion_goes_into_the_document_in_one_undo_step() {
    let doc = EditorDoc::new();
    let _ = doc.load("<p>hi tove</p><p>wich bits</p>".to_owned());
    assert_eq!(doc.selected_text(), None, "a caret selects nothing");

    let _ = doc.insert_suggestion(
        vec!["Hi Tove.".to_owned(), "Which bits?".to_owned()],
        ReplacingFfi::Draft,
    );
    assert_eq!(doc.html(), "<p>Hi Tove.</p><p>Which bits?</p>");
    let undone = doc.undo();
    assert_eq!(doc.html(), "<p>hi tove</p><p>wich bits</p>");
    assert!(!undone.can_undo, "one step took it and one gives it back");

    let _ = doc.select(3, 7);
    assert_eq!(doc.selected_text().as_deref(), Some("tove"));
    let _ = doc.insert_suggestion(vec!["Tove".to_owned()], ReplacingFfi::Selection);
    assert_eq!(doc.html(), "<p>hi Tove</p><p>wich bits</p>");
}

#[test]
fn a_reply_goes_in_below_what_is_written_and_a_rewrite_leaves_the_quote() {
    let doc = EditorDoc::new();
    let _ = doc.load("<p>Sounds good.</p>".to_owned());
    let end = doc.text().encode_utf16().count() as u32;
    let _ = doc.select(end, end);
    let _ = doc.insert_suggestion(vec!["Yes.".to_owned()], ReplacingFfi::Nothing);
    assert_eq!(doc.html(), "<p>Sounds good.</p><p>Yes.</p>");

    let quoted = EditorDoc::new();
    let _ = quoted.load(
        "<p>ok</p><blockquote data-postio-quoted=\"\"><p>Can you?</p></blockquote>".to_owned(),
    );
    let _ = quoted.insert_suggestion(vec!["Okay.".to_owned()], ReplacingFfi::Draft);
    assert_eq!(
        quoted.html(),
        "<p>Okay.</p><blockquote data-postio-quoted=\"1\"><p>Can you?</p></blockquote>"
    );
}

#[test]
fn a_plain_draft_takes_a_suggestion_as_paragraphs() {
    let paragraphs = vec!["Yes.".to_owned(), "Friday.".to_owned()];
    assert_eq!(
        postio_ffi::plain_with_suggestion(String::new(), paragraphs.clone(), ReplacingFfi::Nothing),
        "Yes.\n\nFriday."
    );
    assert_eq!(
        postio_ffi::plain_with_suggestion(
            "Sounds good.\n".to_owned(),
            paragraphs.clone(),
            ReplacingFfi::Nothing
        ),
        "Sounds good.\n\nYes.\n\nFriday."
    );
    assert_eq!(
        postio_ffi::plain_with_suggestion("old".to_owned(), paragraphs, ReplacingFfi::Draft),
        "Yes.\n\nFriday."
    );
}

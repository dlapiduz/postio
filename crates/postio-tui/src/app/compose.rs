//! The composer: the controller says which one opens, what it offers about its thread, when its
//! draft is saved and when it closes; the keys and the text are this app's.

use postio_body::replying::ReplyKind;
use postio_focus::{ComposerKind, Input as Told, Intent, SurfaceKind};
use postio_model::MessageId;
use postio_ui::compose::{ChooserView, OlderReplyView};
use postio_ui::keymap::{KeyContext, Outcome};

use super::{App, Effect, Focus};

#[derive(Debug, Default)]
pub(crate) struct Writing {
    pub chooser: Option<ChooserView>,
    /// Keys 1, 2 and 3 are its while it holds the keyboard, as it does when it first shows.
    pub on_chooser: bool,
    pub older: Option<OlderReplyView>,
    pub newer: Vec<postio_model::listing::MessageSummary>,
    pub quoted: bool,
    pub suggestion: Option<postio_ui::compose::Suggested>,
}

impl App {
    pub(super) fn edited(&mut self) -> Vec<Effect> {
        let mut effects = self.tell(Told::ComposerEdited);
        effects.push(Effect::Redraw);
        effects
    }

    pub(crate) fn writing(&self) -> &Writing {
        &self.writing
    }

    pub(super) fn show_composer_intent(&mut self, intent: Intent) -> Vec<Effect> {
        let writing = &mut self.writing;
        match intent {
            Intent::Composer { kind, message } => {
                *writing = Writing::default();
                return self.write(kind, message);
            }
            Intent::CloseSurface(SurfaceKind::Composer) => return self.composer_closed(),
            Intent::SaveDraft { composition } => return self.save_for(composition),
            Intent::ComposerDraftWanted(edit) => {
                return match self.composer.as_ref().map(|c| c.draft()) {
                    Some(draft) => self.tell(Told::ComposerDraft(edit, Box::new(draft))),
                    None => Vec::new(),
                };
            }
            Intent::DraftNote(line) => {
                if let Some(composer) = self.composer.as_mut() {
                    composer.set_note(line);
                }
            }
            Intent::SubjectSuggested { text, source } => {
                if let Some(composer) = self.composer.as_mut() {
                    composer.offer_subject(&text, &source);
                }
            }
            Intent::ComposerDraft(draft) => return self.redraft(*draft),
            Intent::SuggestReplyWanted => {
                return match self.composer.as_ref().map(|composer| composer.own_text()) {
                    Some(draft) => self.tell(Told::SuggestReply { draft }),
                    None => Vec::new(),
                };
            }
            Intent::RewriteWanted(style) => {
                return match self.composer.as_ref().map(|c| c.rewrite_source()) {
                    Some((text, selection)) => self.tell(Told::Rewrite {
                        style,
                        text,
                        selection,
                    }),
                    None => Vec::new(),
                };
            }
            Intent::Suggestion(suggested) => writing.suggestion = suggested,
            Intent::InsertSuggestion(paragraphs, replacing) => {
                let Some(composer) = self.composer.as_mut() else {
                    return Vec::new();
                };
                composer.insert_suggestion(&paragraphs, replacing);
                self.focus = Focus::Composer;
                return self.edited();
            }
            Intent::NewerMessages(Some(ids)) => return vec![Effect::ReadNewer(ids)],
            Intent::ForwardChooser(view) => {
                writing.on_chooser |= writing.chooser.is_none();
                writing.chooser = Some(*view);
            }
            Intent::OlderReply(view) => writing.older = view.map(|view| *view),
            Intent::NewerMessages(None) => writing.newer.clear(),
            Intent::QuotedExpanded(expanded) => writing.quoted = expanded,
            _ => return Vec::new(),
        }
        vec![Effect::Redraw]
    }

    pub(super) fn suggestion_key(
        &mut self,
        key: &crossterm::event::KeyEvent,
    ) -> Option<Vec<Effect>> {
        let tab = key.code == crossterm::event::KeyCode::Tab && key.modifiers.is_empty();
        if !tab || self.writing.suggestion.is_none() {
            return None;
        }
        Some(self.tell(Told::Command(postio_core::CommandId::UseSuggestion)))
    }

    pub(super) fn newer_read(
        &mut self,
        rows: Vec<postio_model::listing::MessageSummary>,
    ) -> Vec<Effect> {
        if self
            .writing
            .older
            .as_ref()
            .is_none_or(|older| !older.newer_shown)
        {
            return Vec::new();
        }
        self.writing.newer = rows;
        vec![Effect::Redraw]
    }

    /// A card's key, as the controller names it, chooses it: the registry offers this terminal
    /// no key of its own for them. Any other key puts the keyboard in the fields, with nothing typed.
    pub(super) fn forward_chooser_key(&mut self, key: &crossterm::event::KeyEvent) -> Vec<Effect> {
        use crossterm::event::{KeyCode, KeyModifiers};
        let card = match key.code {
            KeyCode::Char(typed) if key.modifiers.difference(KeyModifiers::SHIFT).is_empty() => {
                self.writing.chooser.as_ref().and_then(|chooser| {
                    chooser.cards.iter().position(|card| {
                        card.key.as_deref() == Some(typed.encode_utf8(&mut [0; 4]))
                    })
                })
            }
            _ => None,
        };
        if let Some(card) = card {
            return self.forward_card_clicked(card);
        }
        if let Outcome::Command(id) = self.keys.press(key, KeyContext::Composer, false)
            && id == "back"
        {
            return self.composer_command(&id);
        }
        self.writing.on_chooser = false;
        vec![Effect::Redraw]
    }

    pub(super) fn forward_card_clicked(&mut self, index: usize) -> Vec<Effect> {
        let form = self
            .writing
            .chooser
            .as_ref()
            .and_then(|chooser| chooser.cards.get(index))
            .map(|card| card.form);
        match form {
            Some(form) => self.tell(Told::ForwardFormClicked(form)),
            None => Vec::new(),
        }
    }

    fn write(&mut self, kind: ComposerKind, message: Option<MessageId>) -> Vec<Effect> {
        let reply = |kind| message.map(|message| vec![Effect::ReplySource { kind, message }]);
        match kind {
            ComposerKind::New => self
                .account_here()
                .map(|account| self.compose(postio_model::Draft::new(account))),
            ComposerKind::Reply => reply(ReplyKind::Reply),
            ComposerKind::ReplyAll => reply(ReplyKind::ReplyAll),
            // Built as This; the controller has the engine build any other form, which replaces it.
            ComposerKind::Forward { .. } => reply(ReplyKind::Forward),
            ComposerKind::Draft => message.map(|message| vec![Effect::Resume(message)]),
            ComposerKind::ThreadDraft { draft } => Some(vec![Effect::ResumeDraft(draft)]),
            _ => None,
        }
        .unwrap_or_default()
    }

    /// The same composition, so its saves keep writing the same draft.
    fn redraft(&mut self, draft: postio_model::Draft) -> Vec<Effect> {
        let Some(composer) = self.composer.as_ref() else {
            return self.compose(draft);
        };
        let identities = self
            .accounts
            .iter()
            .find(|account| account.id == draft.account_id)
            .map(|account| account.identities.clone())
            .unwrap_or_default();
        self.composer = Some(
            crate::composer::Composer::new(composer.generation(), draft)
                .with_identities(identities),
        );
        self.edited()
    }

    /// Its draft waits for the controller's word on saving it.
    fn composer_closed(&mut self) -> Vec<Effect> {
        self.closed_composer = self.composer.take();
        self.writing = Writing::default();
        self.detached = false;
        self.focus = match self.ctl.top_surface() {
            Some(SurfaceKind::Message) if self.reading.is_some() => Focus::Reader,
            _ => Focus::List,
        };
        vec![Effect::Redraw]
    }

    fn save_for(&mut self, composition: u64) -> Vec<Effect> {
        let composer = match self.composer.as_ref() {
            Some(composer) => Some(composer),
            None => self.closed_composer.as_ref(),
        };
        let kept = composer.map(|composer| (composer.generation(), composer.draft()));
        if self.composer.is_none() {
            self.closed_composer = None;
        }
        match kept {
            Some((generation, draft))
                if postio_model::draft::closing(&draft) == postio_model::draft::Closing::Keep =>
            {
                vec![Effect::SaveDraft {
                    generation,
                    composition: Some(composition),
                    draft: Box::new(draft),
                }]
            }
            Some((generation, draft)) => {
                let mut effects = vec![Effect::DiscardDraft {
                    generation,
                    known: draft.id.is_assigned().then_some(draft.id),
                }];
                effects.extend(self.tell(Told::DraftSaved {
                    composition,
                    saved: Ok(false),
                }));
                effects
            }
            None => self.tell(Told::DraftSaved {
                composition,
                saved: Ok(false),
            }),
        }
    }

    /// Closed with nothing said about saving it and nothing worth keeping: discarded if it was
    /// ever saved.
    pub(super) fn drop_closed_composer(&mut self) -> Vec<Effect> {
        let Some(composer) = self.closed_composer.as_ref() else {
            return Vec::new();
        };
        let draft = composer.draft();
        if postio_model::draft::closing(&draft) == postio_model::draft::Closing::Keep {
            return Vec::new();
        }
        let generation = composer.generation();
        self.closed_composer = None;
        vec![Effect::DiscardDraft {
            generation,
            known: draft.id.is_assigned().then_some(draft.id),
        }]
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyModifiers};

    use super::*;
    use crate::app::{Input, update};
    use crate::test_support::{app, key, type_text};

    #[test]
    fn a_suggested_subject_is_drawn_under_the_subject_and_tab_takes_it() {
        use crate::test_support::screen;
        let mut app = app((120, 36));
        app.compose(postio_model::Draft::new(postio_model::AccountId::new(1)));
        update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        let _ = app.show_composer_intent(Intent::SubjectSuggested {
            text: "Slides for Thursday".to_owned(),
            source: "a-small-model".to_owned(),
        });

        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("Slides for Thursday"), "{drawn}");
        assert!(
            drawn.contains("Suggestion from a-small-model \u{b7} Tab use \u{b7} Esc dismiss"),
            "{drawn}"
        );
        assert_eq!(app.composer().expect("open").draft().subject, "");

        update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            app.composer().expect("open").draft().subject,
            "Slides for Thursday"
        );
        assert!(!screen(120, 36, &app).contains("Tab use"));
    }

    fn writing_with_a_model(size: (u16, u16)) -> App {
        let mut app = app(size);
        let mut places = crate::test_support::places_with_features();
        places.features.section = crate::places::Section::new(crate::test_support::with_model());
        crate::test_support::seed_places(&mut app, places);
        app.compose(postio_model::Draft::new(postio_model::AccountId::new(1)));
        app
    }

    #[test]
    fn a_subject_the_model_suggests_reaches_the_screen() {
        use crate::test_support::{asked, screen};
        let mut app = writing_with_a_model((120, 36));
        for _ in 0..2 {
            update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        }
        type_text(&mut app, "Here are the slides for Thursday.");

        let effects = update(&mut app, key(KeyCode::Char('j'), KeyModifiers::ALT));
        let (ticket, composition) = asked(&effects)
            .into_iter()
            .find_map(|(ticket, request)| match request {
                postio_focus::Request::ComposeSubject { composition, .. } => {
                    Some((ticket, composition))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("alt+j asks for a subject: {effects:?}"));
        update(
            &mut app,
            Input::FocusReply(
                ticket,
                postio_focus::Reply::ComposeSubject {
                    composition,
                    subject: Ok(Some("Slides for Thursday".to_owned())),
                },
            ),
        );

        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("› Slides for Thursday"), "{drawn}");
    }

    fn replying_with_a_model() -> App {
        use crate::test_support::{conversation, local, places_with_features, press, show_focus};
        let mut app = app(SIZE);
        let mut places = places_with_features();
        places.features.section = crate::places::Section::new(crate::test_support::with_model());
        crate::test_support::seed_places(&mut app, places);
        let thread = conversation(1, "Ada", "Tide gate", "", local(23, 9, 0));
        show_focus(
            &mut app,
            vec![postio_ui::focus_list::FocusRow::conversation(thread)],
        );
        update(&mut app, press('r'));
        let found = crate::composer::tests::a_message_and_its_account();
        update(
            &mut app,
            Input::ReplySource {
                kind: ReplyKind::Reply,
                found: Some(Box::new(found)),
            },
        );
        assert!(app.composer().is_some(), "r opened a reply");
        app
    }

    const SIZE: (u16, u16) = (120, 36);

    fn answered(
        app: &mut App,
        keys: &str,
        answer: impl FnOnce(u64) -> postio_focus::Reply,
    ) -> postio_focus::Request {
        let effects = crate::test_support::press_keys(app, keys);
        let (ticket, stamp, request) = crate::test_support::asked(&effects)
            .into_iter()
            .find_map(|(ticket, request)| match request {
                postio_focus::Request::SuggestReply { stamp, .. }
                | postio_focus::Request::Rewrite { stamp, .. } => Some((ticket, stamp, request)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{keys} asks the model: {effects:?}"));
        update(app, Input::FocusReply(ticket, answer(stamp)));
        request
    }

    fn suggested(choices: &[&[&str]]) -> impl FnOnce(u64) -> postio_focus::Reply {
        let choices = choices
            .iter()
            .map(|choice| choice.iter().map(|&words| words.to_owned()).collect())
            .collect();
        move |stamp| postio_focus::Reply::ReplySuggested {
            stamp,
            answer: Ok(Some(choices)),
        }
    }

    fn written(app: &App) -> String {
        app.composer().expect("still writing").own_text()
    }

    fn at(drawn: &str, words: &str) -> (u16, u16) {
        drawn
            .lines()
            .enumerate()
            .find_map(|(row, line)| {
                let column = line.find(words)?;
                Some((
                    u16::try_from(line[..column].chars().count()).ok()?,
                    u16::try_from(row).ok()?,
                ))
            })
            .unwrap_or_else(|| panic!("{words:?} is not drawn:\n{drawn}"))
    }

    #[test]
    fn a_suggested_reply_waits_above_the_draft_until_tab_and_one_undo_takes_it_back() {
        use crate::test_support::screen;
        let mut app = replying_with_a_model();
        type_text(&mut app, "Sounds");
        let asked = answered(
            &mut app,
            "<A-J>",
            suggested(&[&["Yes, I will approve it.", "Expect it on Friday."]]),
        );
        assert!(
            matches!(&asked, postio_focus::Request::SuggestReply { draft, .. } if draft == "Sounds"),
            "the model is asked with what is written: {asked:?}"
        );

        let drawn = screen(SIZE.0, SIZE.1, &app);
        for words in [
            "Suggested reply",
            "Yes, I will approve it.",
            "Expect it on Friday.",
            "Use it Tab",
            "Dismiss Esc",
        ] {
            assert!(drawn.contains(words), "{words:?}:\n{drawn}");
        }
        assert_eq!(written(&app), "Sounds", "outside the draft until Tab");
        let saved = crate::test_support::press_keys(&mut app, "<C-s>");
        assert!(
            saved.iter().all(|effect| !matches!(
                effect,
                Effect::SaveDraft { draft, .. } if draft.body_markdown.as_deref().is_some_and(|body| body.contains("approve"))
            )),
            "never saved before Tab: {saved:?}"
        );

        update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            written(&app),
            "Sounds\n\nYes, I will approve it.\n\nExpect it on Friday."
        );
        assert!(!screen(SIZE.0, SIZE.1, &app).contains("Suggested reply"));

        update(&mut app, key(KeyCode::Char('z'), KeyModifiers::CONTROL));
        assert_eq!(written(&app), "Sounds", "one undo step");
    }

    #[test]
    fn escape_puts_the_suggestion_away_and_leaves_the_composer_open() {
        use crate::test_support::screen;
        let mut app = replying_with_a_model();
        answered(&mut app, "<A-J>", suggested(&[&["Yes."]]));
        assert!(screen(SIZE.0, SIZE.1, &app).contains("Suggested reply"));

        update(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));

        assert!(!screen(SIZE.0, SIZE.1, &app).contains("Suggested reply"));
        assert_eq!(written(&app), "");
        assert_eq!(
            app.focus(),
            Focus::Composer,
            "Esc dismissed, it did not leave"
        );
    }

    #[test]
    fn short_answers_are_each_a_choice_tab_takes_the_first_and_a_click_any() {
        use crate::test_support::{click_at, screen};
        let mut app = replying_with_a_model();
        answered(
            &mut app,
            "<A-J>",
            suggested(&[&["Yes, I will."], &["Sorry, I cannot."]]),
        );
        let drawn = screen(SIZE.0, SIZE.1, &app);
        assert!(drawn.contains("› Yes, I will. Tab"), "{drawn}");
        assert!(drawn.contains("› Sorry, I cannot."), "{drawn}");

        click_at(&mut app, SIZE, at(&drawn, "Sorry, I cannot."));

        assert_eq!(written(&app), "Sorry, I cannot.");
    }

    #[test]
    fn a_rewrite_of_the_draft_is_offered_beside_it_and_tab_replaces_it() {
        use crate::test_support::screen;
        let mut app = replying_with_a_model();
        type_text(&mut app, "hi tove wich bits");
        answered(&mut app, "<C-A-g>", |stamp| {
            postio_focus::Reply::Rewritten {
                stamp,
                answer: Ok(Some("Hi Tove, which bits?".to_owned())),
            }
        });

        let drawn = screen(SIZE.0, SIZE.1, &app);
        assert!(drawn.contains("Spelling and grammar"), "{drawn}");
        assert!(drawn.contains("Hi Tove, which bits?"), "{drawn}");
        assert_eq!(written(&app), "hi tove wich bits");

        update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(written(&app), "Hi Tove, which bits?");
        let editor = app.composer().expect("still writing").markdown();
        assert!(
            editor.ends_with("Ada wrote:"),
            "the attribution stays: {editor:?}"
        );
        update(&mut app, key(KeyCode::Char('z'), KeyModifiers::CONTROL));
        assert_eq!(written(&app), "hi tove wich bits");
    }

    #[test]
    fn a_note_about_the_draft_is_drawn_under_the_editor_and_leaves_when_cleared() {
        use crate::test_support::screen;
        let mut app = app((120, 36));
        app.compose(postio_model::Draft::new(postio_model::AccountId::new(1)));
        let note = "Not yet answered: \u{201c}Can you come?\u{201d}".to_owned();
        let _ = app.show_composer_intent(Intent::DraftNote(Some(note.clone())));
        assert!(screen(120, 36, &app).contains(&note));

        let _ = app.show_composer_intent(Intent::DraftNote(None));
        assert!(!screen(120, 36, &app).contains("Not yet answered"));
    }

    #[test]
    fn escape_leaves_the_composer_and_saves_what_was_written() {
        let mut app = app((120, 36));
        app.compose(postio_model::Draft::new(postio_model::AccountId::new(1)));
        for _ in 0..3 {
            update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        }
        type_text(&mut app, "two words");
        let effects = update(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.composer().is_none());
        assert_eq!(app.focus(), Focus::List);
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::SaveDraft { .. })),
            "{effects:?}"
        );
    }

    #[test]
    fn forwarding_a_thread_offers_the_chooser_and_its_choice_replaces_the_draft() {
        use crate::test_support::{conversation, local, places, press, screen, seed_places};
        use postio_model::ForwardForm;
        let mut app = app((120, 36));
        seed_places(&mut app, places());
        let mut thread = conversation(1, "Ada", "Tide gate", "", local(23, 9, 0));
        thread.message_count = 3;
        crate::test_support::show_focus(
            &mut app,
            vec![postio_ui::focus_list::FocusRow::conversation(thread)],
        );
        let effects = update(&mut app, press('f'));
        let message = MessageId::new(1);
        assert!(
            effects.contains(&Effect::ReplySource {
                kind: ReplyKind::Forward,
                message
            }),
            "{effects:?}"
        );
        let found = crate::composer::tests::a_message_and_its_account();
        update(
            &mut app,
            Input::ReplySource {
                kind: ReplyKind::Forward,
                found: Some(Box::new(found)),
            },
        );
        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("Whole thread"), "{drawn}");
        let effects = update(&mut app, press('2'));
        let ticket = effects
            .iter()
            .find_map(|effect| match effect {
                Effect::Focus {
                    ticket,
                    request:
                        postio_focus::Request::SetForwardForm {
                            form: ForwardForm::Thread,
                            ..
                        },
                } => Some(*ticket),
                _ => None,
            })
            .unwrap_or_else(|| panic!("2 asks for the whole thread: {effects:?}"));
        let generation = app.composer().map(|composer| composer.generation());
        let mut whole = postio_model::Draft::new(postio_model::AccountId::new(1));
        whole.subject = "Fwd: the whole thread".to_owned();
        update(
            &mut app,
            Input::FocusReply(
                ticket,
                postio_focus::Reply::Forwarded {
                    form: ForwardForm::Thread,
                    answer: Ok(postio_model::Forwarded::Draft(Box::new(whole))),
                },
            ),
        );
        let composer = app.composer().expect("still writing");
        assert_eq!(composer.draft().subject, "Fwd: the whole thread");
        assert_eq!(
            Some(composer.generation()),
            generation,
            "the same composition"
        );
    }
}

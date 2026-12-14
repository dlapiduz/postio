//! Composer entry, path prompt, paste, schedule picker, and send handling.

use super::*;

impl App {
    pub fn compose(&mut self, draft: postio_model::Draft) -> Vec<Effect> {
        self.compositions += 1;
        let identities = self
            .accounts
            .iter()
            .find(|account| account.id == draft.account_id)
            .map(|account| account.identities.clone())
            .unwrap_or_default();
        self.composer = Some(
            crate::composer::Composer::new(self.compositions, draft).with_identities(identities),
        );
        self.saved_at = None;
        self.focus = Focus::Composer;
        self.detached = false;
        self.previewing = self.preview == postio_config::Preview::Split;
        let mut effects = Vec::new();
        // One the controller did not open is told of, so its keys and its save reach it.
        if self.ctl.top_surface() != Some(postio_focus::SurfaceKind::Composer) {
            effects.extend(self.tell(postio_focus::Input::SurfaceOpened(
                postio_focus::SurfaceKind::Composer,
            )));
        }
        effects.push(Effect::Redraw);
        effects
    }

    /// The keymap is asked in text entry, so a plain letter is handed back rather than resolved.
    pub(super) fn composer_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        if self.writing.on_chooser {
            return self.forward_chooser_key(key);
        }
        if self.scheduling.is_some() {
            return self.schedule_key(key);
        }
        if self.path_prompt.is_some() {
            return self.path_key(key);
        }
        if let Some(composer) = self.composer.as_mut() {
            let before = composer.edits();
            if composer.completion_key(*key) {
                let edited = composer.edits() != before;
                let mut effects = vec![Effect::Redraw];
                if edited {
                    effects.extend(self.tell(postio_focus::Input::ComposerEdited));
                }
                return effects;
            }
        }
        if let Some(effects) = self.suggestion_key(key) {
            return effects;
        }
        match self.keys.press(key, KeyContext::Composer, true) {
            Outcome::Command(id) => self.composer_command(&id),
            Outcome::Pending(_) => Vec::new(),
            Outcome::Unhandled => {
                let Some(composer) = self.composer.as_mut() else {
                    return Vec::new();
                };
                let before = composer.edits();
                let mut effects = Vec::new();
                if composer.type_key(*key) {
                    effects.push(Effect::Redraw);
                }
                let edited = composer.edits() != before;
                if let Some(prefix) = composer.wants_completion() {
                    effects.push(Effect::Recipients {
                        account: composer.draft().account_id,
                        prefix,
                    });
                }
                if edited {
                    effects.extend(self.tell(postio_focus::Input::ComposerEdited));
                }
                effects
            }
        }
    }

    pub(super) fn path_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        use crossterm::event::KeyCode;
        use tui_input::backend::crossterm::EventHandler;
        let Some(prompt) = self.path_prompt.as_mut() else {
            return Vec::new();
        };
        match key.code {
            KeyCode::Esc => self.path_prompt = None,
            KeyCode::Enter => {
                let typed = prompt.value().trim().to_owned();
                self.path_prompt = None;
                if !typed.is_empty() {
                    return vec![
                        Effect::Attach {
                            generation: self.compositions,
                            path: crate::paths::expand(&typed),
                        },
                        Effect::Redraw,
                    ];
                }
            }
            KeyCode::Tab => {
                let completed = crate::paths::complete(prompt.value());
                *prompt = tui_input::Input::default().with_value(completed);
            }
            _ => {
                prompt.handle_event(&crossterm::event::Event::Key(*key));
            }
        }
        vec![Effect::Redraw]
    }

    pub(super) fn paste(&mut self, pasted: &str) -> Vec<Effect> {
        if let Some(prompt) = self.path_prompt.as_mut() {
            let joined = format!("{}{}", prompt.value(), pasted.trim());
            *prompt = tui_input::Input::default().with_value(joined);
            return vec![Effect::Redraw];
        }
        if self.focus != Focus::Composer {
            return Vec::new();
        }
        let mut effects = Vec::new();
        for item in postio_ui::paste::classify(pasted) {
            match item {
                postio_ui::paste::PasteItem::File(path) => effects.push(Effect::Attach {
                    generation: self.compositions,
                    path,
                }),
                postio_ui::paste::PasteItem::Unreadable { path, reason } => {
                    let name = crate::paths::name_of(&path);
                    effects.extend(self.say(&format!("Could not attach {name}: {reason}")));
                }
                postio_ui::paste::PasteItem::Text(text) => {
                    if let Some(composer) = self.composer.as_mut() {
                        composer.insert(&text);
                        effects.extend(self.tell(postio_focus::Input::ComposerEdited));
                    }
                }
            }
        }
        effects.push(Effect::Redraw);
        effects
    }

    pub(super) fn schedule_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        use crossterm::event::KeyCode;
        let Some(times) = self.scheduling.clone() else {
            return Vec::new();
        };
        match key.code {
            KeyCode::Esc => {
                self.scheduling = None;
                vec![Effect::Redraw]
            }
            KeyCode::Char(digit @ '1'..='4') => {
                let index = usize::from(digit as u8 - b'1');
                self.scheduling = None;
                self.send_draft(Some(times[index].1.timestamp()))
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn send_draft(&mut self, at: Option<jiff::Timestamp>) -> Vec<Effect> {
        let Some(composer) = self.composer.as_ref() else {
            return Vec::new();
        };
        let draft = composer.draft();
        if !draft.is_sendable() {
            return self.say(if draft.has_recipients() {
                postio_ui::sending::ALREADY_QUEUED
            } else {
                postio_ui::sending::NO_RECIPIENTS
            });
        }
        let concerns = postio_ui::sending::send_concerns(&draft);
        if !concerns.is_empty() && self.asked_at != Some(composer.edits()) {
            self.asked_at = Some(composer.edits());
            let key = self
                .keys
                .key_for(KeyContext::Composer, "send")
                .unwrap_or_else(|| "send".to_owned());
            let question = postio_ui::sending::join_with_and(&concerns);
            return self.say(&format!(
                "Send it anyway? {question}. {key} again sends it."
            ));
        }
        let generation = composer.generation();
        self.composer = None;
        self.writing = compose::Writing::default();
        self.asked_at = None;
        self.focus = Focus::List;
        let mut effects = vec![
            Effect::QueueSend {
                generation,
                draft: Box::new(draft),
                at,
            },
            Effect::Redraw,
        ];
        effects.extend(self.tell(postio_focus::Input::SurfaceClosed(
            postio_focus::SurfaceKind::Composer,
        )));
        effects
    }

    pub(super) fn composer_command(&mut self, id: &str) -> Vec<Effect> {
        match id {
            "send" => self.send_draft(None),
            "toggle_preview" => {
                self.previewing = !self.previewing;
                vec![Effect::Redraw]
            }
            "edit_externally" => match &self.composer {
                Some(composer) => vec![Effect::EditExternally {
                    generation: composer.generation(),
                    markdown: composer.markdown(),
                }],
                None => Vec::new(),
            },
            // A terminal's own paste carries text only, so this is the one place the clipboard is
            // read.
            "insert_image" => vec![Effect::ReadClipboardImage {
                generation: self.compositions,
            }],
            "attach_file" => {
                self.path_prompt = Some(tui_input::Input::default());
                vec![Effect::Redraw]
            }
            "schedule_send" => {
                self.scheduling = Some(
                    postio_ui::schedule::schedule_presets(jiff::ZonedDateTime::now())
                        .map(|(label, at)| (label, at.clone())),
                );
                vec![Effect::Redraw]
            }
            // The draft is not lost by leaving: it is autosaved into Drafts. A draft that has the
            // whole screen gives it back first.
            "back" if self.detached => {
                self.detached = false;
                vec![Effect::Redraw]
            }
            "remind_if_no_reply" => {
                let subject = self
                    .composer
                    .as_ref()
                    .map(|composer| composer.draft().subject)
                    .unwrap_or_default();
                self.open_remind_picker_for_draft(&subject)
            }
            "back" | "discard_draft" => {
                self.tell(postio_focus::Input::Command(postio_core::CommandId::Back))
            }
            "forward_what_1" | "forward_what_2" | "forward_what_3" | "show_newer"
            | "expand_quoted" | "reply_to_latest" | "suggest_subject" | "suggest_reply"
            | "rewrite_shorter" | "rewrite_friendlier" | "rewrite_formal" | "fix_grammar"
            | "use_suggestion" | "dismiss_suggestion" => match id.parse() {
                Ok(command) => self.tell(postio_focus::Input::Command(command)),
                Err(_) => Vec::new(),
            },
            "pop_out" => {
                self.detached = !self.detached;
                vec![Effect::Redraw]
            }
            "save_draft" => self
                .composer
                .as_ref()
                .map(|composer| {
                    vec![Effect::SaveDraft {
                        generation: composer.generation(),
                        composition: None,
                        draft: Box::new(composer.draft()),
                    }]
                })
                .unwrap_or_default(),
            id if crate::composer::Format::for_command(id).is_some() => {
                let Some(format) = crate::composer::Format::for_command(id) else {
                    return Vec::new();
                };
                let Some(composer) = self.composer.as_mut() else {
                    return Vec::new();
                };
                if !composer.format(format) {
                    return self.say("Formatting is for the message's body");
                }
                self.edited()
            }
            "attach_remote_image" => {
                let Some(composer) = self.composer.as_mut() else {
                    return Vec::new();
                };
                match composer.start_remote() {
                    Some(href) => vec![
                        Effect::AttachRemoteImage {
                            generation: composer.generation(),
                            draft: composer.draft().id,
                            href: href.as_str().to_owned(),
                        },
                        Effect::Redraw,
                    ],
                    None => self.say(postio_ui::compose::NO_REMOTE_IMAGE),
                }
            }
            "copy_fields" => {
                if let Some(composer) = self.composer.as_mut() {
                    composer.toggle_copy_fields();
                }
                vec![Effect::Redraw]
            }
            _ => self.command(id),
        }
    }
}

use super::{Aimed, Session};

#[derive(Clone, Default)]
pub(super) struct FinderSources {
    contacts: Vec<postio_model::Contact>,
    labels: Vec<postio_model::Label>,
}

/// How long the box keeps `FinderSources` before reading them again: correspondents arrive on a
/// first sync, so a box
/// that read them once would offer none all session.
const FINDER_SOURCES_FOR: std::time::Duration = std::time::Duration::from_secs(60);

#[uniffi::export]
impl Session {
    /// What one key press means here: the frontend owns no keymap (ADR 0019 Q4). Only `Unhandled`
    /// may reach the toolkit.
    #[uniffi::method(name = "key")]
    pub fn key_ffi(
        &self,
        character: Option<String>,
        name: Option<String>,
        modifiers: crate::ModifiersFfi,
        context: crate::UiContext,
        in_text_entry: bool,
    ) -> crate::KeyOutcomeFfi {
        self.key(
            character.as_deref(),
            name.as_deref(),
            modifiers,
            context,
            in_text_entry,
        )
    }

    /// Run a command, aimed the way this view says. `id` is the registry's name for the verb;
    /// nothing comes back, and
    /// what happened arrives on `nextEvent`.
    #[uniffi::method(name = "invoke")]
    pub fn invoke_ffi(&self, id: String) {
        self.invoke(&id);
    }

    #[uniffi::method(name = "isAvailable")]
    pub fn is_available_ffi(&self, id: String, context: crate::UiContext) -> bool {
        self.is_available(&id, context)
    }

    /// Every command reachable here, with the binding in force: the palette's list, unfiltered.
    #[uniffi::method(name = "cheatSheet")]
    pub fn cheat_sheet_ffi(&self, context: crate::UiContext) -> Vec<crate::PaletteEntryFfi> {
        self.cheat_sheet(context)
    }

    /// The cursor rested on `message` long enough to count as read.
    /// See [`Session::mark_read_on_dwell`].
    #[uniffi::method(name = "markReadOnDwell")]
    pub fn mark_read_on_dwell_ffi(&self, message: i64) {
        self.mark_read_on_dwell(message);
    }

    /// Report which accounts the aggregate view can currently vouch for; call it whenever a
    /// connection changes. Read when
    /// the selection is made, not when a verb runs (#811).
    #[uniffi::method(name = "setReachableAccounts")]
    pub fn set_reachable_accounts_ffi(&self, accounts: Vec<i64>) {
        self.set_reachable_accounts(&accounts);
    }

    #[uniffi::method(name = "bindingFor")]
    pub fn binding_for_ffi(&self, command: String) -> Option<String> {
        self.binding_for(command)
    }

    #[uniffi::method(name = "bindingsFor")]
    pub fn bindings_for_ffi(&self, command: String) -> Vec<String> {
        self.bindings_for(command)
    }

    #[uniffi::method(name = "commands")]
    pub fn commands_ffi(&self) -> Vec<crate::CommandSpecFfi> {
        self.commands()
    }
}

impl Session {
    /// Turn a command id into the command it means here, and run it. Aiming is `postio_core::aim`'s
    /// rule; this hands it the
    /// facts (#589, #721). `id` is the registry's string, parsed by `CommandId`'s `FromStr`, not a
    /// mirrored enum that could
    /// drift. Returns nothing: a verb is local-first and events report what happened. An unknown id
    /// is ignored, not a panic.
    pub fn invoke(&self, id: &str) {
        let Ok(id) = id.parse::<postio_core::CommandId>() else {
            tracing::debug!(id, "not a command this build knows; ignored");
            return;
        };
        // The list's own commands are Focus's controller's, as on Linux: it moves the cursor, keeps
        // the selection and aims the verbs.
        if self.focus_list.command(id) {
            return;
        }
        let Some(outbox) = self.outbox() else {
            return;
        };

        let (command, aimed) = self.with_aim(|aim| {
            let command = postio_core::aim::command_for(id, aim);
            // What a verb left aimed at the selection resolves against on the host: this view's
            // selection, cursor and scope as now.
            let aimed = postio_core::state::SharedState::default();
            let (quiet, _) = postio_core::bridge::event_channel();
            postio_core::aim::mirror(&aimed, &quiet, aim);
            (command, aimed)
        });

        if !postio_core::aim::is_wired(&self.wired, &command) {
            tracing::debug!(?id, "not a verb the host answers; ignored");
            return;
        }
        if outbox.try_send((command, aimed)).is_err() {
            // Only during teardown: the host has stopped taking commands and
            // there is nothing left to run the verb on.
            tracing::debug!("the runtime has stopped and did not run that");
        }
    }

    pub(super) fn outbox(&self) -> Option<async_channel::Sender<Aimed>> {
        self.link
            .lock()
            .expect("link lock")
            .as_ref()
            .map(|link| link.outbox.clone())
    }

    /// Resolve one key press against the bindings in force (`postio_ui::keymap`, ADR 0019 Q4).
    /// `in_text_entry` is the
    /// caller's to answer: a search field that archives on `a` reads as a broken app. Does not run
    /// the command: the caller
    /// needs the answer first, since `Unhandled` must propagate to the toolkit.
    pub fn key(
        &self,
        character: Option<&str>,
        name: Option<&str>,
        modifiers: crate::ModifiersFfi,
        context: crate::UiContext,
        in_text_entry: bool,
    ) -> crate::KeyOutcomeFfi {
        // A `String` crosses because a `char` has no uniffi type; take the whole scalar or nothing.
        let character = match character.map(|text| {
            let mut characters = text.chars();
            (characters.next(), characters.next())
        }) {
            Some((Some(one), None)) => Some(one),
            // A grapheme cluster or empty string names no binding; pretending otherwise would bind
            // the first half.
            Some(_) => return crate::KeyOutcomeFfi::Unhandled,
            None => None,
        };

        let Some(chord) =
            postio_ui::keymap::Chord::from_platform_key(character, name, modifiers.into())
        else {
            // A dead key mid-composition, or a key this build has no name
            // for. It has to propagate: a monitor that swallowed a
            // composition would break every non-Latin keyboard.
            return crate::KeyOutcomeFfi::Unhandled;
        };

        // The controller's, while a surface it knows of is over the list:
        // the open message's keys are its, whatever the caller saw.
        let key_context = self.focus_list.key_context().unwrap_or_else(|| {
            postio_ui::keymap::KeyContext::from(postio_core::Context::from(context))
        });
        if key_context == postio_ui::keymap::KeyContext::Composer
            && self.focus_list.suggestion_shown()
            && "Tab"
                .parse()
                .is_ok_and(|tab: postio_ui::keymap::Chord| tab == chord)
        {
            return crate::KeyOutcomeFfi::Command {
                id: postio_core::CommandId::UseSuggestion.as_str().to_owned(),
            };
        }
        // In a picker, a digit or a space typed into an empty filter is the
        // picker's (`1` chooses, Space toggles): there is nothing to type
        // into yet. Typed after a letter, it is typing, as everywhere.
        let in_text_entry = if key_context == postio_ui::keymap::KeyContext::Picker {
            let bare = !(modifiers.control || modifiers.option || modifiers.command);
            let digit_or_space = character.is_some_and(|c| c.is_ascii_digit() || c == ' ');
            postio_ui::pickers::is_typing(
                in_text_entry,
                self.focus_list.in_empty_filter(),
                bare,
                digit_or_space,
            )
        } else {
            in_text_entry
        };
        // Focus's controller holds the live keymap, including a half-typed sequence (state, so not
        // in Swift: ADR 0019 Q4),
        // rebuilt when the file changes (`follow_config`).
        let outcome = self.focus_list.press(
            &chord,
            key_context,
            in_text_entry,
            std::time::Instant::now(),
        );

        // The silent path: a key that does nothing needs a log line naming chord, context and flag.
        // No message content.
        if matches!(outcome, postio_ui::keymap::Outcome::Unhandled) {
            tracing::debug!(
                chord = %chord,
                ?context,
                in_text_entry,
                "key resolved to nothing"
            );
        }
        outcome.into()
    }

    /// Whether `id` can run in `context`, given the open view: what a menu asks per item to grey
    /// the ones it cannot run (#1158), by the same rule as the palette.
    pub fn is_available(&self, id: &str, context: crate::UiContext) -> bool {
        let Ok(id) = id.parse::<postio_core::ActionId>() else {
            return false;
        };
        let context = postio_core::Context::from(context);
        // A command this platform withholds here is never available, whatever the view.
        if !postio_core::registry::offered_in(id, context, crate::PLATFORM) {
            return false;
        }
        postio_core::registry::reachable_in(context, self.availability()).any(|spec| spec.id == id)
    }

    /// `store_open` is unconditionally true: a `Session` is constructed over an open store.
    fn availability(&self) -> postio_core::Availability {
        postio_core::Availability {
            frontend: crate::FRONTEND,
            translator: self.can_translate(),
            // Focus's lists span every account, so the view is always the
            // unified one: a command needing a single account is not offered.
            ..postio_core::Availability::open(postio_core::Scope::Unified)
        }
    }

    /// The palette's rows for `query`, best first, filtered to what `context` can run and the open
    /// scope satisfies. The matcher is `postio_ui::palette`'s.
    pub fn palette_entries(
        &self,
        query: &str,
        context: crate::UiContext,
    ) -> Vec<crate::PaletteEntryFfi> {
        let keymap = self.keymap();
        postio_ui::palette::entries(
            &keymap,
            postio_core::Context::from(context),
            self.availability(),
            query,
        )
        .into_iter()
        .map(crate::PaletteEntryFfi::from)
        .collect()
    }

    /// Every command with the binding in force, in cheat-sheet order: the palette's list unfiltered
    /// (#658).
    /// `cheat_sheet_sections` is the grouped form for a `?` overlay.
    pub fn cheat_sheet(&self, context: crate::UiContext) -> Vec<crate::PaletteEntryFfi> {
        self.palette_entries("", context)
    }

    /// Resolved once and kept: resolving the keymap per tooltip cost about 50 ms of main thread per
    /// message move. The
    /// cache is keyed by the registry's size, so a late-registered extension is picked up.
    pub(crate) fn keymap(&self) -> postio_core::Keymap {
        let commands = postio_core::registry::every_action().count();
        let mut cached = self.keymap.lock().expect("keymap lock");
        match &*cached {
            Some((size, keymap)) if *size == commands => keymap.clone(),
            _ => {
                let keymap = postio_core::Keymap::resolve_on(
                    &self.keys.lock().expect("keys lock"),
                    crate::PLATFORM,
                );
                *cached = Some((commands, keymap.clone()));
                keymap
            }
        }
    }

    pub async fn finder_folders(&self, query: String) -> crate::FinderAnswerFfi {
        crate::finder::folders(&self.mailboxes().await, &query)
    }

    pub async fn finder_contacts(&self, query: String) -> crate::FinderAnswerFfi {
        crate::finder::contacts(&self.finder_sources().await.contacts, &query)
    }

    pub async fn finder_labels(&self, query: String) -> crate::FinderAnswerFfi {
        crate::finder::labels(&self.finder_sources().await.labels, &query)
    }

    async fn finder_sources(&self) -> FinderSources {
        if let Some((read, sources)) = &*self.finder_sources.lock().expect("finder lock")
            && read.elapsed() < FINDER_SOURCES_FOR
        {
            return sources.clone();
        }
        let client = self
            .link
            .lock()
            .expect("link lock")
            .as_ref()
            .map(|link| link.client.clone());
        let Some(client) = client else {
            return FinderSources::default();
        };
        let accounts = match self.store_and_blobs() {
            Some((database, _)) => match database.connect().await {
                Ok(connection) => postio_storage::repository::AccountRepository::new(&connection)
                    .list_enabled()
                    .await
                    .unwrap_or_default(),
                Err(_) => Vec::new(),
            },
            None => Vec::new(),
        };
        let mut sources = FinderSources::default();
        for account in accounts {
            match client.correspondents(account.id).await {
                Ok(found) => sources.contacts.extend(found),
                Err(error) => tracing::warn!(%error, "could not read the correspondents"),
            }
            match client.labels(account.id).await {
                Ok(found) => sources.labels.extend(found),
                Err(error) => tracing::warn!(%error, "could not read the labels"),
            }
        }
        *self.finder_sources.lock().expect("finder lock") =
            Some((std::time::Instant::now(), sources.clone()));
        sources
    }

    /// `+`'s Return: put `label` on the selection (the marked messages, or the one under the
    /// cursor), toggled so `u` takes it back.
    pub fn apply_label(&self, label: i64) {
        let Some(outbox) = self.outbox() else {
            return;
        };
        let command = postio_core::Command::AddLabel {
            target: postio_core::MessageTarget::Selection,
            label: Some(postio_model::ids::LabelId::new(label)),
            on: None,
        };
        if !postio_core::aim::is_wired(&self.wired, &command) {
            tracing::debug!("labelling is not a verb the host answers; ignored");
            return;
        }
        if outbox.try_send((command, self.aimed())).is_err() {
            tracing::debug!("the runtime has stopped and did not label that");
        }
    }

    fn aimed(&self) -> postio_core::state::SharedState {
        self.with_aim(|aim| {
            let aimed = postio_core::state::SharedState::default();
            let (quiet, _) = postio_core::bridge::event_channel();
            postio_core::aim::mirror(&aimed, &quiet, aim);
            aimed
        })
    }

    /// Run `f` with what a verb would be aimed at: Focus's list for the rows, the place it shows
    /// for the scope, and the
    /// cursor the frontend last reported. Nothing is marked here: the selection is the
    /// controller's, so a verb acts on the cursor's row.
    fn with_aim<R>(&self, f: impl FnOnce(&postio_core::aim::Aim<'_>) -> R) -> R {
        // Before the rows are held: reading the cursor takes the list's lock
        // too, and a thread that already holds it would wait on itself.
        let cursor = self.focus_list.cursor_message();
        let rows = self.focus_list.rows();
        let selection = postio_core::state::Selection::default();
        let aim = postio_core::aim::Aim {
            // The shared conversion, not a second one: `aim::view_scope` is
            // the one rule for what a whole-view gesture is relative to.
            scope: self.focus_list.scope().and_then(|scope| {
                postio_core::aim::view_scope(scope, &self.reachable.lock().expect("reachable lock"))
            }),
            selection: &selection,
            cursor,
            rows: &*rows,
        };
        f(&aim)
    }

    /// The cursor rested on `message` long enough to count as read. Not `invoke`: `MarkReadOnDwell`
    /// routes to `ToggleRead`'s
    /// handler but is not recorded on the undo stack, or reading a mailbox would bury the archive
    /// the user wants back.
    /// The message is named, since the cursor may have moved on.
    pub fn mark_read_on_dwell(&self, message: i64) {
        let Some(outbox) = self.outbox() else {
            return;
        };
        let command = postio_core::Command::MarkReadOnDwell {
            message: postio_model::ids::MessageId::new(message),
        };
        let aimed = postio_core::state::SharedState::default();
        if outbox.try_send((command, aimed)).is_err() {
            tracing::debug!("the runtime has stopped and did not mark that read");
        }
    }

    /// Say which accounts the aggregate view can currently vouch for, read when a whole-view
    /// selection is made. A frontend
    /// that never calls this gets `Ctrl+A` selecting nothing (#811).
    pub fn set_reachable_accounts(&self, accounts: &[i64]) {
        *self.reachable.lock().expect("reachable lock") = accounts
            .iter()
            .copied()
            .map(postio_model::ids::AccountId::new)
            .collect();
    }

    /// The binding in force for a command, for a native accelerator: the user's override or the
    /// built-in default, resolved
    /// for the running platform (`cmd+k`, not `mod+k`). A menu must ask rather than read
    /// `default_binding`, which is wrong for a rebound command.
    pub fn binding_for(&self, command: String) -> Option<String> {
        // The resolved keymap, not the override table: `KeyBindings` knows only 24 of about eighty
        // commands (#1227), so the menu drew no accelerator for the rest.
        let Ok(action) = command.parse::<postio_core::ActionId>() else {
            return None;
        };
        self.keymap().binding(action).map(str::to_string)
    }

    /// Every binding in force for `command`, the primary first: the canvas' two keyboard layers are
    /// two bindings on one command (`e` and `⌘R`).
    pub fn bindings_for(&self, command: String) -> Vec<String> {
        let Ok(action) = command.parse::<postio_core::ActionId>() else {
            return Vec::new();
        };
        self.keymap()
            .bindings(action)
            .iter()
            .map(|binding| binding.to_string())
            .collect()
    }

    /// Every command the registry knows, in cheat-sheet order: the frontend builds its palette,
    /// cheat sheet, menu bar and key hints from it (PRODUCT.md §8).
    pub fn commands(&self) -> Vec<crate::CommandSpecFfi> {
        crate::registry::commands()
    }
}

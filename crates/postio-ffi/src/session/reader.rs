use std::sync::Arc;

use crate::event::UiEvent;

use super::{Session, blocking};

/// A ceiling against the pathological thread, not a page size: nothing pages through it. 500 is
/// what the GTK frontend uses.
const THREAD_LIMIT: u32 = 500;

/// Its own function because four calls say it; a store that is not open is not a part that could
/// not be fetched.
fn no_store() -> crate::PartsError {
    crate::PartsError::Refused {
        message: "There is no open store to read that message from".to_owned(),
    }
}

fn assembled_document(
    html: String,
    messages: &[postio_ui::reader::thread::ThreadMessage],
    caveats: impl IntoIterator<Item = Option<String>>,
) -> crate::ThreadDocumentFfi {
    crate::ThreadDocumentFfi {
        html,
        messages: messages
            .iter()
            .zip(caveats)
            .map(|(message, caveat)| crate::ThreadAnchorFfi {
                message: message.scope.parse().unwrap_or_default(),
                anchor: postio_ui::reader::thread::message_anchor(&message.scope),
                address: message.address.clone(),
                caveat,
            })
            .collect(),
    }
}

#[uniffi::export]
impl Session {
    /// `thread` as one document, with each message's anchor. Blocks on the store, so off the main
    /// actor.
    #[uniffi::method(name = "threadDocument")]
    pub fn thread_document_ffi(&self, thread: i64, reduced: Vec<i64>) -> crate::ThreadDocumentFfi {
        blocking(self.thread_document(thread, reduced))
    }

    /// A local print page, or `None` when the message is unavailable. Blocks on the store.
    #[uniffi::method(name = "printDocument")]
    pub fn print_document_ffi(&self, message: i64) -> Option<crate::ThreadDocumentFfi> {
        blocking(self.print_document(message))
    }

    /// Read a conversation into the reading pane. Returns at once; `ConversationReady` says when to
    /// draw. The list is untouched (#1003).
    #[uniffi::method(name = "openConversation")]
    pub fn open_conversation_ffi(&self, thread: i64) {
        self.open_conversation(thread);
    }

    /// The conversation the pane is showing, folded — `None` until one has
    /// been asked for.
    #[uniffi::method(name = "conversation")]
    pub fn conversation_ffi(&self) -> Option<crate::ConversationFfi> {
        self.conversation()
    }

    /// Everything the pane asks about one open message in one body load and one render (#1589).
    /// Blocking: off the main actor.
    #[uniffi::method(name = "messageFacts")]
    pub fn message_facts_ffi(&self, message: i64) -> crate::MessageFactsFfi {
        blocking(self.message_facts(message))
    }

    /// What agents have done lately, newest first, with the ids the access
    /// log holds resolved to the rows they name (#1832). Empty when the
    /// session keeps no log (an in-memory store). Blocking: it reads the log
    /// and a few rows; call it off the main actor.
    #[uniffi::method(name = "agentActivity")]
    pub fn agent_activity_ffi(&self) -> crate::AgentActivityFfi {
        blocking(self.agent_activity())
    }

    /// The whole document for a message, ready for a `WKWebView`, plus the notice and caveat the
    /// render paid for (#1589).
    /// Swift builds a hardened configuration and composes no reader HTML.
    #[uniffi::method(name = "readerDocument")]
    pub fn reader_document_ffi(
        &self,
        message: i64,
        remote: crate::RemoteImagesFfi,
        reduced: bool,
    ) -> crate::ReaderDocumentFfi {
        blocking(self.reader_answers(message, remote, reduced))
    }

    /// One inline part of `message`, by its `Content-ID`, for the `postio-cid:` handler. `nil` is a
    /// broken image, never a fetch.
    #[uniffi::method(name = "resolveCid")]
    pub fn resolve_cid_ffi(&self, message: i64, content_id: String) -> Option<crate::InlinePart> {
        blocking(self.resolve_cid(message, content_id))
    }

    /// One part's bytes, fetched first if not on this machine. A deliberate act and the only call
    /// here that may reach the
    /// network: never use it for a preview or a size. `partId` is the MIME path from
    /// `PartFfi.partId`; an error carries the
    /// sentence to show, never an empty success. Never from the main actor: a part nobody has
    /// downloaded is waited on for up to thirty seconds.
    #[uniffi::method(name = "partBytes")]
    pub fn part_bytes_ffi(
        &self,
        message: i64,
        part_id: String,
    ) -> Result<Vec<u8>, crate::PartsError> {
        blocking(self.part_bytes(message, part_id))
    }

    /// What `A` offers for `message`: the links in `document` (as `focusReaderDocument` made it),
    /// then the attachments, or
    /// the shared sentence when there is neither. Reads the stored message; nothing is fetched.
    #[uniffi::method(name = "openChoices")]
    pub fn open_choices(&self, message: i64, document: String) -> crate::OpenChoicesFfi {
        let found = self.store_and_blobs().and_then(|(database, _)| {
            blocking(postio_host::parts::read_message(&database, message.into())).ok()
        });
        let pictures = found.as_ref().map(|found| self.pictures(found));
        let parts = found
            .map(|found| {
                crate::focus_message::chips(
                    found.content_type.as_deref(),
                    &found.body,
                    &found.attachments,
                )
            })
            .unwrap_or_default();
        let links: Vec<crate::OpenLinkFfi> = postio_body::links::links(&document)
            .into_iter()
            .map(|link| crate::OpenLinkFfi {
                words: link.words,
                target: link.target,
            })
            .collect();
        crate::OpenChoicesFfi {
            nothing: (parts.is_empty() && links.is_empty())
                .then(|| postio_ui::focus_target::NOTHING_TO_OPEN.to_owned()),
            links,
            parts,
            save: postio_ui::reader::parts::SAVE.to_owned(),
            save_all: postio_ui::reader::parts::SAVE_ALL.to_owned(),
            whats_in_it: self
                .focus_config()
                .model_for(postio_config::model::ModelFeature::AttachmentSummary)
                .map(|_| postio_ui::reader::parts::WHATS_IN_IT.to_owned()),
            describe: pictures
                .filter(|pictures| !pictures.is_empty())
                .map(|attachments| crate::DescribeOfferFfi {
                    heading: postio_ui::reader::parts::DESCRIBE.to_owned(),
                    attachments,
                }),
        }
    }

    /// The attachments of `message` a model may be asked to describe: its pictures, and none
    /// where no model takes images. Reads the stored message; nothing is fetched.
    #[uniffi::method(name = "describableImages")]
    pub fn describable_images(&self, message: i64) -> Vec<i64> {
        self.store_and_blobs()
            .and_then(|(database, _)| {
                blocking(postio_host::parts::read_message(&database, message.into())).ok()
            })
            .map(|found| self.pictures(&found))
            .unwrap_or_default()
    }

    #[uniffi::method(name = "describingAttachment")]
    pub fn describing_attachment(&self, name: String) -> String {
        postio_ui::reader::parts::describing(&name)
    }

    /// What a model sees in the picture `attachment`, from the bytes already on this machine,
    /// as one statement with no place. Waits on the model, so never from the main actor.
    #[uniffi::method(name = "imageDescription")]
    pub async fn image_description(
        &self,
        attachment: i64,
        name: String,
    ) -> crate::AttachmentSaidFfi {
        let nothing = || crate::AttachmentSaidFfi::Notice {
            words: postio_ui::reader::parts::nothing_to_describe(&name),
        };
        let Some(client) = self.client() else {
            return nothing();
        };
        match client
            .describe_image(postio_model::ids::AttachmentId::new(attachment))
            .await
        {
            Ok(Some(text)) if !text.is_empty() => crate::AttachmentSaidFfi::Said {
                title: postio_ui::reader::parts::about(&name),
                statements: vec![crate::AttachmentStatementFfi {
                    text,
                    place: String::new(),
                }],
            },
            Ok(_) => nothing(),
            Err(error) => crate::AttachmentSaidFfi::Notice {
                words: error.to_string(),
            },
        }
    }

    #[uniffi::method(name = "readingAttachment")]
    pub fn reading_attachment(&self, name: String) -> String {
        postio_ui::reader::parts::reading(&name)
    }

    /// What a model says is in `attachment`, each statement with its place, read from the bytes
    /// already on this machine. Waits on the model, so never from the main actor.
    #[uniffi::method(name = "attachmentSummary")]
    pub async fn attachment_summary(
        &self,
        attachment: i64,
        name: String,
    ) -> crate::AttachmentSaidFfi {
        let nothing = || crate::AttachmentSaidFfi::Notice {
            words: postio_ui::reader::parts::nothing_to_say(&name),
        };
        let Some(client) = self.client() else {
            return nothing();
        };
        match client
            .attachment_summary(postio_model::ids::AttachmentId::new(attachment))
            .await
        {
            Ok(Some(summary)) if !summary.is_empty() => crate::AttachmentSaidFfi::Said {
                title: postio_ui::reader::parts::whats_in(&name),
                statements: summary
                    .statements
                    .into_iter()
                    .map(|statement| crate::AttachmentStatementFfi {
                        text: statement.text,
                        place: statement.place,
                    })
                    .collect(),
            },
            Ok(_) => nothing(),
            Err(error) => crate::AttachmentSaidFfi::Notice {
                words: error.to_string(),
            },
        }
    }

    /// Write one attachment to a private file under its own name, fetching it first if needed, and
    /// answer the path.
    /// Never from the main actor (see `partBytes`). Logs carry ids, never the name.
    #[uniffi::method(name = "openAttachment")]
    pub fn open_attachment_ffi(
        &self,
        message: i64,
        attachment: i64,
    ) -> Result<String, crate::PartsError> {
        blocking(self.open_attachment(message, attachment))
    }

    /// Write one attachment to `to`, the file a person named in a save panel, fetching it first if
    /// needed; answers what to
    /// say. Replaces whatever `to` held. Never from the main actor.
    #[uniffi::method(name = "saveAttachment")]
    pub fn save_attachment_ffi(
        &self,
        message: i64,
        attachment: i64,
        to: String,
    ) -> Result<String, crate::PartsError> {
        blocking(self.save_attachment(message, attachment, to))
    }

    /// Write every part `A` offers into `folder`, each under a unique name
    /// (`postio_ui::reader::parts::save_names`); a part
    /// that cannot be had does not stop the rest, and is counted. Never from the main actor.
    #[uniffi::method(name = "saveAttachments")]
    pub fn save_attachments_ffi(
        &self,
        message: i64,
        folder: String,
    ) -> Result<String, crate::PartsError> {
        blocking(self.save_attachments(message, folder))
    }

    /// The language "Translate" translates into, a BCP 47 tag. Until set it is the process locale,
    /// which under a Mac app bundle is not the person's.
    pub fn set_translation_language(&self, tag: String) {
        self.focus_list.set_translation_language(tag);
    }
}

impl Session {
    pub async fn open_attachment(
        &self,
        message: i64,
        attachment: i64,
    ) -> Result<String, crate::PartsError> {
        use postio_model::ids::AttachmentId;
        let (message, attachment) = (message.into(), AttachmentId::new(attachment));
        let (name, bytes) = self.attachment_bytes(message, attachment).await?;
        let to = tokio::task::spawn_blocking(move || -> Result<std::path::PathBuf, String> {
            let to = postio_host::parts::private_copy_path(
                &std::env::temp_dir(),
                message,
                attachment,
                name.as_deref(),
            )?;
            std::fs::write(&to, bytes).map_err(|error| error.to_string())?;
            Ok(to)
        })
        .await
        .map_err(|error| error.to_string())??;
        tracing::debug!(
            message = message.get(),
            attachment = attachment.get(),
            "an attachment was written to open"
        );
        Ok(to.to_string_lossy().into_owned())
    }

    pub async fn save_attachment(
        &self,
        message: i64,
        attachment: i64,
        to: String,
    ) -> Result<String, crate::PartsError> {
        use postio_model::ids::AttachmentId;
        let (message, attachment) = (message.into(), AttachmentId::new(attachment));
        // The bytes first, so a part that cannot be had leaves no empty file.
        let (_, bytes) = self.attachment_bytes(message, attachment).await?;
        let to = std::path::PathBuf::from(to);
        let dest = to.clone();
        tokio::task::spawn_blocking(move || std::fs::write(&dest, bytes))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        tracing::debug!(
            message = message.get(),
            attachment = attachment.get(),
            "an attachment was saved"
        );
        let name = to
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(postio_ui::reader::parts::saved(&name))
    }

    pub async fn save_attachments(
        &self,
        message: i64,
        folder: String,
    ) -> Result<String, crate::PartsError> {
        let (database, _) = self.store_and_blobs().ok_or_else(no_store)?;
        let message: postio_model::MessageId = message.into();
        let found = postio_host::parts::read_message(&database, message).await?;
        let nodes = crate::focus_message::chip_nodes(
            found.content_type.as_deref(),
            &found.body,
            &found.attachments,
        );
        let names = postio_ui::reader::parts::save_names(&nodes);
        let folder = std::path::PathBuf::from(folder);
        let mut failed = 0;
        for (node, name) in nodes.iter().zip(names) {
            let Some(attachment) = node.attachment else {
                continue;
            };
            let saved = match self.attachment_bytes(message, attachment).await {
                Ok((_, bytes)) => {
                    let dest = folder.join(name);
                    tokio::task::spawn_blocking(move || std::fs::write(dest, bytes))
                        .await
                        .is_ok_and(|result| result.is_ok())
                }
                Err(_) => false,
            };
            if !saved {
                failed += 1;
            }
        }
        tracing::debug!(
            message = message.get(),
            parts = nodes.len(),
            failed,
            "attachments were saved"
        );
        Ok(postio_ui::reader::parts::saved_all(nodes.len(), failed))
    }

    async fn attachment_bytes(
        &self,
        message: postio_model::MessageId,
        attachment: postio_model::ids::AttachmentId,
    ) -> Result<(Option<String>, Vec<u8>), crate::PartsError> {
        let (database, blobs) = self.store_and_blobs().ok_or_else(no_store)?;
        let engine = self.engine_for_message(message).await;
        let found = postio_host::parts::read_message(&database, message).await?;
        let name = found
            .attachments
            .iter()
            .find(|part| part.id == attachment)
            .and_then(|part| part.filename.clone());
        let events = self
            .wiring
            .lock()
            .expect("wiring lock")
            .as_ref()
            .map(|wiring| wiring.events.clone());
        let bytes = postio_host::parts::part_bytes(
            &database,
            &blobs,
            engine,
            events.as_ref(),
            message,
            attachment,
        )
        .await?;
        Ok((name, bytes))
    }

    pub fn open_conversation(&self, thread: i64) {
        let Some((store, runtime)) = self.reader() else {
            return;
        };
        let held = self.conversation.clone();
        let local = self.local.0.clone();
        let in_flight = self.in_flight.clone();

        *in_flight.0.lock().expect("in_flight lock") += 1;
        runtime.spawn(async move {
            let request = postio_runtime::store::PageRequest {
                scope: postio_runtime::store::ListScope::Thread(thread.into()),
                offset: 0,
                limit: THREAD_LIMIT,
            };
            // An unreadable thread folds to an empty conversation: a pane still drawing the
            // previous one under a new selection looks like an answer.
            let asked = std::time::Instant::now();
            let rows = match store.list_page(request).await {
                Ok(page) => crate::list::page_of(page).rows,
                Err(error) => {
                    tracing::debug!(%error, thread, "the conversation could not be read");
                    Vec::new()
                }
            };
            tracing::debug!(
                thread,
                rows = rows.len(),
                elapsed_ms = asked.elapsed().as_millis() as u64,
                "conversation read"
            );
            let folded = crate::conversation::fold(thread, rows, jiff::ZonedDateTime::now());
            *held.lock().expect("conversation lock") = Some(folded);
            let _ = local.try_send(UiEvent::ConversationReady { thread });
            let mut count = in_flight.0.lock().expect("in_flight lock");
            *count -= 1;
            if *count == 0 {
                in_flight.1.notify_all();
            }
        });
    }

    /// `thread` drawn as one document (ADR 0032, #1595), gathered like GTK's pane: messages in the
    /// stacked pane's order, each
    /// body loaded or said to be coming. Every message opens, except one whose body has not arrived
    /// unless it is the newest,
    /// so the "still coming" plate appears once. Reads the store only; a missing body is not
    /// fetched.
    pub async fn thread_document(
        &self,
        thread: i64,
        reduced: Vec<i64>,
    ) -> crate::ThreadDocumentFfi {
        let empty = crate::ThreadDocumentFfi::default();
        let Some((store, _runtime)) = self.reader() else {
            return empty;
        };
        let Some((database, _)) = self.store_and_blobs() else {
            return empty;
        };
        let request = postio_runtime::store::PageRequest {
            scope: postio_runtime::store::ListScope::Thread(thread.into()),
            offset: 0,
            limit: THREAD_LIMIT,
        };
        let Ok(page) = store.list_page(request).await else {
            return empty;
        };
        let now = jiff::ZonedDateTime::now();
        let rows =
            crate::conversation::fold(thread, crate::list::page_of(page).rows, now.clone()).rows;
        if rows.is_empty() {
            return empty;
        }
        let Ok(connection) = database.connect().await else {
            return empty;
        };
        let offline = self.offline.load(std::sync::atomic::Ordering::SeqCst);
        let ids: Vec<(postio_model::ids::MessageId, bool)> = rows
            .iter()
            .map(|row| {
                (
                    postio_model::ids::MessageId::new(row.id),
                    row.send_state.is_some(),
                )
            })
            .collect();
        let postio_session::thread_messages::Gathered { messages, caveats } =
            postio_session::thread_messages::gather(&connection, &ids, offline, now).await;

        let chosen: std::collections::HashMap<String, postio_ui::reader::document::Rendering> =
            reduced
                .iter()
                .map(|id| {
                    (
                        id.to_string(),
                        postio_ui::reader::document::Rendering::Reader,
                    )
                })
                .collect();
        let allow = self.allow_list();
        let html = postio_ui::reader::thread::compose(
            &messages,
            |address| allow.is_allowed(address),
            &chosen,
            &mut self.thread_renders.lock().expect("thread renders lock"),
        );
        assembled_document(html, &messages, caveats)
    }

    pub async fn print_document(&self, message: i64) -> Option<crate::ThreadDocumentFfi> {
        let printed = self.client()?.print_messages(message.into()).await.ok()?;
        if printed.messages.is_empty() {
            return None;
        }
        let allow = self.allow_list();
        let html = postio_ui::reader::print::print_document(
            &printed.subject,
            &printed.messages,
            |address| allow.is_allowed(address),
            &mut self.thread_renders.lock().expect("thread renders lock"),
        );
        Some(assembled_document(
            html,
            &printed.messages,
            std::iter::repeat(None),
        ))
    }

    pub fn conversation(&self) -> Option<crate::ConversationFfi> {
        self.conversation.lock().expect("conversation lock").clone()
    }

    pub async fn agent_activity(&self) -> crate::AgentActivityFfi {
        let log = match postio_session::agent_access::log_path(&self.store_at) {
            Some(path) => tokio::task::spawn_blocking(move || std::fs::read_to_string(path).ok())
                .await
                .ok()
                .flatten()
                .unwrap_or_default(),
            None => String::new(),
        };
        self.agent_activity_from(&log, jiff::Timestamp::now()).await
    }

    /// The activity `log` records as of `now`. A row that has since been
    /// deleted is left unnamed rather than failing the page.
    pub async fn agent_activity_from(
        &self,
        log: &str,
        now: jiff::Timestamp,
    ) -> crate::AgentActivityFfi {
        let database = self.store_and_blobs().map(|(database, _)| database);
        let shown = postio_session::agent_access::activity(database.as_ref(), log, now).await;
        crate::agent_access::from_activity(shown)
    }

    /// The row's own facts about one open message: the unsubscribe offer and the recipients. No
    /// body load; the notice and
    /// caveat ride the document render (#1589).
    pub async fn message_facts(&self, message: i64) -> crate::MessageFactsFfi {
        let nothing = crate::MessageFactsFfi {
            offer: None,
            recipients: None,
        };
        let Some((database, _)) = self.store_and_blobs() else {
            return nothing;
        };
        let Ok(connection) = database.connect().await else {
            return nothing;
        };
        let repository = postio_storage::repository::MessageRepository::new(&connection);
        let id = postio_model::ids::MessageId::new(message);
        let Ok(Some(row)) = repository.get(id).await else {
            return nothing;
        };

        let lines = postio_ui::reader::header::MessageHeader::of(
            &row.from,
            &row.to,
            &row.cc,
            row.subject.as_deref(),
            row.date.unwrap_or(row.received_at),
            jiff::ZonedDateTime::now(),
        );
        let recipients = Some(crate::RecipientsFfi {
            to: lines.to_line(),
            cc_label: lines.cc_toggle_label(),
            cc: lines.cc,
        });

        // The send state is the offer's gate (#1525): a failed read means "do not offer", else the
        // domain fallback would
        // offer to unsubscribe the user from their own account.
        let offer = match repository.send_state(id).await {
            Ok(send_state) => {
                postio_ui::unsubscribe::offer(send_state, row.list_id.as_deref(), &row.from).map(
                    |offer| crate::UnsubscribeOfferFfi {
                        list_identifier: offer.list_identifier,
                        summary: offer.summary,
                        action: postio_ui::unsubscribe::ACTION.to_owned(),
                    },
                )
            }
            Err(error) => {
                tracing::warn!(message, %error, "cannot read a message's send state");
                None
            }
        };

        crate::MessageFactsFfi { offer, recipients }
    }

    /// Whether "Translate" is offered at all: the app provided a translator.
    pub fn can_translate(&self) -> bool {
        self.can_translate
    }

    /// `message`'s words in `target` (a BCP 47 tag), never written back. The translator blocks, so
    /// it runs off the runtime's threads.
    pub async fn translate_message(&self, message: i64, target: String) -> crate::TranslationFfi {
        let Some(client) = self.client() else {
            return crate::TranslationFfi::Unavailable;
        };
        match client
            .translate_message(postio_model::ids::MessageId::new(message), target)
            .await
        {
            Ok(Some(shown)) => shown.into(),
            Ok(None) | Err(_) => crate::TranslationFfi::Unavailable,
        }
    }

    /// What the reader is holding back for `message`. Rendered with images blocked whatever the
    /// sender's standing: an
    /// allowed render would answer "nothing" and take away the notice where a grant is revoked.
    pub async fn reader_notice(&self, message: i64) -> Option<crate::ReaderNoticeFfi> {
        self.reader_answers(message, crate::RemoteImagesFfi::Blocked, false)
            .await
            .notice
    }

    /// What the reader says above a body that did not fully decode, or `None`. A read of its own:
    /// native chrome above the web view (#901, #1585).
    pub async fn decode_caveat(&self, message: i64) -> Option<String> {
        self.reader_answers(message, crate::RemoteImagesFfi::Blocked, false)
            .await
            .caveat
    }

    pub(super) fn reader(
        &self,
    ) -> Option<(
        Arc<dyn postio_runtime::store::MailStore>,
        tokio::runtime::Handle,
    )> {
        let guard = self.wiring.lock().expect("wiring lock");
        let wiring = guard.as_ref()?;
        Some((wiring.store.clone(), wiring.runtime.clone()))
    }

    /// The whole document for a message, ready for a web view: policy, fonts, tokens, sanitized
    /// body and scroll markers all
    /// come from `postio_ui`, so the two readers cannot disagree (ADR 0019 Q6). The frontend
    /// registers two handlers answering
    /// from compiled-in bytes: `postio-cid:` for inline parts and `postio-font:` for the vendored
    /// faces (ADR 0023), or fonts fall back silently.
    pub async fn reader_answers(
        &self,
        message: i64,
        remote: crate::RemoteImagesFfi,
        reduced: bool,
    ) -> crate::ReaderDocumentFfi {
        let plate = |html: String| crate::ReaderDocumentFfi {
            html,
            notice: None,
            caveat: None,
        };
        use postio_ui::reader::document::{
            Rendering, Sheet, absent_html, body_html, document_for, sheet_for, suits_reader_view,
            wrap_document,
        };

        let remote = postio_body::RemoteImages::from(remote);
        // The blob store is not consulted for the body: it is a compressed column on the row (ADR
        // 0020); inline parts still come from it.
        let Some((database, _blobs)) = self.store_and_blobs() else {
            return plate(wrap_document(
                &absent_html(postio_ui::reader::document::Absent::Missing),
                postio_body::RemoteImages::Blocked,
                Sheet::Theme,
            ));
        };
        let Ok(connection) = database.connect().await else {
            return plate(wrap_document(
                &absent_html(postio_ui::reader::document::Absent::Missing),
                postio_body::RemoteImages::Blocked,
                Sheet::Theme,
            ));
        };
        let offline = self.offline.load(std::sync::atomic::Ordering::SeqCst);
        let (body, row) =
            postio_session::reading::load_with_row(&connection, message.into(), offline).await;
        match body {
            // `encoding_problems` is unused here on purpose: the caveat is native chrome above the
            // document and crosses as `decode_caveat`.
            postio_session::reading::Body::Ready {
                body,
                encoding_problems,
                ..
            } => {
                // Every message opens as its sender built it; reader view is the reader's own
                // choice for this message and
                // view (`toggle_reader_view`), never the default.
                let bulk = suits_reader_view(&body);
                let rendering = if reduced {
                    Rendering::Reader
                } else {
                    Rendering::Original
                };
                let drawn = body_html(&body, remote, rendering);
                // `sheet_for` (shared with GTK) picks the sender's own sheet for an original reader
                // view would have reduced; the
                // app's palette is never injected into a sender's markup. The notice comes only
                // from a blocked render, with counts
                // from the sanitize pass, so Reader and Original agree (#1589).
                let notice = self.held_back_notice(
                    drawn.held_back,
                    remote,
                    row.as_ref().and_then(|row| row.from.first()),
                );
                crate::ReaderDocumentFfi {
                    html: document_for(
                        &drawn.html,
                        &drawn.styles,
                        remote,
                        sheet_for(drawn.rendering, bulk),
                    ),
                    notice,
                    caveat: postio_ui::reader::document::decode_caveat(encoding_problems)
                        .map(str::to_owned),
                }
            }
            // A state plate is Postio's own words: served with remote images blocked whatever was
            // asked, since nothing in it is a sender's.
            postio_session::reading::Body::Absent(state) => plate(wrap_document(
                &absent_html(state),
                postio_body::RemoteImages::Blocked,
                Sheet::Theme,
            )),
        }
    }

    /// What a blocked render held back, as the notice says it, with the sender the grant would
    /// name: `None` for an allowed render or one that held nothing.
    pub(crate) fn held_back_notice(
        &self,
        held_back: postio_ui::reader::document::HeldBack,
        remote: postio_body::RemoteImages,
        from: Option<&postio_model::EmailAddress>,
    ) -> Option<crate::ReaderNoticeFfi> {
        if remote == postio_body::RemoteImages::Blocked {
            let summary = held_back.summary();
            if summary.is_empty() {
                None
            } else {
                let sender = from
                    .map(|address| address.address.to_lowercase())
                    .unwrap_or_default();
                let domain = sender
                    .rsplit_once('@')
                    .map(|(_, domain)| domain.to_owned())
                    .unwrap_or_default();
                Some(crate::ReaderNoticeFfi {
                    summary: format!("{summary} blocked"),
                    allowed: self.allow_list().is_allowed(&sender),
                    sender,
                    domain,
                    remote_images: held_back.remote_images,
                    trackers: held_back.trackers,
                })
            }
        } else {
            None
        }
    }

    pub async fn reader_document(
        &self,
        message: i64,
        remote: crate::RemoteImagesFfi,
        reduced: bool,
    ) -> String {
        self.reader_answers(message, remote, reduced).await.html
    }

    /// Who `message` was addressed to, already rendered; `None` for a message the store does not
    /// hold. Answered from the
    /// envelope, so a message awaiting its body still says who it went to.
    pub async fn recipients(&self, message: i64) -> Option<crate::RecipientsFfi> {
        self.message_facts(message).await.recipients
    }

    /// The verbs the reading pane offers, in canvas order. No key travels with them: the chord is
    /// `Session::binding_for`'s.
    pub fn reader_actions(&self) -> Vec<crate::ReaderActionFfi> {
        postio_ui::reader::header::ReaderAction::ALL
            .iter()
            .map(|action| crate::ReaderActionFfi {
                command: action.command().as_str().to_string(),
                title: action.title().to_string(),
                primary: action.primary(),
            })
            .collect()
    }

    /// The header bar of a conversation of `messages`: the same four verbs as `reader_actions`,
    /// each with what it acts on
    /// in words. The frontend passes the latest message or none, per `ReaderAction::scope`.
    pub fn conversation_actions(&self, messages: u32) -> Vec<crate::ConversationActionFfi> {
        use postio_ui::reader::header::{ActionScope, ReaderAction};
        ReaderAction::ALL
            .iter()
            .map(|action| crate::ConversationActionFfi {
                command: action.command().as_str().to_string(),
                title: action.title().to_string(),
                primary: action.primary(),
                description: action.describe(messages as usize),
                whole_conversation: matches!(action.scope(), ActionScope::WholeConversation),
            })
            .collect()
    }

    /// One inline part of `message`, by its `Content-ID`. Synchronous and local: a URL scheme
    /// handler runs on the main
    /// thread. Scoped to a message since a `Content-ID` means something only inside the message
    /// that declared it. `None`
    /// when the bytes are not here: fetching would be the tracking pixel through the back door.
    pub async fn resolve_cid(&self, message: i64, content_id: String) -> Option<crate::InlinePart> {
        let (database, blobs) = self.store_and_blobs()?;
        postio_session::reading::resolve_cid(&database, &blobs, message.into(), &content_id)
            .await
            .map(|(bytes, mime_type)| crate::InlinePart { bytes, mime_type })
    }

    pub async fn part_bytes(
        &self,
        message: i64,
        part_id: String,
    ) -> Result<Vec<u8>, crate::PartsError> {
        let (database, blobs) = self.store_and_blobs().ok_or_else(no_store)?;
        let message = message.into();
        let engine = self.engine_for_message(message).await;
        // The hub, so a refusal is heard rather than waited out (#1996).
        let events = self
            .wiring
            .lock()
            .expect("wiring lock")
            .as_ref()
            .map(|wiring| wiring.events.clone());
        Ok(postio_session::reading::part_bytes_at(
            &database,
            &blobs,
            engine,
            events.as_ref(),
            message,
            &part_id,
        )
        .await?)
    }

    /// The engine of the account `message` belongs to, once started; `None` is an ordinary state
    /// and turns "fetch this
    /// part" into a sentence. Never another account's engine.
    async fn engine_for_message(
        &self,
        message: postio_model::MessageId,
    ) -> Option<postio_runtime::Engine> {
        let (database, _) = self.store_and_blobs()?;
        let account = postio_host::parts::account_of(&database, message).await?;
        self.wiring
            .lock()
            .expect("wiring lock")
            .as_ref()
            .and_then(|wiring| wiring.engine.get(account))
    }
}

use super::{Session, blocking};

#[uniffi::export]
impl Session {
    #[uniffi::method(name = "newDraft")]
    pub fn new_draft_ffi(&self) -> Option<crate::DraftFfi> {
        blocking(self.new_draft())
    }

    /// A draft prefilled from a `mailto:` link; the recipients arrive already parsed (RFC 6068 is
    /// the platform's URL machinery).
    #[uniffi::method(name = "mailtoDraft")]
    pub fn mailto_draft_ffi(
        &self,
        to: Vec<String>,
        cc: Vec<String>,
        bcc: Vec<String>,
        subject: Option<String>,
        body: Option<String>,
    ) -> Option<crate::DraftFfi> {
        blocking(self.mailto_draft(to, cc, bcc, subject, body))
    }

    pub fn focus_open_draft(&self, draft: crate::DraftFfi) {
        // A mail link can arrive between a keystroke and autosave. Both events must use
        // the same queue so the old composer is still there when its save arrives.
        self.focus_surface_opened(crate::SurfaceKindFfi::Composer);
        let _ = self
            .local
            .0
            .try_send(crate::UiEvent::FocusOpenDraft { draft });
    }

    #[uniffi::method(name = "replyDraft")]
    pub fn reply_draft_ffi(&self, message: i64, all: bool) -> Option<crate::DraftFfi> {
        blocking(self.reply_draft(message, all))
    }

    #[uniffi::method(name = "forwardDraft")]
    pub fn forward_draft_ffi(&self, message: i64) -> Option<crate::DraftFfi> {
        blocking(self.forward_draft(message))
    }

    /// Attach `path` to the draft and answer it with the file on it. `mime_type` comes from the
    /// frontend, since sniffing is a platform service.
    #[uniffi::method(name = "attachToDraft")]
    pub fn attach_to_draft_ffi(
        &self,
        draft: crate::DraftFfi,
        path: String,
        mime_type: String,
    ) -> Result<crate::DraftFfi, crate::ComposeError> {
        blocking(self.attach_to_draft(draft, path, mime_type))
    }

    /// Put a picture into the draft's body and answer the draft with it and the script that draws
    /// it at the caret (#1571).
    /// Bytes, not a path, since a picture arrives from a paste; it must be an image.
    #[uniffi::method(name = "insertInlineImage")]
    pub fn insert_inline_image_ffi(
        &self,
        draft: crate::DraftFfi,
        bytes: Vec<u8>,
        mime_type: String,
    ) -> Result<crate::InlineImageFfi, crate::ComposeError> {
        blocking(self.insert_inline_image(draft, bytes, mime_type))
    }

    /// Fetch only the selected picture. The draft may be edited or discarded during the request.
    #[uniffi::method(name = "downloadRemoteImage")]
    pub fn download_remote_image_ffi(
        &self,
        draft: i64,
        href: String,
        key: String,
    ) -> Result<std::sync::Arc<crate::DownloadedImage>, crate::ComposeError> {
        blocking(self.download_remote_image(draft, href, key))
    }

    pub fn attach_downloaded_image(
        &self,
        draft: crate::DraftFfi,
        image: std::sync::Arc<crate::DownloadedImage>,
    ) -> Result<crate::InlineImageFfi, crate::ComposeError> {
        let client = self.client().ok_or_else(|| crate::ComposeError::Refused {
            message: "There is no store to put a picture in.".to_owned(),
        })?;
        blocking(self.save_inline(client, draft, image.part.clone(), Some(&image.href)))
    }

    /// One picture in this draft, by its `Content-ID`. A missing part never triggers a fetch.
    #[uniffi::method(name = "resolveDraftCid")]
    pub fn resolve_draft_cid_ffi(
        &self,
        draft: i64,
        content_id: String,
    ) -> Option<crate::InlinePart> {
        blocking(self.resolve_draft_cid(draft, content_id))
    }

    /// Write the draft where another editor can open it, and answer where: a private directory,
    /// mode 0600, since a draft is unsent mail.
    #[uniffi::method(name = "beginHandoff")]
    pub fn begin_handoff_ffi(&self, draft: crate::DraftFfi) -> Result<String, crate::ComposeError> {
        blocking(self.begin_handoff(draft))
    }

    #[uniffi::method(name = "endHandoff")]
    pub fn end_handoff_ffi(
        &self,
        draft: crate::DraftFfi,
        path: String,
    ) -> Result<crate::DraftFfi, crate::ComposeError> {
        blocking(self.end_handoff(draft, path))
    }

    #[uniffi::method(name = "detachFromDraft")]
    pub fn detach_from_draft_ffi(
        &self,
        draft: crate::DraftFfi,
        attachment: i64,
    ) -> Result<crate::DraftFfi, crate::ComposeError> {
        blocking(self.detach_from_draft(draft, attachment))
    }

    /// The draft `id` as the store has it; `nil` when there is no such draft.
    #[uniffi::method(name = "draft")]
    pub fn draft_ffi(&self, id: i64) -> Option<crate::DraftFfi> {
        blocking(self.draft(id))
    }

    /// The draft behind message `message`, for a `Continue editing` link (#1212).
    #[uniffi::method(name = "draftForMessage")]
    pub fn draft_for_message_ffi(&self, message: i64) -> Option<crate::DraftFfi> {
        blocking(self.draft_for_message(message))
    }

    #[uniffi::method(name = "narrowPaste")]
    pub fn narrow_paste_ffi(&self, html: String) -> crate::PastedFfi {
        self.narrow_paste(html)
    }

    #[uniffi::method(name = "plainTextOf")]
    pub fn plain_text_of_ffi(&self, html: String) -> String {
        self.plain_text_of(&html)
    }

    #[uniffi::method(name = "richHtmlOf")]
    pub fn rich_html_of_ffi(&self, text: String) -> String {
        self.rich_html_of(&text)
    }

    /// Throw a draft away: the row and the server copy.
    #[uniffi::method(name = "discardDraft")]
    pub fn discard_draft_ffi(&self, draft: i64) -> Option<String> {
        blocking(self.discard_draft(draft))
    }

    #[uniffi::method(name = "saveDraft")]
    pub fn save_draft_ffi(&self, draft: crate::DraftFfi) -> Option<crate::DraftFfi> {
        blocking(self.save_draft(draft))
    }

    /// Queue the draft for sending; `None` when it went, a sentence when it
    /// could not.
    #[uniffi::method(name = "sendDraft")]
    pub fn send_draft_ffi(&self, draft: crate::DraftFfi) -> Option<String> {
        blocking(self.send_draft(draft))
    }

    #[uniffi::method(name = "sendDraftLater")]
    pub fn send_draft_later_ffi(&self, draft: crate::DraftFfi, when: i64) -> Option<String> {
        blocking(self.send_draft_later(draft, when))
    }
}

/// Fresh per write so `DraftWriter` never aliases two unsaved drafts to one row.
fn next_draft_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Session {
    pub async fn new_draft(&self) -> Option<crate::DraftFfi> {
        let client = self.client()?;
        let account = self.writing_account(&client).await?;
        let draft = postio_model::Draft::new(account.id);
        Some(
            self.named_labels(
                &client,
                crate::compose::to_ffi(&draft, account.address.to_string(), self.drafts_path()),
            )
            .await,
        )
    }

    /// The body is honoured: it goes into an unsent composer the user is looking at, and RFC 6068
    /// designs for it. Nothing
    /// is sent or fetched, and no header a link cannot legitimately set is set.
    pub async fn mailto_draft(
        &self,
        to: Vec<String>,
        cc: Vec<String>,
        bcc: Vec<String>,
        subject: Option<String>,
        body: Option<String>,
    ) -> Option<crate::DraftFfi> {
        let mut draft = self.new_draft().await?;
        let join = |addresses: Vec<String>| addresses.join(", ");
        draft.to = join(to);
        draft.cc = join(cc);
        draft.bcc = join(bcc);
        if let Some(subject) = subject {
            draft.subject = subject;
        }
        if let Some(body) = body {
            draft.body = body;
        }
        Some(draft)
    }

    pub async fn reply_draft(&self, message: i64, all: bool) -> Option<crate::DraftFfi> {
        self.answer(message, |source, account| {
            let quote = postio_model::reply::plain_quote(source);
            if all {
                postio_model::reply::reply_all(source, account, quote)
            } else {
                postio_model::reply::reply(source, account, quote)
            }
        })
        .await
    }

    pub async fn forward_draft(&self, message: i64) -> Option<crate::DraftFfi> {
        self.answer(message, |source, account| {
            let body = postio_model::reply::plain_forward(source);
            postio_model::reply::forward(source, account, body)
        })
        .await
    }

    async fn answer(
        &self,
        message: i64,
        build: impl FnOnce(&postio_model::Message, &postio_model::Account) -> postio_model::Draft,
    ) -> Option<crate::DraftFfi> {
        let client = self.client()?;
        let (mut source, account) = client
            .reply_source(postio_model::ids::MessageId::new(message))
            .await
            .ok()??;
        // An HTML-only message has no `text`, so `plain_quote` would give the attribution line with
        // nothing under it; render
        // it here, since `postio-model` cannot depend on `postio-body`.
        if source.body.text.as_deref().is_none_or(str::is_empty)
            && let Some(html) = source.body.html.as_deref()
            && !html.is_empty()
        {
            let rendered = postio_body::render(&postio_body::parse(html)).0;
            if !rendered.trim().is_empty() {
                source.body.text = Some(rendered);
            }
        }
        let mut draft = build(&source, &account);
        // A reply starts with its conversation's labels, as GTK's composer does; a forward starts a
        // conversation of its own.
        if matches!(
            draft.kind,
            postio_model::DraftKind::Reply | postio_model::DraftKind::ReplyAll
        ) && let Some(thread) = source.thread_id
        {
            draft.labels = client
                .thread_labels(vec![thread])
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|(_, label)| label.id)
                .collect();
        }
        Some(
            self.named_labels(
                &client,
                crate::compose::to_ffi(&draft, account.address.to_string(), self.drafts_path()),
            )
            .await,
        )
    }

    /// The draft `id` as the store has it, or `None`: what a composer reopens with, and what a test
    /// must read to prove marks survived a save.
    pub async fn draft(&self, id: i64) -> Option<crate::DraftFfi> {
        let client = self.client()?;
        let draft = client
            .draft_by_id(postio_model::ids::DraftId::new(id))
            .await
            .ok()??;
        let from = self
            .writing_account(&client)
            .await
            .map(|account| account.address.to_string())
            .unwrap_or_default();
        Some(
            self.named_labels(
                &client,
                crate::compose::to_ffi(&draft, from, self.drafts_path()),
            )
            .await,
        )
    }

    /// The draft whose message row is `message`, or `None` when it is not a draft this machine
    /// holds, including another client's (#175).
    pub async fn draft_for_message(&self, message: i64) -> Option<crate::DraftFfi> {
        let client = self.client()?;
        let draft = client
            .draft_behind(postio_model::ids::MessageId::new(message))
            .await
            .ok()??;
        let from = self
            .writing_account(&client)
            .await
            .map(|account| account.address.to_string())
            .unwrap_or_default();
        Some(
            self.named_labels(
                &client,
                crate::compose::to_ffi(&draft, from, self.drafts_path()),
            )
            .await,
        )
    }

    /// Narrow pasted markup to what a message may carry, and say what that cost. Called on paste so
    /// markup the store cannot
    /// hold is not silently narrowed at save time. Pure: no store, network or state.
    pub fn narrow_paste(&self, html: String) -> crate::PastedFfi {
        let narrowed = postio_body::narrow(&html);
        let (text, html) = postio_body::render(&narrowed.document);
        crate::PastedFfi {
            html,
            text,
            dropped: narrowed.lost.summary(),
        }
    }

    /// What a rich body reads as in plain text, for the Rich/Plain switch when it flips to Plain:
    /// the inactive field is
    /// stale then (#1293). Flowed, so a paragraph rewraps in a narrow window.
    pub fn plain_text_of(&self, html: &str) -> String {
        postio_body::render(&postio_body::parse(html)).0
    }

    /// What a plain body reads as a document, for the Rich/Plain switch when it flips to Rich: the
    /// same document `body_of`
    /// builds from a plain field, so what Rich shows is what would be sent.
    pub fn rich_html_of(&self, text: &str) -> String {
        postio_body::render(&postio_body::Document::from_text_quoting(text)).1
    }

    /// Write the draft to the store and answer it with its id; idempotent on that id, or every
    /// autosave would insert a row.
    pub async fn save_draft(&self, edited: crate::DraftFfi) -> Option<crate::DraftFfi> {
        let client = self.client()?;
        let draft = self.rehydrate_via_client(&client, &edited).await?;
        let saved_id = client
            .save_draft(next_draft_generation(), draft)
            .await
            .ok()?;
        let saved = client.draft_by_id(saved_id).await.ok()??;
        Some(
            self.named_labels(
                &client,
                crate::compose::to_ffi(&saved, edited.from.clone(), self.drafts_path()),
            )
            .await,
        )
    }

    /// The row and the server copy: `discard` queues an `Operation::DiscardDraft` carrying the UID
    /// and generation, since no
    /// row is left to read them from. Discarding one already gone is not an error: a retried or
    /// racing discard is expected.
    pub async fn discard_draft(&self, draft: i64) -> Option<String> {
        let client = self.client()?;
        client
            .discard_draft(
                next_draft_generation(),
                Some(postio_model::ids::DraftId::new(draft)),
            )
            .await
            .err()
            .map(|error| format!("The draft could not be discarded: {error}"))
    }

    /// The bytes first, then the row: a draft must never name a blob that is not there. The draft
    /// is saved on the way out
    /// so the attachment survives the window closing.
    pub async fn attach_to_draft(
        &self,
        edited: crate::DraftFfi,
        path: String,
        mime_type: String,
    ) -> Result<crate::DraftFfi, crate::ComposeError> {
        let Some(client) = self.client() else {
            return Err(crate::ComposeError::Refused {
                message: "There is no store to attach a file to.".to_owned(),
            });
        };
        let attachment = client
            .attach_as(path.into(), Some(mime_type))
            .await
            .map_err(|error| crate::ComposeError::Refused {
                message: error.to_string(),
            })?;

        let mut draft = self
            .rehydrate_via_client(&client, &edited)
            .await
            .ok_or_else(|| crate::ComposeError::Refused {
                message: "This draft is no longer in the store.".to_owned(),
            })?;
        draft.attachments.push(attachment);
        self.write_draft(&client, draft, &edited).await
    }

    /// The bytes first, then the row, and the content id only once both are written, so nothing
    /// draws a picture whose part is not in the store.
    pub async fn insert_inline_image(
        &self,
        edited: crate::DraftFfi,
        bytes: Vec<u8>,
        mime_type: String,
    ) -> Result<crate::InlineImageFfi, crate::ComposeError> {
        let Some(client) = self.client() else {
            return Err(crate::ComposeError::Refused {
                message: "There is no store to put a picture in.".to_owned(),
            });
        };
        let attachment = client
            .inline_image(bytes, mime_type)
            .await
            .map_err(|error| crate::ComposeError::Refused {
                message: error.to_string(),
            })?;
        self.save_inline(client, edited, attachment, None).await
    }

    async fn save_inline(
        &self,
        client: postio_client::Client,
        mut edited: crate::DraftFfi,
        attachment: postio_model::Attachment,
        remote: Option<&postio_body::WebHref>,
    ) -> Result<crate::InlineImageFfi, crate::ComposeError> {
        let alt = attachment
            .filename
            .clone()
            .unwrap_or_else(|| "image".to_owned());
        let content_id = attachment
            .content_id
            .as_deref()
            .and_then(postio_body::ContentId::parse)
            .ok_or_else(|| crate::ComposeError::Refused {
                message: "The picture could not be given a name the message can refer to."
                    .to_owned(),
            })?;
        if let Some(href) = remote {
            let mut document = postio_body::parse(edited.body_html.as_deref().unwrap_or_default());
            if !edited.rich || !document.attach_remote(href, &content_id) {
                return Err(crate::ComposeError::Refused {
                    message: "That picture is no longer in the message.".to_owned(),
                });
            }
            edited.body_html = Some(document.editor_html());
        }
        let mut draft = self
            .rehydrate_via_client(&client, &edited)
            .await
            .ok_or_else(|| crate::ComposeError::Refused {
                message: "This draft is no longer in the store.".to_owned(),
            })?;
        draft.attachments.push(attachment);
        let draft = self.write_draft(&client, draft, &edited).await?;
        Ok(crate::InlineImageFfi {
            draft,
            content_id: content_id.as_str().to_owned(),
            alt,
        })
    }

    pub async fn download_remote_image(
        &self,
        draft: i64,
        href: String,
        key: String,
    ) -> Result<std::sync::Arc<crate::DownloadedImage>, crate::ComposeError> {
        let refused = |reason: postio_ui::compose::RemoteRefusal| crate::ComposeError::Refused {
            message: postio_ui::compose::remote_refusal_with_key(
                &reason,
                &postio_ui::compose::remote_host(&href),
                &key,
            ),
        };
        let web = postio_body::WebHref::parse(&href)
            .ok_or_else(|| refused(postio_ui::compose::RemoteRefusal::NotAnImage))?;
        let client = self.client().ok_or_else(|| {
            refused(postio_ui::compose::RemoteRefusal::Unreachable(
                "the store is not open".to_owned(),
            ))
        })?;
        let part = client
            .attach_remote_image(postio_model::ids::DraftId::new(draft), href.clone())
            .await
            .map_err(|_| {
                refused(postio_ui::compose::RemoteRefusal::Unreachable(
                    "the store did not answer".to_owned(),
                ))
            })?
            .map_err(refused)?;
        Ok(std::sync::Arc::new(crate::DownloadedImage {
            href: web,
            part,
        }))
    }

    pub async fn resolve_draft_cid(
        &self,
        draft: i64,
        content_id: String,
    ) -> Option<crate::InlinePart> {
        let client = self.client()?;
        let wanted = postio_body::ContentId::parse(&content_id)?;
        let draft = client
            .draft_by_id(postio_model::ids::DraftId::new(draft))
            .await
            .ok()??;
        let part = draft.attachments.iter().find(|held| {
            held.content_id
                .as_deref()
                .and_then(postio_body::ContentId::parse)
                .is_some_and(|id| id == wanted)
        })?;
        let bytes = client
            .attachment_bytes(part.blob_id.clone()?)
            .await
            .ok()??;
        Some(crate::InlinePart {
            bytes,
            mime_type: part.mime_type.clone(),
        })
    }

    /// The row goes; the blob is left to the store's reclaim pass, since the store deduplicates by
    /// content and two drafts can name one blob.
    pub async fn detach_from_draft(
        &self,
        edited: crate::DraftFfi,
        attachment: i64,
    ) -> Result<crate::DraftFfi, crate::ComposeError> {
        let Some(client) = self.client() else {
            return Err(crate::ComposeError::Refused {
                message: "There is no store open.".to_owned(),
            });
        };
        let mut draft = self
            .rehydrate_via_client(&client, &edited)
            .await
            .ok_or_else(|| crate::ComposeError::Refused {
                message: "This draft is no longer in the store.".to_owned(),
            })?;
        draft.attachments.retain(|held| held.id.get() != attachment);
        self.write_draft(&client, draft, &edited).await
    }

    /// The draft is saved first: an editor opened on an unwritten body is one crash from being the
    /// only copy.
    pub async fn begin_handoff(
        &self,
        edited: crate::DraftFfi,
    ) -> Result<String, crate::ComposeError> {
        let Some(client) = self.client() else {
            return Err(crate::ComposeError::Refused {
                message: "There is no store open.".to_owned(),
            });
        };
        let draft = self
            .rehydrate_via_client(&client, &edited)
            .await
            .ok_or_else(|| crate::ComposeError::Refused {
                message: "This draft is no longer in the store.".to_owned(),
            })?;
        let saved = self.write_draft(&client, draft, &edited).await?;

        let dir = self.handoff_dir();
        let id = saved.id;
        let body = saved.body;
        tokio::task::spawn_blocking(move || postio_session::handoff::begin(&dir, id, &body))
            .await
            .map_err(|error| crate::ComposeError::Refused {
                message: error.to_string(),
            })?
            .map(|out| out.path.display().to_string())
            .map_err(|message| crate::ComposeError::Refused { message })
    }

    pub async fn end_handoff(
        &self,
        edited: crate::DraftFfi,
        path: String,
    ) -> Result<crate::DraftFfi, crate::ComposeError> {
        let body = tokio::task::spawn_blocking(move || {
            let out = postio_session::handoff::Handoff {
                path: std::path::PathBuf::from(path),
            };
            let body = postio_session::handoff::read_back(&out)?;
            postio_session::handoff::finish(&out);
            Ok::<_, String>(body)
        })
        .await
        .map_err(|error| crate::ComposeError::Refused {
            message: error.to_string(),
        })?
        .map_err(|message| crate::ComposeError::Refused { message })?;

        let Some(client) = self.client() else {
            return Err(crate::ComposeError::Refused {
                message: "There is no store open.".to_owned(),
            });
        };
        let mut draft = self
            .rehydrate_via_client(&client, &edited)
            .await
            .ok_or_else(|| crate::ComposeError::Refused {
                message: "This draft is no longer in the store.".to_owned(),
            })?;
        draft.body = postio_model::message::MessageBody {
            text: Some(body),
            html: draft.body.html.clone(),
        };
        self.write_draft(&client, draft, &edited).await
    }

    /// Where a handed-off draft is written: beside the store, not in the
    /// shared temp directory, which is world-readable on every Unix.
    fn handoff_dir(&self) -> std::path::PathBuf {
        self.store_at
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|dir| dir.join("drafts-out"))
            // Per session, not one directory for the machine: a draft's filename is its id, which
            // starts at 1 in every fresh
            // store, so sessions sharing one directory read back each other's body.
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!(
                    "postio-drafts-out-{}-{}",
                    std::process::id(),
                    self.serial
                ))
            })
    }

    async fn write_draft(
        &self,
        client: &postio_client::Client,
        draft: postio_model::Draft,
        edited: &crate::DraftFfi,
    ) -> Result<crate::DraftFfi, crate::ComposeError> {
        let saved_id = client
            .save_draft(next_draft_generation(), draft)
            .await
            .map_err(|error| crate::ComposeError::Refused {
                message: format!("The draft could not be saved: {error}"),
            })?;
        let saved = client
            .draft_by_id(saved_id)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| crate::ComposeError::Refused {
                message: "The draft could not be saved.".to_owned(),
            })?;
        Ok(self
            .named_labels(
                client,
                crate::compose::to_ffi(&saved, edited.from.clone(), self.drafts_path()),
            )
            .await)
    }

    /// Nothing here opens a connection: the write is one local transaction and `postio-sync::send`
    /// drains the row when there is a network.
    pub async fn send_draft(&self, edited: crate::DraftFfi) -> Option<String> {
        let Some(client) = self.client() else {
            return Some("There is no store open to send from.".to_owned());
        };
        let Some(mut draft) = self.rehydrate_via_client(&client, &edited).await else {
            return Some("This draft is no longer in the store.".to_owned());
        };
        // Refused rather than queued: an unaddressed draft would close the window and drain as
        // impossible, losing the words.
        if !draft.has_recipients() {
            return Some("This message has no recipient yet.".to_owned());
        }
        if !draft.is_sendable() {
            return Some("This draft has already been queued to send.".to_owned());
        }
        // What leaves is what the switch says, not the presence of an HTML part (#1271): `outgoing`
        // builds a
        // `multipart/alternative` from `body.html.is_some()`, so a plain draft holding marks would
        // send HTML under a `text/plain` footer.
        if !draft.rich {
            draft.body.html = None;
        }
        match client
            .queue_send(next_draft_generation(), draft, None)
            .await
        {
            Ok(queued) => {
                self.focus_list.input(postio_focus::Input::SendQueued {
                    draft: queued.draft,
                    at: None,
                });
                None
            }
            Err(error) => {
                tracing::error!(%error, "could not queue the draft for sending: {error}");
                Some("The draft could not be queued for sending.".to_owned())
            }
        }
    }

    /// Queue a draft to leave at `when` (epoch milliseconds), the same queue as an immediate send
    /// with a time on the row.
    /// Every check `send_draft` makes is made here too: refusing at 8am tomorrow is worse than now.
    pub async fn send_draft_later(&self, edited: crate::DraftFfi, when: i64) -> Option<String> {
        let Some(when) = jiff::Timestamp::from_millisecond(when).ok() else {
            return Some("That is not a time this message could be sent at.".to_owned());
        };
        let now = jiff::Timestamp::now();
        // A picker left open overnight, or a clock that moved. Sending it at
        // once would be a different command than the one that was chosen.
        if when <= now {
            return Some("That time is in the past.".to_owned());
        }
        let Some(client) = self.client() else {
            return Some("There is no store open to send from.".to_owned());
        };
        let Some(mut draft) = self.rehydrate_via_client(&client, &edited).await else {
            return Some("This draft is no longer in the store.".to_owned());
        };
        if !draft.has_recipients() {
            return Some("This message has no recipient yet.".to_owned());
        }
        if !draft.is_sendable() {
            return Some("This draft has already been queued to send.".to_owned());
        }
        if !draft.rich {
            draft.body.html = None;
        }
        match client
            .queue_send(next_draft_generation(), draft, Some(when))
            .await
        {
            Ok(queued) => {
                self.focus_list.input(postio_focus::Input::SendQueued {
                    draft: queued.draft,
                    at: Some(when),
                });
                None
            }
            Err(error) => {
                tracing::error!(%error, "could not schedule the draft: {error}");
                Some("The draft could not be scheduled.".to_owned())
            }
        }
    }

    /// A round trip through the store, not a rebuild from the fields: a composer does not edit the
    /// kind, ancestor or
    /// reserved `Message-ID`, and the last stops one message being sent twice (ADR 0021).
    pub(crate) async fn rehydrate(
        &self,
        _database: &postio_storage::Store,
        edited: &crate::DraftFfi,
    ) -> Option<postio_model::Draft> {
        let client = self.client()?;
        self.rehydrate_via_client(&client, edited).await
    }

    async fn rehydrate_via_client(
        &self,
        client: &postio_client::Client,
        edited: &crate::DraftFfi,
    ) -> Option<postio_model::Draft> {
        let base = if edited.id > 0 {
            client
                .draft_by_id(postio_model::ids::DraftId::new(edited.id))
                .await
                .ok()??
        } else {
            let mut fresh =
                postio_model::Draft::new(postio_model::ids::AccountId::new(edited.account));
            fresh.kind = edited.kind.into();
            fresh.in_reply_to = edited.in_reply_to.map(postio_model::ids::MessageId::new);
            fresh.forwarded_from = edited.forwarded_from.map(postio_model::ids::MessageId::new);
            fresh
        };
        Some(crate::compose::from_ffi(base, edited))
    }

    /// `draft` with its labels' names, read by id: the composer draws a
    /// chip for each. A label since deleted is left off.
    async fn named_labels(
        &self,
        client: &postio_client::Client,
        mut draft: crate::DraftFfi,
    ) -> crate::DraftFfi {
        if draft.labels.is_empty() {
            return draft;
        }
        let Ok(available) = client
            .labels(postio_model::ids::AccountId::new(draft.account))
            .await
        else {
            return draft;
        };
        let by_id: std::collections::HashMap<i64, String> = available
            .into_iter()
            .map(|label| (label.id.get(), label.name))
            .collect();
        let mut named = Vec::with_capacity(draft.labels.len());
        for label in &draft.labels {
            if let Some(name) = by_id.get(&label.id) {
                named.push(crate::DraftLabelFfi {
                    id: label.id,
                    name: name.clone(),
                });
            }
        }
        draft.labels = named;
        draft
    }

    async fn writing_account(
        &self,
        client: &postio_client::Client,
    ) -> Option<postio_model::Account> {
        let enabled: Vec<_> = client
            .accounts()
            .await
            .ok()?
            .into_iter()
            .filter(|account| account.enabled)
            .collect();
        enabled
            .iter()
            .find(|account| account.is_default)
            .or_else(|| enabled.first())
            .cloned()
    }

    /// Where drafts live, for the composer's footer: the store this session actually opened, not a
    /// guess.
    fn drafts_path(&self) -> String {
        self.store_at.display().to_string()
    }
}

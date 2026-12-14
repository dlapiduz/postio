//! Mail listing, reading, thread, attachment, and source handlers for [`Inner::answer`].

use postio_client::protocol::{ClientId, Req, Resp};

use crate::{Inner, parts, printing, reading, source, threads};

impl Inner {
    pub(super) async fn answer_mail(&self, client: ClientId, request: Req) -> Resp {
        let store = &self.wiring.store;
        match request {
            Req::Page(page) => store
                .list_page(page)
                .await
                .map_or_else(Resp::Failed, Resp::Page),
            Req::Count(scope) => store
                .list_count(scope)
                .await
                .map_or_else(Resp::Failed, Resp::Count),
            Req::Counts(scopes) => store
                .list_counts(scopes)
                .await
                .map_or_else(Resp::Failed, Resp::Counted),
            Req::Rows(ids) => store
                .message_rows(ids)
                .await
                .map_or_else(Resp::Failed, Resp::Rows),
            Req::RowsIn(scope, ids) => store
                .rows_in(scope, ids)
                .await
                .map_or_else(Resp::Failed, Resp::ListRows),
            Req::Mailboxes(account) => store
                .mailboxes(account)
                .await
                .map_or_else(Resp::Failed, Resp::Mailboxes),
            Req::Body(message) => self.body(message).await,
            Req::PrintMessages(message) => {
                match printing::messages(&self.wiring.database, message).await {
                    Ok(printed) => Resp::PrintMessages(Box::new(printed)),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::Conversation(thread) => self.conversation(thread).await,
            Req::Thread(thread) => match threads::view(&self.wiring.database, thread).await {
                Ok(view) => Resp::Thread(view.map(Box::new)),
                Err(error) => Resp::Failed(error),
            },
            Req::Mute(thread) => self.mute(client, thread, true).await,
            Req::Unmute(thread) => self.mute(client, thread, false).await,
            Req::Split(message) => match self.entry(client) {
                Some(entry) => match entry.actions.split_thread(message, &entry.sink).await {
                    Ok(thread) => Resp::Split(thread),
                    Err(error) => Resp::Failed(postio_model::listing::StoreError::new(
                        error.message().to_owned(),
                    )),
                },
                None => Resp::Stopped,
            },
            Req::MutedOf(threads) => match threads::muted_of(&self.wiring.database, &threads).await
            {
                Ok(muted) => Resp::Muted(muted),
                Err(error) => Resp::Failed(error),
            },
            Req::Unsubscribe(message) => self.unsubscribe(message).await,
            Req::ListMail(message) => self.list_mail(message).await,
            Req::Parts(message) => {
                match parts::read_message(&self.wiring.database, message).await {
                    Ok(found) => Resp::Parts(found.attachments),
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::AttachmentCopy { attachment, dir } => Resp::Path(
                parts::local_copy(&self.wiring.database, &self.wiring.blobs, attachment, &dir)
                    .await,
            ),
            Req::SavePart {
                message,
                attachment,
                to,
            } => self.write_part(message, attachment, to).await,
            Req::OpenPart {
                message,
                attachment,
            } => match self.private_copy_path(message, attachment).await {
                Ok(to) => self.write_part(message, attachment, to).await,
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::Readings { messages, offline } => {
                match reading::readings(&self.wiring.database, &messages, offline, &self.links)
                    .await
                {
                    Ok(read) => self.opened(read).await,
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ThreadReadings {
                thread,
                limit,
                offline,
            } => match reading::thread_readings(
                &self.wiring.database,
                thread,
                limit as usize,
                offline,
                &self.links,
            )
            .await
            {
                Ok(read) => self.opened(read).await,
                Err(error) => Resp::Failed(error),
            },
            Req::InlinePart {
                message,
                content_id,
            } => Resp::InlinePart(
                postio_session::reading::resolve_cid(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    message,
                    &content_id,
                )
                .await,
            ),
            Req::SaveParts { message, parts } => {
                let failed = parts::save_parts(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    self.engine_for_message(message).await,
                    &self.wiring.events,
                    message,
                    &parts,
                )
                .await;
                Resp::SavedParts(u32::try_from(failed).unwrap_or(u32::MAX))
            }
            Req::FetchBody(message) => {
                self.fetch_body(message).await;
                Resp::Done
            }
            Req::FetchCarried { message, parts } => {
                match self.fetch_carried(message, parts).await {
                    Ok(asked) => Resp::Carried(asked),
                    Err(why) => Resp::Failed(postio_model::listing::StoreError::new(why)),
                }
            }
            Req::RawSource(message) => match parts::raw_source(
                &self.wiring.database,
                &self.wiring.blobs,
                self.engine_for_message(message).await,
                message,
            )
            .await
            {
                Ok(bytes) => Resp::RawSource(bytes),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::SourceView { message, offline } => {
                let engine = if offline {
                    None
                } else {
                    self.engine_for_message(message).await
                };
                let absent = match (offline, &engine) {
                    (true, _) => postio_ui::source::RawState::Offline,
                    (false, None) => postio_ui::source::RawState::Unreachable,
                    (false, Some(_)) => postio_ui::source::RawState::Fetching,
                };
                match source::view(&self.wiring.database, &self.wiring.blobs, message, absent).await
                {
                    Ok(opened) => {
                        if opened.fetch
                            && let Some(engine) = engine
                        {
                            tokio::spawn(async move {
                                if let Err(error) = engine.request_whole_message(message).await {
                                    tracing::warn!(
                                        message = message.get(),
                                        cause = %error.message(),
                                        "the source fetch was not queued"
                                    );
                                }
                            });
                        }
                        Resp::SourceView(Box::new(opened.view))
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ExportMessages(messages) => match self.export_messages(&messages).await {
                Ok(written) => Resp::Exported(written),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::AccountOf(message) => {
                let found = async {
                    let reader = self.wiring.database.read().await?;
                    postio_storage::repository::MessageRepository::new(&reader)
                        .get(message)
                        .await
                };
                found.await.map_or_else(
                    |error| Resp::Failed(error.into()),
                    |found| Resp::AccountOf(found.map(|message| message.account_id)),
                )
            }
            Req::EarlierAbout(message) => self.earlier_about(message).await,
            _ => unreachable!("routed by answer::mod"),
        }
    }
}

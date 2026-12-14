//! Compose, draft, label, and attachment request handlers for [`Inner::answer`].

use std::sync::Arc;

use postio_client::protocol::{Req, Resp};

use crate::{Inner, compose, focus, forwarded};

impl Inner {
    pub(super) async fn answer_compose(&self, request: Req) -> Resp {
        let store = &self.wiring.store;
        match request {
            Req::Recipients { account, prefix } => {
                Resp::Recipients(compose::recipients(&self.wiring.database, account, &prefix).await)
            }
            Req::RecipientDirectory(account) => Resp::RecipientDirectory(
                compose::recipient_directory(&self.wiring.database, account).await,
            ),
            Req::Correspondents(account) => {
                Resp::Correspondents(compose::correspondents(&self.wiring.database, account).await)
            }
            Req::Labels(account) => {
                Resp::Labels(compose::labels(&self.wiring.database, account).await)
            }
            Req::LabelCounts(account) => {
                Resp::LabelCounts(compose::label_counts(&self.wiring.database, account).await)
            }
            Req::CreateLabel { account, name } => {
                Resp::Label(compose::create_label(&self.wiring.database, account, &name).await)
            }
            Req::ThreadLabels(threads) => {
                Resp::ThreadLabels(compose::thread_labels(&self.wiring.database, &threads).await)
            }
            Req::ReplySource(message) => Resp::ReplySource(
                compose::reply_source(&self.wiring.database, message)
                    .await
                    .map(Box::new),
            ),
            Req::DraftBehind(message) => Resp::Draft(
                compose::draft_behind(&self.wiring.database, message)
                    .await
                    .map(Box::new),
            ),
            Req::DraftById(draft) => Resp::Draft(
                compose::draft_by_id(&self.wiring.database, draft)
                    .await
                    .map(Box::new),
            ),
            Req::CancelSend(draft) => Resp::Draft(
                compose::cancel_queued_send(&self.wiring.database, draft)
                    .await
                    .map(Box::new),
            ),
            Req::SendFailure(draft) => {
                Resp::SendFailure(compose::why_the_send_failed(&self.wiring.database, draft).await)
            }
            Req::DefaultSignature { account, selected } => Resp::Signature(
                compose::default_signature(&self.wiring.database, account, selected).await,
            ),
            Req::AttachmentBytes(blob) => {
                let blobs = self.wiring.blobs.clone();
                let read = tokio::task::spawn_blocking(move || compose::blob_bytes(&blobs, &blob))
                    .await
                    .ok()
                    .flatten();
                Resp::Bytes(read)
            }
            Req::RecoverDraft(account) => Resp::Draft(
                compose::recover(&self.wiring.database, account)
                    .await
                    .map(Box::new),
            ),
            Req::Attach { path, mime_type } => {
                let blobs = self.wiring.blobs.clone();
                store_attachment(move || {
                    let mime_type = mime_type.unwrap_or_else(|| compose::guess_mime_type(&path));
                    postio_session::attaching::attach_file(&blobs, &path, &mime_type)
                })
                .await
            }
            // POSTIO-CONSENT: the handler of `attach_remote_image`, the one
            // place a composer's request reaches the network, and only on
            // its press (spec 014 FR-031). `check-remote-image-fetch-site.py`
            // holds that this is fetch_remote_image's only caller.
            Req::AttachRemoteImage { draft, href } => {
                let blobs = self.wiring.blobs.clone();
                let images = Arc::clone(&self.wiring.images);
                let outcome = tokio::task::spawn_blocking(move || {
                    let Some(href) = postio_body::WebHref::parse(&href) else {
                        return Err(postio_ui::compose::RemoteRefusal::NotAnImage);
                    };
                    postio_session::attaching::fetch_remote_image(
                        images.as_ref(),
                        &blobs,
                        draft,
                        &href,
                        true,
                    )
                    .map_err(compose::remote_refusal)
                })
                .await
                .unwrap_or(Err(postio_ui::compose::RemoteRefusal::Unreachable(
                    "the download stopped".to_owned(),
                )));
                Resp::RemoteImage(outcome)
            }
            Req::InlineImage { bytes, mime_type } => {
                let blobs = self.wiring.blobs.clone();
                store_attachment(move || {
                    postio_session::attaching::inline_image(&blobs, &bytes, &mime_type)
                })
                .await
            }
            Req::DraftCounts(account) => store
                .draft_counts(account)
                .await
                .map_or_else(Resp::Failed, Resp::DraftCounts),
            Req::ForwardThread { thread, form } => forwarded(
                postio_session::thread_compose::forward_thread(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    thread,
                    form,
                )
                .await,
            ),
            Req::SetForwardForm { draft, form } => forwarded(
                postio_session::thread_compose::set_forward_form(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    *draft,
                    form,
                )
                .await,
            ),
            Req::ReplyToLatest { draft } => {
                match postio_session::thread_compose::reply_to_latest(&self.wiring.database, *draft)
                    .await
                {
                    Ok(draft) => Resp::Draft(Some(Box::new(draft))),
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ComposeCheck {
                account,
                text,
                answering,
                attached,
            } => Resp::ComposeCheck(
                focus::compose_check(self, account, text, answering, attached).await,
            ),
            Req::ComposeSubject { account, text } => {
                Resp::ComposeSubject(focus::compose_subject(self, account, text).await)
            }
            _ => unreachable!("routed by answer::mod"),
        }
    }
}

async fn store_attachment(
    write: impl FnOnce() -> Result<postio_model::Attachment, String> + Send + 'static,
) -> Resp {
    match tokio::task::spawn_blocking(write)
        .await
        .unwrap_or_else(|_| Err("The attachment could not be stored.".to_owned()))
    {
        Ok(attachment) => Resp::Attached(attachment),
        Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
    }
}

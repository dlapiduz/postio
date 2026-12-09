use super::{Session, blocking};

#[uniffi::export]
impl Session {
    #[uniffi::method(name = "allowSender")]
    pub fn allow_sender_ffi(&self, address: String) {
        self.allow_sender(address);
    }

    /// `always_show_images` from the keyboard or the palette. Off the main actor: it renders the
    /// message to learn whether anything was held back.
    #[uniffi::method(name = "alwaysShowImagesFor")]
    pub fn always_show_images_for_ffi(&self, message: i64) -> bool {
        blocking(self.always_show_images_for(message))
    }

    #[uniffi::method(name = "allowDomain")]
    pub fn allow_domain_ffi(&self, domain: String) {
        self.allow_domain(domain);
    }

    /// Every remote-image grant, addresses first, each already sorted: the Privacy pane's whole
    /// model.
    #[uniffi::method(name = "remoteImageGrants")]
    pub fn remote_image_grants_ffi(&self) -> Vec<crate::GrantFfi> {
        self.remote_image_grants()
    }

    /// Take a grant back. Images from it are blocked again at once.
    #[uniffi::method(name = "revokeRemoteImages")]
    pub fn revoke_remote_images_ffi(&self, subject: String) {
        self.revoke_remote_images(subject);
    }

    /// Leave the list this message came from: the deliberate activation, and the only thing here
    /// that records one. Call it from a button and nothing else.
    /// `None` when recorded, a sentence when not; a message that offers nothing is refused.
    /// Off the main actor: it writes, and a write waits on the store's machine-wide gate.
    #[uniffi::method(name = "activateUnsubscribe")]
    pub fn activate_unsubscribe_ffi(&self, message: i64) -> Option<String> {
        blocking(self.activate_unsubscribe(message))
    }

    /// After leaving a list: what it left behind and the one action offered
    /// about it, or `None` when nothing is left (#1931, #1952). A read.
    #[uniffi::method(name = "listMailOffer")]
    pub fn list_mail_offer_ffi(&self, message: i64) -> Option<crate::ListMailOfferFfi> {
        blocking(self.list_mail_offer(message))
    }

    /// Archive (`delete == false`) or delete everything the list of `message`
    /// sent: one command on exactly those messages, so one undo. `None` when
    /// it was sent, a sentence when it was not. Never awaits the network.
    #[uniffi::method(name = "clearListMail")]
    pub fn clear_list_mail_ffi(&self, message: i64, delete: bool) -> Option<String> {
        blocking(self.clear_list_mail(message, delete))
    }

    #[uniffi::method(name = "unsubscribeActivations")]
    pub fn unsubscribe_activations_ffi(&self) -> Vec<crate::UnsubscribeActivationFfi> {
        blocking(self.unsubscribe_activations())
    }
}

impl Session {
    pub fn allow_sender(&self, address: String) {
        self.amend_allow_list(|list| list.allow(&address));
    }

    /// Grant `message`'s sender a standing exception if the reader is asking for one, and answer
    /// whether it was. Only where
    /// the notice's "Always allow" would be shown: a grant written where no notice asked is consent
    /// nobody was asked for.
    pub async fn always_show_images_for(&self, message: i64) -> bool {
        match self.reader_notice(message).await {
            Some(notice) if !notice.allowed && !notice.sender.is_empty() => {
                self.allow_sender(notice.sender);
                true
            }
            _ => false,
        }
    }

    pub fn allow_domain(&self, domain: String) {
        self.amend_allow_list(|list| list.allow_domain(&domain));
    }

    /// The standing grants, from memory: the file is read once per session and every write goes
    /// through `amend_remote_images` (#1589).
    pub(crate) fn allow_list(&self) -> postio_ui::allowlist::AllowList {
        self.with_remote_images(|list| list.grants().clone())
    }

    pub(crate) fn with_remote_images<T>(
        &self,
        read: impl FnOnce(&postio_ui::allowlist::RemoteImageAllowList) -> T,
    ) -> T {
        let mut kept = self.allow_list_kept.lock().expect("allow list lock");
        read(kept.get_or_insert_with(|| {
            postio_ui::allowlist::RemoteImageAllowList::load_from(&self.allow_list_path())
        }))
    }

    /// Change the grants or treatments, write them, and keep what was written. Best-effort: a
    /// change that could not be
    /// written is not kept, so the next read goes back to the file.
    pub(crate) fn amend_remote_images(
        &self,
        change: impl FnOnce(&mut postio_ui::allowlist::RemoteImageAllowList),
    ) -> std::io::Result<()> {
        let path = self.allow_list_path();
        let mut kept = self.allow_list_kept.lock().expect("allow list lock");
        let mut list = kept
            .take()
            .unwrap_or_else(|| postio_ui::allowlist::RemoteImageAllowList::load_from(&path));
        change(&mut list);
        list.save_to(&path)?;
        *kept = Some(list);
        Ok(())
    }

    pub fn remote_image_grants(&self) -> Vec<crate::GrantFfi> {
        let list = self.allow_list();
        let addresses = list.addresses().map(|subject| crate::GrantFfi {
            subject: subject.to_owned(),
            whole_domain: false,
        });
        let domains = list.domains().map(|subject| crate::GrantFfi {
            subject: subject.to_owned(),
            whole_domain: true,
        });
        addresses.chain(domains).collect()
    }

    /// Take one back. `revoke` removes whichever list holds it, so the pane need not say which.
    pub fn revoke_remote_images(&self, subject: String) {
        self.amend_allow_list(|list| list.revoke(&subject));
    }

    /// Change the grants alone, through the shell: `AllowList` alone would drop the senders'
    /// treatments.
    fn amend_allow_list(&self, change: impl FnOnce(&mut postio_ui::allowlist::AllowList)) {
        if let Err(error) = self.amend_remote_images(|list| change(list.grants_mut())) {
            tracing::error!(%error, "the remote-image allow list could not be saved: {error}");
        }
    }

    /// Where the grants live: beside the store, since it is state the application writes, not
    /// configuration a person edits.
    pub(crate) fn allow_list_path(&self) -> std::path::PathBuf {
        self.allow_list_at.clone()
    }

    /// What `message` offers about the list it came from, or `None`. A read only: no connection, no
    /// write, no way to act,
    /// so drawing a message cannot reach `activate_unsubscribe`.
    pub async fn unsubscribe_offer(&self, message: i64) -> Option<crate::UnsubscribeOfferFfi> {
        self.message_facts(message).await.offer
    }

    /// Record that the user asked to leave this message's list: `None` when recorded, a sentence
    /// when not. Appends to the
    /// activation log and stops; sending the RFC 8058 request is #972. The caller passes only a
    /// message id and the offer is
    /// re-derived, so nothing a frontend supplies decides what is recorded (#1525).
    pub async fn activate_unsubscribe(&self, message: i64) -> Option<String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no open store to record the activation in.".to_owned());
        };
        // An interactive write, the priority the composer's saves take: somebody is waiting on the
        // button.
        let (connection, _permit) = match database.interactive_write().await {
            Ok(held) => held,
            Err(error) => return Some(format!("The store would not take a write: {error}")),
        };
        let Some((account, offer)) = unsubscribe_offer_for(&connection, message.into()).await
        else {
            return Some("This message offers no list to leave.".to_owned());
        };

        let mut activation = postio_model::UnsubscribeActivation::new(
            account,
            offer.list_identifier,
            jiff::Timestamp::now(),
        );
        postio_storage::repository::UnsubscribeRepository::new(&connection)
            .record(&mut activation)
            .await
            .err()
            .map(|error| format!("The activation could not be recorded: {error}"))
    }

    /// What the list `message` came from has left, as the offer after an
    /// unsubscribe words it (#1931). `None` when there is nothing to offer.
    pub async fn list_mail_offer(&self, message: i64) -> Option<crate::ListMailOfferFfi> {
        let (database, _) = self.store_and_blobs()?;
        let connection = database.connect().await.ok()?;
        let found = postio_session::list_mail::find(&connection, message.into())
            .await
            .ok()?;
        use postio_ui::unsubscribe::{SweepScope, sweep_notice};
        let action = self
            .focus_config
            .lock()
            .expect("focus config lock")
            .after_unsubscribe;
        let count = found.ids.len();
        let notice = sweep_notice(&SweepScope::ListId(found.name), count, found.more, action)?;
        Some(crate::ListMailOfferFfi {
            summary: notice.text,
            count: u32::try_from(count).unwrap_or(u32::MAX),
            button: notice.button,
            delete: notice.action == postio_config::AfterUnsubscribe::Delete,
        })
    }

    pub async fn clear_list_mail(&self, message: i64, delete: bool) -> Option<String> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Some("There is no open store.".to_owned());
        };
        let Some(outbox) = self.outbox() else {
            return Some("Postio is not running its mail host.".to_owned());
        };
        let connection = match database.connect().await {
            Ok(connection) => connection,
            Err(error) => return Some(format!("The store would not answer: {error}")),
        };
        let found = match postio_session::list_mail::find(&connection, message.into()).await {
            Ok(found) => found,
            Err(refusal) => return Some(refusal.said()),
        };
        if found.ids.is_empty() {
            return None;
        }
        let target = postio_core::MessageTarget::Messages(found.ids);
        let command = if delete {
            postio_core::Command::Delete { target }
        } else {
            postio_core::Command::Archive { target }
        };
        match outbox
            .send((command, postio_core::state::SharedState::default()))
            .await
        {
            Ok(()) => None,
            Err(_) => Some("Postio has stopped taking commands.".to_owned()),
        }
    }

    /// Every activation this store holds, newest first, across every account like the remote-image
    /// grants beside it.
    pub async fn unsubscribe_activations(&self) -> Vec<crate::UnsubscribeActivationFfi> {
        let Some((database, _)) = self.store_and_blobs() else {
            return Vec::new();
        };
        let Ok(connection) = database.connect().await else {
            return Vec::new();
        };
        let accounts = postio_storage::repository::AccountRepository::new(&connection)
            .list()
            .await
            .unwrap_or_default();
        let log = postio_storage::repository::UnsubscribeRepository::new(&connection);
        let mut activations = Vec::new();
        for account in &accounts {
            match log.for_account(account.id).await {
                Ok(rows) => activations.extend(rows),
                Err(error) => {
                    tracing::warn!(%error, "could not read the unsubscribe-activation log")
                }
            }
        }
        // `postio_ui::unsubscribe::newest_first` is the one merge rule, tie-break included.
        postio_ui::unsubscribe::newest_first(&mut activations);
        activations
            .into_iter()
            .map(|activation| crate::UnsubscribeActivationFfi {
                when: postio_ui::unsubscribe::activated_on(activation.activated_at),
                label: postio_ui::unsubscribe::activation_label(
                    &activation.list_identifier,
                    activation.activated_at,
                ),
                list_identifier: activation.list_identifier,
            })
            .collect()
    }
}

/// What the reader offers about `message`'s list, with the account that would own the activation:
/// one read serving both,
/// so the sentence seen and the row written cannot differ. Free, since it holds no session state.
async fn unsubscribe_offer_for(
    connection: &postio_storage::Checkout,
    id: postio_model::ids::MessageId,
) -> Option<(postio_model::ids::AccountId, postio_ui::unsubscribe::Offer)> {
    let repository = postio_storage::repository::MessageRepository::new(connection);
    let message = repository.get(id).await.ok()??;
    // `send_state` is a column on the row, so a second point read. It is the gate (#1525): a failed
    // read means "do not offer".
    let send_state = match repository.send_state(id).await {
        Ok(state) => state,
        Err(error) => {
            tracing::warn!(message = id.get(), %error, "cannot read a message's send state");
            return None;
        }
    };
    let offer =
        postio_ui::unsubscribe::offer(send_state, message.list_id.as_deref(), &message.from)?;
    Some((message.account_id, offer))
}

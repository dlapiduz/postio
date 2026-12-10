//! Settings, privacy, PGP keys, proposals, and maintenance handlers for [`Inner::answer`].

use postio_client::protocol::{ClientId, Req, Resp};
use postio_core::Event;

use crate::{Inner, done, gnupg, maintenance, proposals, settings};

impl Inner {
    pub(super) async fn answer_admin(&self, client: ClientId, request: Req) -> Resp {
        match request {
            Req::UndoTop => match self.entry(client) {
                Some(entry) => Resp::UndoTop(entry.actions.peek_description()),
                None => Resp::Stopped,
            },
            Req::LastPlace => {
                match postio_session::last_place::last_place(&self.wiring.database).await {
                    Ok(place) => Resp::LastPlace(place),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::StorageCeiling(max_bytes) => {
                #[cfg(not(feature = "test-support"))]
                maintenance::enforce_ceiling(&self.wiring, max_bytes);
                #[cfg(feature = "test-support")]
                maintenance::enforce_ceiling_notifying(
                    &self.wiring,
                    max_bytes,
                    self.ceiling_passes.clone(),
                );
                Resp::Done
            }
            Req::EgressLog(limit) => settings::egress(&self.wiring.database, limit)
                .await
                .map_or_else(Resp::Failed, Resp::Egress),
            Req::PrivacyLog => settings::privacy(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Privacy),
            Req::SetBackfillExcluded { mailbox, excluded } => {
                settings::set_backfill_excluded(&self.wiring.database, mailbox, excluded)
                    .await
                    .map_or_else(Resp::Failed, Resp::Mailboxes)
            }
            Req::OrientationSeen => settings::orientation_seen(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Seen),
            Req::RetireOrientation => {
                done(settings::retire_orientation(&self.wiring.database).await)
            }
            Req::MoveRecent => settings::move_recent(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::MoveRecent),
            Req::NoteMove(mailbox) => {
                done(settings::note_move(&self.wiring.database, mailbox).await)
            }
            Req::ImportKeys(from) => match self.import_keys(from).await {
                Ok(imported) => Resp::Imported(imported),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::GnupgKeyring { on } => match self.write_gnupg_switch(on) {
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                Ok(()) => match gnupg::sync(
                    &self.wiring.database,
                    &self.wiring.blobs,
                    gnupg::home_of_this_user().as_deref(),
                    on,
                )
                .await
                {
                    Ok(state) => Resp::GnupgKeyring(state),
                    Err(error) => {
                        Resp::Failed(postio_model::listing::StoreError::new(error.to_string()))
                    }
                },
            },
            Req::Propose { account, query } => {
                let config = self.config_path.lock().expect("never poisoned").clone();
                let proposed =
                    proposals::propose(&self.wiring.database, config.as_deref(), account, &query)
                        .await;
                if proposed.is_ok() {
                    self.hub.emit(Event::ProposalsChanged);
                }
                Resp::Proposed(proposed)
            }
            Req::Proposals => Resp::Proposals(proposals::list(&self.wiring.database).await),
            Req::ReviewProposal(id) => {
                let config = self.config_path.lock().expect("never poisoned").clone();
                Resp::ProposalReview(
                    proposals::review(&self.wiring.database, config.as_deref(), id)
                        .await
                        .map(Box::new),
                )
            }
            Req::AcceptProposal { id, expect } => {
                Resp::ProposalAccepted(self.accept_proposal(client, id, expect).await)
            }
            Req::DismissProposal(id) => {
                let dismissed = proposals::settle(
                    &self.wiring.database,
                    id,
                    postio_model::proposal::ProposalState::Dismissed,
                )
                .await;
                if dismissed.is_ok() {
                    self.hub.emit(Event::ProposalsChanged);
                }
                Resp::ProposalDismissed(dismissed)
            }
            _ => unreachable!("routed by answer::mod"),
        }
    }
}

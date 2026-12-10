//! Account, onboarding, OAuth, and signature request handlers for [`Inner::answer`].

use postio_client::protocol::{Req, Resp};

use crate::{Inner, done, settings};

impl Inner {
    pub(super) async fn answer_accounts(&self, request: Req) -> Resp {
        match request {
            // A removed account is gone for every frontend until the removal is undone or carried
            // out.
            Req::Accounts => match self.wiring.database.read().await {
                Ok(connection) => postio_storage::repository::AccountRepository::new(&connection)
                    .list()
                    .await
                    .map_or_else(
                        |error| Resp::Failed(postio_model::listing::StoreError::from(error)),
                        |accounts| {
                            Resp::Accounts(
                                accounts
                                    .into_iter()
                                    .filter(|account| !account.pending_deletion)
                                    .collect(),
                            )
                        },
                    ),
                Err(error) => Resp::Failed(postio_model::listing::StoreError::from(error)),
            },
            Req::Account(op) => match self.account(op).await {
                Ok(()) => Resp::Done,
                Err(error) => Resp::Failed(error),
            },
            Req::BeginOAuth { submission, then } => match self.begin_oauth(*submission, then).await
            {
                Ok(consent) => Resp::Consent(Box::new(consent)),
                Err(sentence) => Resp::Failed(postio_model::listing::StoreError::new(sentence)),
            },
            Req::FinishOAuth(address) => match self.finish_oauth(&address).await {
                Ok(()) => Resp::Done,
                Err(sentence) => Resp::Failed(postio_model::listing::StoreError::new(sentence)),
            },
            Req::CancelOAuth(address) => {
                if let Some(sign_in) = self
                    .sign_ins
                    .lock()
                    .expect("never poisoned")
                    .get(&address.to_ascii_lowercase())
                {
                    sign_in.cancel.cancel();
                }
                Resp::Done
            }
            Req::Discover { address, stop } => {
                Resp::Onboarding(Box::new(self.discover(&address, stop).await))
            }
            Req::AddAccount { submission, then } => match self.add_account(*submission, then).await
            {
                Ok(()) => Resp::Done,
                Err(sentence) => Resp::Failed(postio_model::listing::StoreError::new(sentence)),
            },
            Req::AccountSettings { weights } => settings::accounts(&self.wiring.database, weights)
                .await
                .map_or_else(Resp::Failed, Resp::AccountSettings),
            Req::EditAccount(account, field) => {
                done(settings::edit(&self.wiring.database, account, field).await)
            }
            Req::SaveSignature {
                account,
                signature,
                name,
                text,
            } => done(
                settings::save_signature(&self.wiring.database, account, signature, &name, &text)
                    .await,
            ),
            Req::DeleteSignature(signature) => {
                done(settings::delete_signature(&self.wiring.database, signature).await)
            }
            Req::RebuildIndex(account) => {
                self.rebuild_index(account).await;
                Resp::Done
            }
            Req::SaveAccount {
                submission,
                backend,
            } => done(
                postio_session::onboarding::persist(
                    &self.wiring.database,
                    self.wiring.secrets.as_ref(),
                    &submission,
                    backend,
                )
                .await
                .map_err(postio_model::listing::StoreError::new),
            ),
            _ => unreachable!("routed by answer::mod"),
        }
    }
}

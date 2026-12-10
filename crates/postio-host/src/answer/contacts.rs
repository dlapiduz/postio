//! Contact and sender-treatment request handlers for [`Inner::answer`].

use postio_client::protocol::{Req, Resp};
use postio_core::Event;

use crate::{Inner, contacts, done};

impl Inner {
    pub(super) async fn answer_contacts(&self, request: Req) -> Resp {
        match request {
            Req::ContactForAddress(address) => Resp::ContactFor(
                contacts::contact_for_address(&self.wiring.database, &address)
                    .await
                    .map(Box::new),
            ),
            Req::ContactGlance(address) => Resp::ContactGlance(
                contacts::contact_glance(&self.wiring.database, &address, jiff::Timestamp::now())
                    .await
                    .map(Box::new),
            ),
            Req::ContactsPage {
                tab,
                after,
                skip,
                limit,
            } => {
                match contacts::contacts_page(&self.wiring.database, tab, after, skip, limit).await
                {
                    Ok(page) => Resp::ContactsPage(page),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ContactsFiltered { tab, text, cap } => {
                match contacts::contacts_filtered(&self.wiring.database, tab, &text, cap).await {
                    Ok(rows) => Resp::ContactsFiltered(rows),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ContactsOverview => match contacts::contacts_overview(&self.wiring.database).await
            {
                Ok(overview) => Resp::ContactsOverview(overview),
                Err(error) => Resp::Failed(error),
            },
            Req::ContactCard(person) => {
                match contacts::contact_card(&self.wiring.database, person, jiff::Timestamp::now())
                    .await
                {
                    Ok(card) => Resp::ContactCard(card.map(Box::new)),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::ContactsSyncPlan {
                records,
                scope,
                mode,
            } => {
                match contacts::contacts_sync_plan(&self.wiring.database, &records, scope, mode)
                    .await
                {
                    Ok(plan) => Resp::ContactsSyncPlan(Box::new(plan)),
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactsSyncBringIn {
                records,
                scope,
                mode,
                shown,
            } => {
                match contacts::contacts_sync_bring_in(
                    &self.wiring.database,
                    &records,
                    scope,
                    mode,
                    shown,
                )
                .await
                {
                    Ok(done) => {
                        self.hub.emit(Event::ContactsChanged {
                            names_changed: true,
                        });
                        Resp::ContactsBroughtIn(Box::new(done))
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactsImport(bytes) => {
                match contacts::import_vcards(&self.wiring.database, &bytes).await {
                    Ok(summary) => {
                        self.hub.emit(Event::ContactsChanged {
                            names_changed: true,
                        });
                        Resp::ContactsImported(Box::new(summary))
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactsExport => match contacts::export_vcards(
                &self.wiring.database,
                contacts::ExportScope::View(postio_model::ContactView::Written),
            )
            .await
            {
                Ok((text, count)) => Resp::ContactsExported(text, count),
                Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
            },
            Req::ContactReview(first) => {
                Resp::ContactReview(contacts::contact_review(&self.wiring.database, &first).await)
            }
            Req::ContactPosition(person, tab) => Resp::ContactPosition(
                contacts::contact_position(&self.wiring.database, person, tab).await,
            ),
            Req::ContactMergeOf(ids) => Resp::ContactMergeOf(
                contacts::contact_merge_of(&self.wiring.database, &ids)
                    .await
                    .map(Box::new),
            ),
            Req::ContactSuggestions => {
                Resp::ContactSuggestions(contacts::contact_suggestions(&self.wiring.database).await)
            }
            Req::ContactSuggestionSet(which, on) => {
                match contacts::set_contact_suggestion(&self.wiring.database, which, on).await {
                    Ok(switches) => {
                        self.hub.emit(Event::ContactsChanged {
                            names_changed: false,
                        });
                        Resp::ContactSuggestions(switches)
                    }
                    Err(reason) => Resp::Failed(postio_model::listing::StoreError::new(reason)),
                }
            }
            Req::ContactSeen(person) => {
                Resp::ContactSeen(contacts::contact_seen(&self.wiring.database, person).await)
            }
            Req::ContactGroups => {
                match contacts::contact_group_names(&self.wiring.database).await {
                    Ok(names) => Resp::ContactGroups(names),
                    Err(error) => Resp::Failed(error),
                }
            }
            Req::Treatments => contacts::treatments(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Treatments),
            Req::SetTreatment { address, treatment } => {
                let set =
                    contacts::set_treatment(&self.wiring.database, &address, treatment.as_deref())
                        .await;
                if set.is_ok() {
                    let _ = self.wiring.focus.load_contacts(&self.wiring.database).await;
                }
                done(set)
            }
            _ => unreachable!("routed by answer::mod"),
        }
    }
}

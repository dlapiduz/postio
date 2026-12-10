//! Search and saved-search request handlers for [`Inner::answer`].

use postio_client::protocol::{Req, Resp};

use crate::{Inner, done, search};

impl Inner {
    pub(super) async fn answer_search(&self, request: Req) -> Resp {
        match request {
            Req::Search(search) => Resp::Found(self.search(search).await),
            Req::SearchPage {
                account,
                query,
                mailboxes,
                newest_first,
                offset,
                limit,
            } => Resp::SearchPage(
                self.search_page(account, &query, &mailboxes, newest_first, offset, limit)
                    .await,
            ),
            Req::MailStats {
                account,
                query,
                mailboxes,
                group_by,
                groups,
            } => Resp::Stats(
                self.mail_stats(account, &query, &mailboxes, group_by, groups)
                    .await,
            ),
            Req::SearchHits {
                account,
                query,
                scope,
                order,
                snippets,
            } => Resp::Hits(
                search::hits(
                    &self.wiring.database,
                    account,
                    &query,
                    scope,
                    order,
                    snippets as usize,
                )
                .await
                .map(|results| Box::new(postio_client::protocol::Hits(results))),
            ),
            Req::Facets {
                account,
                query,
                scope,
            } => Resp::Facets(search::facets(&self.wiring.database, account, &query, scope).await),
            Req::Conversations {
                account,
                query,
                order,
                offset,
                limit,
            } => Resp::Conversations(
                self.conversations(account, &query, order, offset, limit)
                    .await
                    .map(|found| Box::new(postio_client::protocol::Conversations(found))),
            ),
            Req::Passages {
                query,
                hits,
                first_line,
            } => Resp::Passages(
                search::passages(&self.wiring.database, &query, &hits, first_line).await,
            ),
            Req::ConversationMatches { query, key } => Resp::Matches(
                search::conversation_matches(&self.wiring.database, &query, key).await,
            ),
            Req::Files {
                account,
                query,
                offset,
                limit,
            } => Resp::Files(
                search::files(&self.wiring.database, account, &query, offset, limit).await,
            ),
            Req::People {
                account,
                query,
                offset,
                limit,
            } => Resp::People(
                search::people(&self.wiring.database, account, &query, offset, limit).await,
            ),
            Req::Relaxations {
                account,
                query,
                today,
            } => Resp::Relaxed(
                search::relaxations(&self.wiring.database, account, &query, today).await,
            ),
            Req::Suggest {
                account,
                prefix,
                field,
            } => Resp::Suggestions(Box::new(
                search::suggest(&self.wiring.database, account, &prefix, field).await,
            )),
            Req::RecentSearches => search::recent(&self.wiring.database)
                .await
                .map_or_else(Resp::Failed, Resp::Recent),
            Req::RememberSearch {
                query,
                hits,
                capped,
            } => done(search::remember(&self.wiring.database, &query, hits, capped).await),
            Req::ForgetSearch(query) => done(search::forget(&self.wiring.database, &query).await),
            Req::MarkSeen(key) => done(search::mark_seen(&self.wiring.database, &key).await),
            Req::SavedCounts {
                account,
                today,
                searches,
            } => Resp::SavedCounts(
                search::saved_counts(&self.wiring.database, account, today, &searches).await,
            ),
            Req::StoredBody(message) => {
                Resp::StoredBody(search::stored_body(&self.wiring.database, message).await)
            }
            _ => unreachable!("routed by answer::mod"),
        }
    }
}

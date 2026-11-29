//! The desktop search, answered for any frontend: two reads, the hits then the columns, with the
//! same executor (`postio_session::search`, `postio_index::executor::facets`).
//! Logs carry counts and outcomes only: never the query or what it matched.

use chrono::NaiveDate;
use postio_client::protocol::SavedCount;
use postio_model::{AccountScope, MessageId};
use postio_search::facets::{Facets, Scope};
use postio_search::relax::Relaxation;
use postio_search::results::{ConversationOrder, ConversationResults, Counted, Match, Source};
use postio_search::{ParsedQuery, ResultOrder, SearchResults};
use postio_session::search::{HIT_LIMIT, execute_with_snippets};
use postio_storage::Store;
use postio_storage::searches::SearchRepository;

/// `None` when the store could not be read or the search did not run. A turn on a warm reader: a
/// connection of its own took four cold caches per keystroke (#1602).
pub async fn hits(
    database: &Store,
    account: AccountScope,
    query: &ParsedQuery,
    scope: Scope,
    order: ResultOrder,
    snippets: usize,
) -> Option<SearchResults> {
    let reader = database
        .read()
        .await
        .map_err(|error| tracing::warn!(%error, "no connection to read the index with"))
        .ok()?;
    execute_with_snippets(&reader, account, query, scope, order, snippets).await
}

/// `None` when they did not run. Counted in relevance order to the hit limit whatever the list is
/// sorted by: the columns describe the result set, not its order.
pub async fn facets(
    database: &Store,
    account: AccountScope,
    query: &ParsedQuery,
    scope: Scope,
) -> Option<Facets> {
    let reader = database
        .read()
        .await
        .map_err(|error| tracing::warn!(%error, "no connection to read the index with"))
        .ok()?;
    postio_index::executor::facets(
        &reader,
        &postio_index::SearchRequest {
            mailboxes: None,
            account,
            query,
            scope,
            limit: HIT_LIMIT,
            order: ResultOrder::Relevance,
        },
    )
    .await
    .map_err(|error| tracing::warn!(%error, "the facet counts did not run"))
    .ok()
}

/// `None` when the store could not be read or the search did not run.
pub async fn conversations(
    database: &Store,
    account: AccountScope,
    query: &ParsedQuery,
    order: ConversationOrder,
    offset: u32,
    limit: u32,
) -> Option<ConversationResults> {
    let reader = database
        .read()
        .await
        .map_err(|error| tracing::warn!(%error, "no connection to read the index with"))
        .ok()?;
    postio_session::search::conversations(&reader, account, query, order, offset, limit).await
}

/// One body read each, never fetched. Empty when the store could not be read.
pub async fn passages(
    database: &Store,
    query: &ParsedQuery,
    hits: &[(MessageId, Vec<Source>)],
    first_line: postio_search::passage::FirstLine,
) -> Vec<(MessageId, Vec<Match>)> {
    match database.read().await {
        Ok(reader) => postio_session::search::passages(&reader, query, hits, first_line).await,
        Err(error) => {
            tracing::warn!(%error, "no connection to read the passages with");
            Vec::new()
        }
    }
}

/// Empty when the store could not be read.
pub async fn conversation_matches(
    database: &Store,
    query: &ParsedQuery,
    key: postio_search::results::ConversationKey,
) -> Vec<postio_search::results::ConversationMatch> {
    match database.read().await {
        Ok(reader) => postio_session::search::conversation_matches(&reader, query, key).await,
        Err(error) => {
            tracing::warn!(%error, "no connection to read a conversation's matches with");
            Vec::new()
        }
    }
}

/// Empty when the store could not be read.
pub async fn people(
    database: &Store,
    account: AccountScope,
    query: &ParsedQuery,
    offset: u32,
    limit: u32,
) -> Vec<postio_search::suggest::Person> {
    match database.read().await {
        Ok(reader) => postio_session::search::people(&reader, account, query, offset, limit)
            .await
            .unwrap_or_default(),
        Err(error) => {
            tracing::warn!(%error, "no connection to read the people with");
            Vec::new()
        }
    }
}

/// Empty when the store could not be read.
pub async fn files(
    database: &Store,
    account: AccountScope,
    query: &ParsedQuery,
    offset: u32,
    limit: u32,
) -> Vec<postio_search::results::FileHit> {
    match database.read().await {
        Ok(reader) => postio_session::search::files(&reader, account, query, offset, limit)
            .await
            .unwrap_or_default(),
        Err(error) => {
            tracing::warn!(%error, "no connection to read the files with");
            Vec::new()
        }
    }
}

/// Empty when none would find anything or they could not be counted: an offer that cannot be made
/// is not made.
pub async fn relaxations(
    database: &Store,
    account: AccountScope,
    query: &ParsedQuery,
    today: NaiveDate,
) -> Vec<(Relaxation, Counted)> {
    let reader = match database.read().await {
        Ok(reader) => reader,
        Err(error) => {
            tracing::warn!(%error, "no connection to count the ways out with");
            return Vec::new();
        }
    };
    postio_session::search::relaxations(
        &reader,
        account,
        query,
        postio_model::chrono_bridge::to_date(today),
    )
    .await
    .unwrap_or_default()
}

/// Empty when the store could not be read: no offer is better than a wrong one.
pub async fn suggest(
    database: &Store,
    account: AccountScope,
    prefix: &str,
    field: Option<postio_search::query::Field>,
) -> postio_search::suggest::Suggestions {
    match database.read().await {
        Ok(reader) => postio_session::search::suggest(&reader, account, prefix, field)
            .await
            .unwrap_or_default(),
        Err(error) => {
            tracing::warn!(%error, "no connection to complete a prefix with");
            postio_search::suggest::Suggestions::default()
        }
    }
}

fn failed(error: postio_storage::Error) -> postio_model::listing::StoreError {
    tracing::warn!(%error, "could not read or write the remembered searches");
    postio_model::listing::StoreError::new(error.to_string())
}

pub async fn recent(
    database: &Store,
) -> Result<Vec<postio_client::protocol::RecentSearch>, postio_model::listing::StoreError> {
    let read = async {
        let reader = database.read().await?;
        SearchRepository::new(&reader).recent().await
    };
    Ok(read
        .await
        .map_err(failed)?
        .into_iter()
        .map(|search| postio_client::protocol::RecentSearch {
            query: search.query,
            last_run_at: postio_model::chrono_bridge::to_timestamp(
                postio_model::chrono_bridge::from_timestamp(search.last_run_at),
            ),
            hits: search.hits,
            capped: search.capped,
        })
        .collect())
}

pub async fn remember(
    database: &Store,
    query: &str,
    hits: u64,
    capped: bool,
) -> Result<(), postio_model::listing::StoreError> {
    let write = async {
        let (connection, _permit) = database.interactive_write().await?;
        SearchRepository::new(&connection)
            .remember(
                query,
                hits,
                capped,
                postio_model::chrono_bridge::to_timestamp(chrono::Utc::now()),
            )
            .await
    };
    write.await.map_err(failed)
}

pub async fn forget(
    database: &Store,
    query: &str,
) -> Result<(), postio_model::listing::StoreError> {
    let write = async {
        let (connection, _permit) = database.interactive_write().await?;
        SearchRepository::new(&connection).forget(query).await
    };
    write.await.map(|_| ()).map_err(failed)
}

pub async fn mark_seen(
    database: &Store,
    key: &str,
) -> Result<(), postio_model::listing::StoreError> {
    let write = async {
        let (connection, _permit) = database.interactive_write().await?;
        SearchRepository::new(&connection)
            .mark_seen(
                key,
                postio_model::chrono_bridge::to_timestamp(
                    postio_model::chrono_bridge::from_zoned(&postio_ui::clock::now()).to_utc(),
                ),
            )
            .await
    };
    write.await.map_err(failed)
}

pub const NEW_CAP: u32 = 99;

/// `total` is capped as a search's count is and a floor past it; `new` counts matches received
/// after the search was last viewed ([`mark_seen`]), up to [`NEW_CAP`], zero for a search never
/// viewed. A search that cannot be counted is zero, so the row stays. Drops the seen-progress of
/// any saved search not listed: one deleted from `config.toml` leaves an orphan.
pub async fn saved_counts(
    database: &Store,
    account: AccountScope,
    today: NaiveDate,
    searches: &[(String, String)],
) -> Vec<SavedCount> {
    let keys: Vec<&str> = searches.iter().map(|(key, _)| key.as_str()).collect();
    let sweep = async {
        let (connection, _permit) = database.interactive_write().await?;
        SearchRepository::new(&connection)
            .forget_seen_except(&keys)
            .await
    };
    if let Err(error) = sweep.await {
        tracing::warn!(%error, "could not drop a deleted saved search's progress");
    }
    let seen = async {
        let reader = database.read().await?;
        let progress = SearchRepository::new(&reader);
        let mut seen = Vec::with_capacity(keys.len());
        for key in &keys {
            seen.push(progress.seen_up_to(key).await?);
        }
        Ok::<_, postio_storage::Error>(seen)
    };
    let seen = seen.await.unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read how far the saved searches were seen");
        vec![None; keys.len()]
    });
    let mut counted = Vec::with_capacity(searches.len());
    for ((key, text), seen) in searches.iter().zip(seen) {
        let query = postio_search::parse(text, postio_model::chrono_bridge::to_date(today));
        let limit = if seen.is_some() { NEW_CAP } else { 1 };
        let found = conversations(
            database,
            account,
            &query,
            ConversationOrder::Newest,
            0,
            limit,
        )
        .await;
        let total = found
            .as_ref()
            .map_or_else(Counted::default, |found| Counted {
                conversations: found.total,
                capped: found.capped,
            });
        let new = match (seen, &found) {
            (Some(seen), Some(found)) => {
                let fresh = found
                    .hits
                    .iter()
                    .take_while(|hit| {
                        hit.newest_match
                            > postio_model::chrono_bridge::to_timestamp(
                                postio_model::chrono_bridge::from_timestamp(seen),
                            )
                    })
                    .count() as u64;
                let stopped = fresh == u64::from(NEW_CAP)
                    && (found.capped || found.total > u64::from(NEW_CAP));
                Counted {
                    conversations: fresh,
                    capped: stopped,
                }
            }
            _ => Counted::default(),
        };
        counted.push(SavedCount {
            key: key.clone(),
            total,
            new,
        });
    }
    counted
}

pub async fn stored_body(
    database: &Store,
    message: postio_model::MessageId,
) -> postio_model::MessageBody {
    match database.read().await {
        Ok(reader) => postio_session::reading::load_body(&reader, message).await,
        Err(error) => {
            tracing::warn!(%error, "no connection to read a body with");
            postio_model::MessageBody::default()
        }
    }
}

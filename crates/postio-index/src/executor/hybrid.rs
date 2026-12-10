use std::collections::HashMap;
use std::time::Instant;

use postio_model::MessageId;
use postio_search::results::SearchResults;
use postio_storage::Connection;
use postio_storage::repository::EmbeddingRepository;

use super::{Plan, SearchRequest, search};
use crate::error::Result;

/// The brute-force scan costs about 90 ms per 50,000 embedded messages (plan R3, S1), so it runs
/// off the answer's path up to this many; past it the answer stays full text.
pub const SCAN_CAP: u64 = 250_000;

/// "Earlier about this" scans on every message opened, in the request itself, so it keeps the
/// old bound until spec 021's index.
pub const EARLIER_SCAN_CAP: u64 = 50_000;

const NEAREST: u32 = 50;

pub(super) const SEMANTIC_ONLY_AT_MOST: usize = 10;

const RRF_K: f64 = 60.0;

#[derive(Debug, Clone, Copy)]
pub struct Semantic<'a> {
    pub vector: &'a [f32],
    /// Only vectors of this model are compared; another model's are another space.
    pub model: &'a str,
    pub scan_cap: u64,
    /// What [`nearest`] already found for this vector; the merge then scans nothing.
    pub known: Option<&'a [MessageId]>,
}

/// The scan alone: the messages nearest the vector, `None` past the cap or when nothing is near.
pub async fn nearest(
    connection: &Connection,
    semantic: &Semantic<'_>,
) -> Result<Option<Vec<MessageId>>> {
    let store = EmbeddingRepository::new(connection);
    if !store
        .holds_at_most(semantic.model, semantic.scan_cap)
        .await?
    {
        return Ok(None);
    }
    let found = store
        .nearest(semantic.vector, semantic.model, NEAREST)
        .await?;
    Ok((!found.is_empty()).then_some(found))
}

async fn resolve(
    connection: &Connection,
    semantic: &Semantic<'_>,
) -> Result<Option<Vec<MessageId>>> {
    match semantic.known {
        Some(known) => Ok((!known.is_empty()).then(|| known.to_vec())),
        None => nearest(connection, semantic).await,
    }
}

/// Every full-text hit stays. Meaning adds the nearest messages that satisfy the query's filters,
/// and reciprocal rank fusion orders the two lists together.
pub async fn search_semantic(
    connection: &Connection,
    request: &SearchRequest<'_>,
    now: jiff::Timestamp,
    semantic: &Semantic<'_>,
) -> Result<SearchResults> {
    let mut results = search(connection, request, now).await?;
    if request.order != postio_search::ResultOrder::Relevance
        || request.query.searchable_terms().all(|term| term.negated)
    {
        return Ok(results);
    }
    let start = Instant::now();
    let Some(nearest) = resolve(connection, semantic).await? else {
        return Ok(results);
    };

    let predicates = request.query.predicates();
    let obeying = SearchRequest {
        query: &predicates,
        ..*request
    };
    let mut plan = Plan::build(&obeying);
    restrict_to(&mut plan, &nearest);
    let candidates = plan
        .fetch(connection, NEAREST, false, u64::from(NEAREST), now)
        .await?;
    let mut by_id: HashMap<MessageId, _> = candidates
        .into_iter()
        .map(|candidate| (candidate.message_id, candidate))
        .collect();

    let mut fused: HashMap<MessageId, f64> = HashMap::new();
    for (rank, hit) in results.hits.iter().enumerate() {
        *fused.entry(hit.message_id).or_default() += 1.0 / (RRF_K + rank as f64 + 1.0);
    }
    let mut added = Vec::new();
    for (rank, id) in nearest.iter().enumerate() {
        let Some(candidate) = by_id.remove(id) else {
            continue;
        };
        *fused.entry(*id).or_default() += 1.0 / (RRF_K + rank as f64 + 1.0);
        if !results.hits.iter().any(|hit| hit.message_id == *id)
            && added.len() < SEMANTIC_ONLY_AT_MOST
        {
            added.push(candidate.into_hit());
        }
    }
    if added.is_empty() && fused.len() == results.hits.len() {
        return Ok(results);
    }
    results.total_hits += added.len() as u64;
    results.hits.extend(added);
    let position: HashMap<MessageId, usize> = results
        .hits
        .iter()
        .enumerate()
        .map(|(at, hit)| (hit.message_id, at))
        .collect();
    results.hits.sort_by(|a, b| {
        let (a_score, b_score) = (fused[&a.message_id], fused[&b.message_id]);
        b_score
            .total_cmp(&a_score)
            .then(position[&a.message_id].cmp(&position[&b.message_id]))
    });
    results.elapsed += start.elapsed();
    Ok(results)
}

pub(super) async fn neighbours(
    connection: &Connection,
    request: &SearchRequest<'_>,
    semantic: &Semantic<'_>,
) -> Result<Option<Vec<MessageId>>> {
    if request.order != postio_search::ResultOrder::Relevance
        || request.query.searchable_terms().all(|term| term.negated)
    {
        return Ok(None);
    }
    resolve(connection, semantic).await
}

pub(super) fn restrict_to(plan: &mut Plan, ids: &[MessageId]) {
    let ids: Vec<String> = ids.iter().map(|id| id.get().to_string()).collect();
    plan.conditions
        .push("m.id IN (SELECT value FROM json_each(?))".to_owned());
    plan.params
        .push(turso::Value::Text(format!("[{}]", ids.join(","))));
}

//! Finding a command: fuzzy matching over the command registry, so a command that exists can be
//! found (docs/PRODUCT.md §8).
//! Shared by every frontend: a second ranking would offer different things for one query.
//! `Entry::positions` are byte indices into the title.

use postio_core::{ActionId, Availability, Context, Keymap, registry};

/// The cap is on what is built. Set well above `Context::List`'s reachable count, which has
/// outgrown 32, 48, 64 and 96: an empty query must list everything reachable.
pub const MAX_ROWS: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub score: i32,
    pub positions: Vec<usize>,
}

/// A match at the start of a word is worth far more than one mid-word.
const WORD_START: i32 = 24;
const CONSECUTIVE: i32 = 12;
const GAP: i32 = -2;
const GAP_FLOOR: i32 = -12;

/// `None` when the query is not a subsequence; an empty query matches everything at zero, so an
/// unfiltered palette is in registry order. Greedy left-to-right: not optimal, but linear.
pub fn score(query: &str, candidate: &str) -> Option<Match> {
    if query.is_empty() {
        return Some(Match {
            score: 0,
            positions: Vec::new(),
        });
    }

    let mut positions = Vec::new();
    let mut total = 0;
    let mut run = 0;
    let mut last: Option<usize> = None;
    let mut haystack = candidate.char_indices().peekable();

    for wanted in query.chars() {
        let wanted = wanted.to_ascii_lowercase();
        let mut found = None;
        for (index, character) in haystack.by_ref() {
            if character.to_ascii_lowercase() == wanted {
                found = Some(index);
                break;
            }
        }
        let index = found?;

        if last.is_some_and(|previous| previous + 1 == index) {
            run += 1;
            total += CONSECUTIVE * run.min(3);
        } else {
            run = 0;
            if starts_a_word(candidate, index) {
                total += WORD_START;
            }
            if let Some(previous) = last {
                let skipped = (index - previous - 1) as i32;
                total += (GAP * skipped).max(GAP_FLOOR);
            } else {
                total += (GAP * index as i32).max(GAP_FLOOR);
            }
        }

        positions.push(index);
        last = Some(index);
    }

    total -= candidate.len() as i32 / 8;

    Some(Match {
        score: total,
        positions,
    })
}

fn starts_a_word(candidate: &str, index: usize) -> bool {
    if index == 0 {
        return true;
    }
    candidate[..index]
        .chars()
        .next_back()
        .is_some_and(|previous| !previous.is_alphanumeric())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// An `ActionId`: a registered command must be equal to a built-in here, since the query box
    /// can absorb a vocabulary that grows.
    pub id: ActionId,
    pub title: &'static str,
    pub binding: Option<String>,
    pub positions: Vec<usize>,
    pub score: i32,
}

/// A title match for the same query always ranks above an id match.
const ID_PENALTY: i32 = 40;

/// Filtered to commands reachable in `context` and satisfying `state` (#182, #1114). An empty query
/// returns everything applicable, in registry order.
pub fn entries(keymap: &Keymap, context: Context, state: Availability, query: &str) -> Vec<Entry> {
    let query = query.trim();
    let mut found: Vec<Entry> = registry::reachable_in(context, state)
        .filter(|spec| keymap.offers_in(spec.id, context))
        .filter_map(|spec| {
            let by_title = score(query, spec.title);
            let by_id = score(query, spec.id.as_str());
            let matched = match (by_title, by_id) {
                (Some(title), _) => title,
                (None, Some(id)) => Match {
                    score: id.score - ID_PENALTY,
                    positions: Vec::new(),
                },
                (None, None) => return None,
            };
            Some(Entry {
                id: spec.id,
                title: spec.title,
                binding: keymap.binding(spec.id).map(str::to_owned),
                positions: matched.positions,
                score: matched.score,
            })
        })
        .collect();

    found.sort_by_key(|entry| std::cmp::Reverse(entry.score));
    found.truncate(MAX_ROWS);
    found
}

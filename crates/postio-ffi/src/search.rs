//! Search as the frontend sees it: an excerpt as text plus ranges, and a query as chips. One query
//! language: `postio-search` parses, and Swift does not re-implement operator parsing.

/// **Ranges, not marked-up text** (#568): each frontend marks them its own way.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SnippetFfi {
    pub text: String,
    /// Byte ranges within `text` that matched the query.
    pub ranges: Vec<MatchRangeFfi>,
}

/// Bytes, not characters, because that is what the highlighter works in; each frontend converts
/// once, at its own edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct MatchRangeFfi {
    pub start: u32,
    pub end: u32,
}

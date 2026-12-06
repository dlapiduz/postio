use std::sync::Arc;

use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

/// What the suggester may be told besides the person's words (D6): names, never message content.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vocabulary<'a> {
    pub folders: &'a [String],
    pub labels: &'a [String],
    pub saved_searches: &'a [String],
}

#[derive(Debug, Clone)]
pub struct QuerySuggester {
    client: Arc<dyn Model>,
}

impl QuerySuggester {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// `None` when the model's query is not one the search language reads as written.
    pub fn suggest(
        &self,
        words: &str,
        vocabulary: Vocabulary<'_>,
        today: jiff::civil::Date,
    ) -> Result<Option<String>, AiError> {
        let data = format!(
            "Words: {}\nFolders: {}\nLabels: {}\nSaved searches: {}",
            one_line(words),
            names(vocabulary.folders),
            names(vocabulary.labels),
            names(vocabulary.saved_searches),
        );
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account: None,
        })?;
        let query = readable(&answer, today);
        tracing::debug!(kept = query.is_some(), "the model suggested a query");
        Ok(query)
    }
}

const SCHEMA: Schema = Schema {
    name: "query_suggestion",
    fields: &[Field {
        name: "query",
        kind: Kind::Text { max: 200 },
    }],
};

const ASKED: &str = "You turn what a person typed into a search query for their mail. \
    The query is words and operators separated by spaces. Operators, each with an example: \
    from:ada, to:grace, subject:invoice, has:attachment, is:unread, is:flagged, \
    before:2026-03-01, after:2026-01-15, in:Inbox, filename:report, larger:5M, smaller:100K, \
    list:news, label:Travel. Quote a value with spaces: subject:\"flight home\". \
    Use only these operators, and only folder and label names from the lists given. \
    Answer with the query alone.";

fn names(all: &[String]) -> String {
    all.iter()
        .map(|name| one_line(name))
        .collect::<Vec<_>>()
        .join(", ")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Kept only when every `operator:value` word parses as that operator and at least one does, so a
/// guess the search would read as plain words never reaches the bar.
fn readable(answer: &Map<String, Value>, today: jiff::civil::Date) -> Option<String> {
    use postio_search::query::TokenKind;
    let query = one_line(answer.get("query")?.as_str()?);
    let parsed = postio_search::parse(&query, today);
    let mut filters = 0;
    for token in parsed.tokens() {
        match &token.kind {
            TokenKind::Filter(_) => filters += 1,
            TokenKind::Partial(_) => return None,
            TokenKind::Text(_) if looks_like_operator(&token.raw) => return None,
            TokenKind::Text(_) => {}
        }
    }
    (filters > 0).then_some(query)
}

fn looks_like_operator(raw: &str) -> bool {
    let raw = raw.trim_start_matches('-');
    raw.split_once(':').is_some_and(|(name, value)| {
        !value.is_empty() && !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;
    use serde_json::json;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    fn today() -> jiff::civil::Date {
        jiff::civil::date(2026, 12, 6)
    }

    fn suggester(runtime: &FakeRuntime) -> QuerySuggester {
        QuerySuggester::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime.clone())),
        ))
    }

    fn suggested(words: &str, query: &str) -> Option<String> {
        let runtime = FakeRuntime::always(Reply::content(json!({ "query": query }).to_string()));
        suggester(&runtime)
            .suggest(words, Vocabulary::default(), today())
            .expect("an answer")
    }

    #[test]
    fn a_query_the_search_reads_is_kept_as_written() {
        assert_eq!(
            suggested(
                "the invoices ada sent me last spring",
                "from:ada subject:invoice after:2026-03-01 before:2026-06-01"
            )
            .as_deref(),
            Some("from:ada subject:invoice after:2026-03-01 before:2026-06-01")
        );
    }

    #[test]
    fn an_operator_the_search_does_not_know_drops_the_suggestion() {
        assert_eq!(suggested("big mail", "from:ada size:huge"), None);
        assert_eq!(suggested("ada", "from:"), None);
    }

    #[test]
    fn plain_words_are_not_a_suggestion() {
        assert_eq!(suggested("ada invoices", "ada invoices"), None);
    }

    #[test]
    fn the_model_is_told_the_words_and_the_names_and_no_mail() {
        let runtime = FakeRuntime::always(Reply::content(
            json!({ "query": "in:Receipts" }).to_string(),
        ));
        let folders = vec!["Receipts".to_owned()];
        let labels = vec!["Travel".to_owned()];
        let saved = vec!["Waiting on reply".to_owned()];
        suggester(&runtime)
            .suggest(
                "my   receipts",
                Vocabulary {
                    folders: &folders,
                    labels: &labels,
                    saved_searches: &saved,
                },
                today(),
            )
            .expect("an answer");
        let sent = runtime.requests();
        let data = sent[0].data();
        for said in ["my receipts", "Receipts", "Travel", "Waiting on reply"] {
            assert!(data.contains(said), "{said} in {data}");
        }
    }

    #[test]
    fn a_model_that_is_down_is_an_error_not_a_suggestion() {
        let runtime = FakeRuntime::refusing();
        assert!(
            suggester(&runtime)
                .suggest("ada", Vocabulary::default(), today())
                .is_err()
        );
    }
}

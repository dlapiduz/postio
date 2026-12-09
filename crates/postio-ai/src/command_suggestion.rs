use std::sync::Arc;

use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::query_suggestion::{Vocabulary, names, one_line};
use crate::schema::{Field, Kind, Schema};

/// The only commands a sentence can ask for; the registry runs them, never the model's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Archive,
    Delete,
    MarkRead,
    MarkUnread,
    Flag,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedCommand {
    pub query: String,
    pub verb: Option<Verb>,
}

#[derive(Debug, Clone)]
pub struct CommandSuggester {
    client: Arc<dyn Model>,
}

impl CommandSuggester {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    pub fn propose(
        &self,
        words: &str,
        vocabulary: Vocabulary<'_>,
        today: jiff::civil::Date,
    ) -> Result<Option<ProposedCommand>, AiError> {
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
            image: None,
        })?;
        let proposed = readable(&answer, today);
        tracing::debug!(
            kept = proposed.is_some(),
            "the model proposed a query and a command"
        );
        Ok(proposed)
    }
}

const COMMANDS: &[&str] = &[
    "archive",
    "delete",
    "mark_read",
    "mark_unread",
    "flag",
    "none",
];

const SCHEMA: Schema = Schema {
    name: "command_suggestion",
    fields: &[
        Field {
            name: "query",
            kind: Kind::Text { max: 200 },
        },
        Field {
            name: "command",
            kind: Kind::Choice(COMMANDS),
        },
    ],
};

const ASKED: &str = "You turn what a person typed into a search query for their mail and, if \
    they asked for something to be done to what it finds, one command. The query is words and \
    operators separated by spaces. Operators, each with an example: from:ada, to:grace, \
    subject:invoice, has:attachment, is:unread, is:flagged, before:2026-03-01, \
    after:2026-01-15, in:Inbox, filename:report, larger:5M, smaller:100K, list:news, \
    label:Travel. Quote a value with spaces: subject:\"flight home\". Use only these \
    operators, and only folder and label names from the lists given. The command is one of \
    archive, delete, mark_read, mark_unread, flag, or none when they only want to find mail. \
    Answer with the query and the command alone.";

fn readable(answer: &Map<String, Value>, today: jiff::civil::Date) -> Option<ProposedCommand> {
    let query = crate::query_suggestion::readable(answer, today)?;
    let verb = match answer.get("command")?.as_str()? {
        "archive" => Some(Verb::Archive),
        "delete" => Some(Verb::Delete),
        "mark_read" => Some(Verb::MarkRead),
        "mark_unread" => Some(Verb::MarkUnread),
        "flag" => Some(Verb::Flag),
        _ => None,
    };
    Some(ProposedCommand { query, verb })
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

    fn proposing(answer: serde_json::Value) -> (Option<ProposedCommand>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(answer.to_string()));
        let suggester = CommandSuggester::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime.clone())),
        ));
        let proposed = suggester
            .propose(
                "archive the airline's old mail",
                Vocabulary::default(),
                today(),
            )
            .expect("an answer");
        (proposed, runtime)
    }

    #[test]
    fn a_query_and_a_listed_command_are_kept() {
        let (proposed, _) =
            proposing(json!({ "query": "from:airline before:2026-11-06", "command": "archive" }));
        assert_eq!(
            proposed,
            Some(ProposedCommand {
                query: "from:airline before:2026-11-06".to_owned(),
                verb: Some(Verb::Archive),
            })
        );
    }

    #[test]
    fn each_listed_command_reads_as_its_verb() {
        for (said, verb) in [
            ("delete", Verb::Delete),
            ("mark_read", Verb::MarkRead),
            ("mark_unread", Verb::MarkUnread),
            ("flag", Verb::Flag),
        ] {
            let (proposed, _) = proposing(json!({ "query": "from:ada", "command": said }));
            assert_eq!(proposed.expect("kept").verb, Some(verb), "{said}");
        }
    }

    #[test]
    fn no_command_is_a_query_alone() {
        let (proposed, _) = proposing(json!({ "query": "from:ada", "command": "none" }));
        assert_eq!(
            proposed,
            Some(ProposedCommand {
                query: "from:ada".to_owned(),
                verb: None,
            })
        );
    }

    #[test]
    fn a_command_outside_the_list_is_a_malformed_answer() {
        let runtime = FakeRuntime::always(Reply::content(
            json!({ "query": "from:ada", "command": "send_all" }).to_string(),
        ));
        let suggester = CommandSuggester::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime)),
        ));
        assert!(
            suggester
                .propose("send everything", Vocabulary::default(), today())
                .is_err()
        );
    }

    #[test]
    fn a_query_the_search_does_not_read_drops_the_proposal() {
        let (proposed, _) =
            proposing(json!({ "query": "from:ada size:huge", "command": "archive" }));
        assert_eq!(proposed, None);
        let (proposed, _) = proposing(json!({ "query": "ada invoices", "command": "archive" }));
        assert_eq!(proposed, None);
    }

    #[test]
    fn the_model_is_told_the_words_and_the_commands_and_no_mail() {
        let (_, runtime) = proposing(json!({ "query": "from:ada", "command": "archive" }));
        let sent = runtime.requests();
        assert!(sent[0].data().contains("archive the airline's old mail"));
        assert!(sent[0].body.to_string().contains("mark_unread"));
    }

    #[test]
    fn a_model_that_is_down_is_an_error() {
        let runtime = FakeRuntime::refusing();
        let suggester = CommandSuggester::new(Arc::new(
            Client::new(
                ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
                "a-small-model",
            )
            .with_transport(Arc::new(runtime)),
        ));
        assert!(
            suggester
                .propose("archive", Vocabulary::default(), today())
                .is_err()
        );
    }
}

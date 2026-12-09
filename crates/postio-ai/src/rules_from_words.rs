use std::sync::Arc;

use postio_config::{DigestRule, never_entry};
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

pub const MAX_RULES: usize = 6;

const MAX_WORDS_CHARS: usize = 600;

#[derive(Debug, Clone, PartialEq)]
pub enum Proposed {
    Keep(String),
    Digest(DigestRule),
}

#[derive(Debug, Clone)]
pub struct RulesFromWords {
    client: Arc<dyn Model>,
}

impl RulesFromWords {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// An answer with any rule the loader refuses is discarded whole, since half a sentence is not
    /// what the person wrote.
    pub fn propose(&self, sentence: &str) -> Result<Vec<Proposed>, AiError> {
        let words: String = sentence.chars().take(MAX_WORDS_CHARS).collect();
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &format!("The person's words:\n{words}"),
            account: None,
            image: None,
        })?;
        read(&answer)
    }
}

const ROW: &[Field] = &[
    Field {
        name: "kind",
        kind: Kind::Choice(&["keep", "digest"]),
    },
    Field {
        name: "sender",
        kind: Kind::Text { max: 120 },
    },
    Field {
        name: "name",
        kind: Kind::Text { max: 60 },
    },
    Field {
        name: "query",
        kind: Kind::Text { max: 200 },
    },
    Field {
        name: "cadence",
        kind: Kind::Choice(&["", "daily", "weekly", "monthly"]),
    },
    Field {
        name: "day",
        kind: Kind::Text { max: 12 },
    },
    Field {
        name: "at",
        kind: Kind::Text { max: 5 },
    },
];

const SCHEMA: Schema = Schema {
    name: "rules_from_words",
    fields: &[Field {
        name: "rules",
        kind: Kind::Rows {
            max: MAX_RULES,
            fields: ROW,
        },
    }],
};

const ASKED: &str = "You turn one person's sentence about their email into filter rules. A rule \
    is either `keep`: mail from this sender is never filtered away, with sender an address such \
    as shop@example.com or a whole domain written @example.com (leave the other fields empty); \
    or `digest`: matching mail is held and delivered together, with name a short title, query a \
    search such as from:news@example.com or subject:newsletter or list:weekly.example.org, \
    cadence daily, weekly or monthly, day a weekday name such as saturday for weekly or a day \
    from 1 to 28 for monthly (empty for daily), and at a time such as 09:00. Use only what the \
    sentence says. If it asks for nothing you can write, answer with no rules.";

fn text<'a>(row: &'a Map<String, Value>, field: &str) -> &'a str {
    row.get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

fn read(answer: &Map<String, Value>) -> Result<Vec<Proposed>, AiError> {
    let refused = |what: &str| AiError::Malformed(what.to_owned());
    let rows = answer
        .get("rules")
        .and_then(Value::as_array)
        .ok_or_else(|| refused("no rules"))?;
    let mut proposed = Vec::new();
    for row in rows {
        let row = row
            .as_object()
            .ok_or_else(|| refused("a rule that is not a row"))?;
        match text(row, "kind") {
            "keep" => {
                let entry = text(row, "sender");
                never_entry(entry).ok_or_else(|| refused("a sender that is not an address"))?;
                proposed.push(Proposed::Keep(entry.to_owned()));
            }
            "digest" => {
                let day = text(row, "day");
                let day = match (text(row, "cadence"), day) {
                    (_, "") => None,
                    ("monthly", number) => Some(toml::Value::Integer(
                        number
                            .parse()
                            .map_err(|_| refused("a day that is not a number"))?,
                    )),
                    (_, name) => Some(toml::Value::String(name.to_ascii_lowercase())),
                };
                let rule = DigestRule {
                    name: text(row, "name").to_owned(),
                    queries: vec![text(row, "query").to_owned()],
                    cadence: text(row, "cadence").to_owned(),
                    day,
                    at: text(row, "at").to_owned(),
                    ..DigestRule::default()
                };
                if rule.name.is_empty() || rule.queries[0].is_empty() || rule.due().is_err() {
                    return Err(refused("a digest the loader refuses"));
                }
                proposed.push(Proposed::Digest(rule));
            }
            _ => return Err(refused("a rule of no kind")),
        }
    }
    Ok(proposed)
}

#[cfg(test)]
mod tests {
    use postio_config::ModelEndpoint;

    use super::*;
    use crate::Client;
    use crate::fake::{FakeRuntime, Reply};

    fn asked(content: &str) -> (Result<Vec<Proposed>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(content));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        let rules = RulesFromWords::new(Arc::new(client))
            .propose("keep order confirmations from shop.example.com, digest their newsletters");
        (rules, runtime)
    }

    const BOTH: &str = r#"{"rules":[
        {"kind":"keep","sender":"@shop.example.com","name":"","query":"","cadence":"","day":"","at":""},
        {"kind":"digest","sender":"","name":"Shop news","query":"from:news@shop.example.com",
         "cadence":"weekly","day":"Saturday","at":"09:00"}]}"#;

    #[test]
    fn a_sentence_becomes_the_rules_the_loader_reads() {
        let (rules, _) = asked(BOTH);
        let rules = rules.expect("rules");

        assert_eq!(rules[0], Proposed::Keep("@shop.example.com".to_owned()));
        let Proposed::Digest(digest) = &rules[1] else {
            panic!("a digest, got {:?}", rules[1]);
        };
        assert_eq!(digest.name, "Shop news");
        assert_eq!(digest.queries, ["from:news@shop.example.com"]);
        assert!(digest.due().is_ok());
    }

    #[test]
    fn a_monthly_day_is_a_number() {
        let (rules, _) = asked(
            r#"{"rules":[{"kind":"digest","sender":"","name":"Bills","query":"from:bills@example.com",
                "cadence":"monthly","day":"3","at":"08:30"}]}"#,
        );
        let Proposed::Digest(digest) = &rules.expect("rules")[0] else {
            panic!("a digest");
        };

        assert!(digest.due().is_ok());
    }

    #[test]
    fn nothing_to_write_is_no_rules() {
        assert_eq!(asked(r#"{"rules":[]}"#).0, Ok(Vec::new()));
    }

    #[test]
    fn one_rule_the_loader_refuses_discards_the_whole_answer() {
        for refused in [
            r#"{"kind":"keep","sender":"not an address","name":"","query":"","cadence":"","day":"","at":""}"#,
            r#"{"kind":"digest","sender":"","name":"","query":"from:a@example.com","cadence":"daily","day":"","at":"09:00"}"#,
            r#"{"kind":"digest","sender":"","name":"News","query":"from:a@example.com","cadence":"weekly","day":"someday","at":"09:00"}"#,
            r#"{"kind":"digest","sender":"","name":"News","query":"from:a@example.com","cadence":"daily","day":"","at":"late"}"#,
            r#"{"kind":"digest","sender":"","name":"News","query":"from:a@example.com","cadence":"monthly","day":"31","at":"09:00"}"#,
        ] {
            let keep = r#"{"kind":"keep","sender":"a@example.com","name":"","query":"","cadence":"","day":"","at":""}"#;
            let (rules, _) = asked(&format!(r#"{{"rules":[{keep},{refused}]}}"#));

            assert!(matches!(rules, Err(AiError::Malformed(_))), "{refused}");
        }
    }

    #[test]
    fn an_answer_off_the_schema_is_not_believed() {
        for content in [
            r#"{"rules":[{"kind":"delete","sender":"","name":"","query":"","cadence":"","day":"","at":""}]}"#,
            r#"{"rules":"keep everything"}"#,
            r#"{"keep":"a@example.com"}"#,
        ] {
            assert!(asked(content).0.is_err(), "{content}");
        }
    }

    #[test]
    fn the_request_holds_the_words_and_the_vocabulary_and_nothing_else() {
        let (_, runtime) = asked(r#"{"rules":[]}"#);
        let request = &runtime.requests()[0];

        let data = request.data();
        assert!(
            data.contains("keep order confirmations from shop.example.com"),
            "{data}"
        );
        assert_eq!(data.matches("shop.example.com").count(), 1, "{data}");
        let instructions = request.body["messages"][0]["content"].as_str().unwrap();
        assert!(
            instructions.contains("from:news@example.com"),
            "{instructions}"
        );
        assert!(request.body.get("tools").is_none());
    }
}

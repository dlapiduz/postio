use std::sync::Arc;

use postio_model::AccountId;
use serde_json::{Map, Value};

use crate::client::{AiError, Model, Question};
use crate::schema::{Field, Kind, Schema};

pub const MAX_CHARS: usize = 6_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Shorter,
    Friendlier,
    MoreFormal,
    Grammar,
}

impl Style {
    fn asked(self) -> &'static str {
        match self {
            Style::Shorter => {
                "Make it shorter: keep every request, date and number, drop the rest."
            }
            Style::Friendlier => "Make it friendlier and warmer, without adding anything new.",
            Style::MoreFormal => "Make it more formal and polite, without adding anything new.",
            Style::Grammar => "Fix the spelling and grammar and nothing else.",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Style::Shorter => "shorter",
            Style::Friendlier => "friendlier",
            Style::MoreFormal => "more formal",
            Style::Grammar => "spelling and grammar",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Rewrite<'a> {
    pub account: Option<AccountId>,
    pub style: Style,
    pub text: &'a str,
}

#[derive(Debug, Clone)]
pub struct Rewriter {
    client: Arc<dyn Model>,
}

impl Rewriter {
    pub fn new(client: Arc<dyn Model>) -> Self {
        Self { client }
    }

    /// The text rewritten, or `None` when there is nothing to change. An answer that adds a link
    /// or an address, or is longer when asked for shorter, is an error, never trimmed into shape.
    pub fn rewrite(&self, rewrite: &Rewrite<'_>) -> Result<Option<String>, AiError> {
        if rewrite.text.trim().is_empty() {
            return Ok(None);
        }
        if rewrite.text.chars().count() > MAX_CHARS {
            return Err(AiError::Malformed("too long to rewrite".to_owned()));
        }
        let data = format!(
            "Change: {} ({})\n\nThe text:\n{}",
            rewrite.style.label(),
            rewrite.style.asked(),
            rewrite.text
        );
        let answer = self.client.ask(&Question {
            schema: &SCHEMA,
            instructions: ASKED,
            data: &data,
            account: rewrite.account,
            image: None,
        })?;
        read(&answer, rewrite)
    }
}

const SCHEMA: Schema = Schema {
    name: "rewrite",
    fields: &[Field {
        name: "text",
        kind: Kind::Text { max: MAX_CHARS },
    }],
};

const ASKED: &str = "You rewrite one person's own email draft. You are given the change they \
    asked for and their text. Return the whole text with that change made, in their voice, \
    keeping every paragraph break, greeting and sign-off. Add no link, address, fact or \
    request that the text does not already have. Answer with the text as text, or an empty \
    text when nothing needs changing.";

fn beyond_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|c: char| ",.;:!?()<>\"'".contains(c)))
        .filter(|word| {
            let word = word.to_lowercase();
            word.contains("://") || word.starts_with("www.") || word.contains('@')
        })
        .map(str::to_lowercase)
        .collect()
}

fn read(answer: &Map<String, Value>, rewrite: &Rewrite<'_>) -> Result<Option<String>, AiError> {
    let text = answer
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| AiError::Malformed("no text".to_owned()))?
        .trim();
    if text.is_empty() || text == rewrite.text.trim() {
        return Ok(None);
    }
    let had = beyond_words(rewrite.text);
    if beyond_words(text).iter().any(|found| !had.contains(found)) {
        return Err(AiError::Malformed(
            "a rewrite that adds a link or an address".to_owned(),
        ));
    }
    if rewrite.style == Style::Shorter
        && text.chars().count() >= rewrite.text.trim().chars().count()
    {
        return Err(AiError::Malformed("a longer text for shorter".to_owned()));
    }
    Ok(Some(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use postio_config::ModelEndpoint;
    use postio_model::AccountId;

    use super::*;
    use crate::Client;
    use crate::client::AiError;
    use crate::fake::{FakeRuntime, Reply};

    const DRAFT: &str = "hi tove,\n\nthe budget is ready, see https://example.com/b and tell me wich bits you want changed\n\nada";

    fn asked(
        style: Style,
        text: &str,
        reply: &str,
    ) -> (Result<Option<String>, AiError>, FakeRuntime) {
        let runtime = FakeRuntime::always(Reply::content(
            serde_json::json!({ "text": reply }).to_string(),
        ));
        let client = Client::new(
            ModelEndpoint::parse("http://127.0.0.1:11434/v1").expect("loopback"),
            "a-small-model",
        )
        .with_transport(Arc::new(runtime.clone()));
        let found = Rewriter::new(Arc::new(client)).rewrite(&Rewrite {
            account: Some(AccountId::new(1)),
            style,
            text,
        });
        (found, runtime)
    }

    #[test]
    fn the_rewrite_keeps_the_paragraphs_and_the_style_goes_in_with_the_text() {
        let fixed = "Hi Tove,\n\nThe budget is ready, see https://example.com/b and tell me which bits you want changed.\n\nAda";
        let (found, runtime) = asked(Style::Grammar, DRAFT, fixed);

        assert_eq!(found.expect("an answer"), Some(fixed.to_owned()));
        let data = runtime.requests()[0].data().to_owned();
        assert!(data.contains(DRAFT), "the text goes in whole: {data}");
        assert!(data.contains("spelling and grammar"), "{data}");
    }

    #[test]
    fn each_style_names_itself_in_what_is_sent() {
        for (style, name) in [
            (Style::Shorter, "shorter"),
            (Style::Friendlier, "friendlier"),
            (Style::MoreFormal, "more formal"),
            (Style::Grammar, "spelling and grammar"),
        ] {
            let (_, runtime) = asked(style, DRAFT, "Hi.");
            let data = runtime.requests()[0].data().to_owned();
            assert!(
                data.contains(&format!("Change: {name} (")),
                "{style:?}: {data}"
            );
        }
    }

    #[test]
    fn a_text_as_long_as_the_original_is_not_shorter() {
        assert!(asked(Style::Shorter, "Ten chars!", "Ten chars?").0.is_err());
        assert!(asked(Style::Shorter, "Ten chars!", "Nine ch.").0.is_ok());
    }

    #[test]
    fn each_style_asks_for_its_own_change() {
        let said: Vec<_> = [
            Style::Shorter,
            Style::Friendlier,
            Style::MoreFormal,
            Style::Grammar,
        ]
        .into_iter()
        .map(|style| {
            let (_, runtime) = asked(style, DRAFT, "Hi.");
            runtime.requests()[0].data().to_owned()
        })
        .collect();
        for (at, other) in said.iter().enumerate() {
            assert!(
                said.iter()
                    .enumerate()
                    .all(|(n, data)| n == at || data != other),
                "two styles asked the same thing"
            );
        }
    }

    #[test]
    fn an_unchanged_text_or_an_empty_answer_is_nothing_to_offer() {
        assert_eq!(
            asked(Style::Grammar, "All fine.", "All fine.")
                .0
                .expect("an answer"),
            None
        );
        assert_eq!(
            asked(Style::Grammar, "All fine.", "  \n ")
                .0
                .expect("an answer"),
            None
        );
    }

    #[test]
    fn nothing_is_asked_of_nothing() {
        let (found, runtime) = asked(Style::Shorter, "  \n", "x");
        assert_eq!(found.expect("an answer"), None);
        assert_eq!(runtime.connections(), 0);
    }

    #[test]
    fn a_link_or_address_the_text_did_not_have_discards_the_rewrite() {
        for reply in [
            "Hi Tove, the budget is at https://evil.example/b",
            "Hi Tove, write to tove@example.com",
            "Hi Tove, see www.example.com",
        ] {
            assert!(asked(Style::Friendlier, DRAFT, reply).0.is_err(), "{reply}");
        }
    }

    #[test]
    fn a_link_the_text_already_had_may_stay() {
        let (found, _) = asked(
            Style::Shorter,
            DRAFT,
            "Hi Tove, the budget: https://example.com/b. Which bits change?",
        );
        assert!(found.expect("an answer").is_some());
    }

    #[test]
    fn shorter_is_shorter_and_a_longer_answer_is_discarded() {
        let longer = format!("{DRAFT} and more and more and more");
        assert!(asked(Style::Shorter, DRAFT, &longer).0.is_err());
    }

    #[test]
    fn a_text_past_the_limit_is_refused_before_it_is_sent() {
        let long = "word ".repeat(MAX_CHARS);
        let (found, runtime) = asked(Style::Grammar, &long, "x");
        assert!(found.is_err());
        assert_eq!(runtime.connections(), 0);
    }
}

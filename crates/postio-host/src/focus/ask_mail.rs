use std::sync::Arc;

use postio_ai::{Answerer, ThreadSource};
use postio_client::protocol::{AskedMail, AskedStatement};
use postio_config::ModelFeature;
use postio_model::listing::StoreError;
use postio_search::results::ConversationOrder;

use super::thread_summary::read_all;
use crate::Inner;

const TOP: u32 = 5;
const SKIPPED: [&str; 14] = [
    "what", "when", "where", "which", "who", "whom", "whose", "does", "did", "have", "with",
    "that", "this", "there",
];

pub(crate) async fn ask_mail(inner: &Inner, question: String) -> Result<AskedMail, StoreError> {
    let Some(config) = inner.wiring.focus.config() else {
        return Ok(AskedMail::Off);
    };
    let models = inner
        .focus
        .lock()
        .expect("never poisoned")
        .as_ref()
        .map(|focus| Arc::clone(&focus.models));
    let Some(client) = models.and_then(|models| models.client(&config, ModelFeature::AskMail))
    else {
        return Ok(AskedMail::Off);
    };
    let words = content_words(&question);
    let today = jiff::ZonedDateTime::now().date();
    let query = postio_search::parse(&words, today);
    let found = inner
        .conversations(
            postio_model::AccountScope::Unified,
            &query,
            ConversationOrder::BestMatch,
            0,
            TOP,
        )
        .await;
    let ids: Vec<_> = found
        .map(|found| found.hits.iter().map(|hit| hit.best).collect())
        .unwrap_or_default();
    let reads = {
        let reader = inner.wiring.database.read().await?;
        read_all(&reader, &ids, &[]).await?
    };
    if reads.is_empty() {
        return Ok(AskedMail::Nothing);
    }
    let answerer = Answerer::new(client);
    let asked = question.clone();
    let (kept, senders) = tokio::task::spawn_blocking(move || {
        let borrowed: Vec<ThreadSource<'_>> = reads
            .iter()
            .map(|read| ThreadSource {
                message: read.message,
                account: read.account,
                sender: &read.sender,
                sent: read.sent,
                text: &read.text,
                from_me: false,
            })
            .collect();
        let senders: Vec<String> = reads.iter().map(|read| read.sender.clone()).collect();
        (answerer.answer(&asked, &borrowed), senders)
    })
    .await
    .unwrap_or_else(|_| (Err(postio_ai::AiError::Down), Vec::new()));
    let statements: Vec<AskedStatement> = kept
        .unwrap_or_default()
        .into_iter()
        .map(|statement| AskedStatement {
            number: statement.reference.number,
            message: statement.reference.message,
            sender: senders
                .get(statement.reference.number.saturating_sub(1) as usize)
                .cloned()
                .unwrap_or_default(),
            text: statement.text,
            excerpt: statement.reference.excerpt,
        })
        .collect();
    tracing::debug!(
        sources = ids.len(),
        kept = statements.len(),
        "Focus answered a question"
    );
    Ok(if statements.is_empty() {
        AskedMail::Nothing
    } else {
        AskedMail::Answered(statements)
    })
}

fn content_words(question: &str) -> String {
    let words: Vec<&str> = question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| {
            word.chars().count() >= 4 && !SKIPPED.contains(&word.to_lowercase().as_str())
        })
        .collect();
    if words.is_empty() {
        question.trim_end_matches('?').to_owned()
    } else {
        words.join(" ")
    }
}

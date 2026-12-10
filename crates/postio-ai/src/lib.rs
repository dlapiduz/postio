//! The client for the model a person runs on this computer: loopback or a local socket only, flat
//! schemas checked on the way back, message text fenced as data, every connection logged.
//!
//! POSTIO-CONSENT: a connection is made only to the endpoint the person
//! wrote in `[focus.model]`, only on this computer, and only for a feature
//! whose switch in that section is on. With no section, no client exists
//! and nothing connects anywhere.

mod answer;
mod attachment_summary;
mod client;
mod command_suggestion;
mod composing;
mod contact_from_signature;
pub mod evaluation;
mod event_from_prose;
#[cfg(any(test, feature = "test-support"))]
pub mod fake;
mod filing;
mod follow_up;
mod gist;
mod image_description;
mod like_this;
mod needs_action;
mod order_reader;
mod pressing;
mod query_suggestion;
mod reply_suggester;
mod rewriter;
mod rules_from_words;
mod scam;
mod schema;
mod short_replies;
mod summary;
mod system;
mod thread_summary;
mod translate;
mod transport;

pub use answer::{ANSWER_KINDS, Answerer};
pub use attachment_summary::{AttachmentSummariser, MAX_PASSAGES, PASSAGE_CHARS, Passage};
pub use client::{AiError, Client, Embedder, Embedding, Image, Model, Question, RETRY_AFTER};
pub use command_suggestion::{CommandSuggester, ProposedCommand, Verb};
pub use composing::{Check, Composing, Written};
pub use contact_from_signature::{ContactFromSignature, ProposedDetails};
pub use event_from_prose::{EventFromProse, ProposedEvent};
pub use filing::FilingModel;
pub use follow_up::{FollowUps, WAIT as FOLLOW_UP_WAIT, is_due as follow_up_is_due};
pub use gist::{Gist, Gists, LONG as GIST_LONG, MAX_CHARS as GIST_MAX_CHARS};
pub use image_description::ImageDescriber;
pub use like_this::{Candidate, Example, LikeThis, MAX_CANDIDATES};
pub use needs_action::NeedsActionModel;
pub use order_reader::{OrderMail, OrderReader, OrderReading, Said};
pub use pressing::{Pressed, Pressing, Ranked, Why};
pub use query_suggestion::{QuerySuggester, Vocabulary};
pub use reply_suggester::{MAX_PARAGRAPHS, ReplySuggester, Thread};
pub use rewriter::{Rewrite, Rewriter, Style};
pub use rules_from_words::{MAX_RULES, Proposed, RulesFromWords};
pub use scam::ScamWarnings;
pub use schema::{Field, Kind, Schema, SchemaError};
pub use short_replies::{Message, ShortReplies};
pub use summary::{MAX_SOURCES, SOURCE_CHARS, Source, Summariser, resolve};
pub use system::{System, SystemEmbedder, SystemEmbedding, SystemModel, SystemRefusal};
pub use thread_summary::{THREAD_CHARS, ThreadSource, ThreadSummariser};
pub use translate::{Translation, Translator, Untranslated, translate, translate_reply};
pub use transport::{LocalTransport, Stream, TIMEOUT, Transport};

#[cfg(test)]
mod manifest {
    //! Cargo unifies features workspace-wide, so the resolved graph shows io-http's TLS however
    //! this crate asks for it; this reads what it asks for.

    fn manifest() -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    #[test]
    fn io_http_is_taken_for_its_framing_and_nothing_that_reaches_another_machine() {
        let manifest = manifest();
        let line = manifest
            .lines()
            .find(|line| line.trim_start().starts_with("io-http ="))
            .expect("postio-ai frames HTTP with io-http");
        assert!(line.contains("default-features = false"), "{line}");
        assert!(line.contains(r#"features = ["std"]"#), "{line}");
        for other in [
            "pimalaya-stream",
            "rustls",
            "native-tls",
            "reqwest",
            "hyper",
            "ureq",
        ] {
            assert!(
                !manifest.contains(&format!("\n{other} =")),
                "postio-ai must not depend on `{other}`"
            );
        }
    }
}

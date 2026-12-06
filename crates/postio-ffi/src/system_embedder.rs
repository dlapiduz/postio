use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EmbeddingFfi {
    pub values: Vec<f32>,
    pub model: String,
}

/// `embed` blocks its caller, a Rust thread off the runtime. `None` means the system has no model
/// for this text's language. `family` is the prefix every model id it gives shares
/// (`macos27-sentence-`): vectors of the family are kept, any other are recomputed.
#[uniffi::export(with_foreign)]
pub trait SystemEmbedderFfi: Send + Sync {
    fn embed(&self, text: String) -> Option<EmbeddingFfi>;

    fn family(&self) -> String;
}

pub(crate) struct Provided(pub(crate) Arc<dyn SystemEmbedderFfi>);

impl std::fmt::Debug for Provided {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Provided")
    }
}

impl postio_ai::SystemEmbedding for Provided {
    fn embed(&self, text: &str) -> Option<postio_ai::Embedding> {
        self.0
            .embed(text.to_owned())
            .map(|embedding| postio_ai::Embedding {
                vector: embedding.values,
                model: embedding.model,
            })
    }

    fn family(&self) -> String {
        self.0.family()
    }
}

#[cfg(test)]
mod tests {
    use postio_ai::{AiError, Embedder, SystemEmbedder};

    use super::*;

    struct Swiftish;

    impl SystemEmbedderFfi for Swiftish {
        fn embed(&self, text: String) -> Option<EmbeddingFfi> {
            (text != "καλημέρα").then(|| EmbeddingFfi {
                values: vec![0.5, -1.0],
                model: "macos27-sentence-english".to_owned(),
            })
        }

        fn family(&self) -> String {
            "macos27-sentence-".to_owned()
        }
    }

    #[test]
    fn what_swift_embeds_reaches_the_embedder_and_no_model_is_a_decline() {
        let embedder = SystemEmbedder(Arc::new(Provided(Arc::new(Swiftish))));
        let made = embedder.embed("Good morning", None).expect("a vector");
        assert_eq!(made.vector, vec![0.5, -1.0]);
        assert_eq!(made.model, "macos27-sentence-english");
        assert_eq!(embedder.embed("καλημέρα", None), Err(AiError::Declined));
        assert_eq!(embedder.family().as_deref(), Some("macos27-sentence-"));
    }
}

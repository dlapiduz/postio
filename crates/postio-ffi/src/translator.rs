use std::sync::Arc;

/// Each method blocks its caller, a Rust thread off the runtime, while the Mac works. None of
/// them may start a download: a pair that is not installed answers `installed` false.
#[uniffi::export(with_foreign)]
pub trait TranslatorFfi: Send + Sync {
    fn language_of(&self, text: String) -> Option<String>;

    fn installed(&self, from: String, to: String) -> bool;

    fn translate(&self, text: String, from: String, to: String) -> Option<String>;
}

pub(crate) struct Provided(pub(crate) Arc<dyn TranslatorFfi>);

impl std::fmt::Debug for Provided {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Provided")
    }
}

impl postio_ai::Translator for Provided {
    fn language_of(&self, text: &str) -> Option<String> {
        self.0.language_of(text.to_owned())
    }

    fn installed(&self, from: &str, to: &str) -> bool {
        self.0.installed(from.to_owned(), to.to_owned())
    }

    fn translate(&self, text: &str, from: &str, to: &str) -> Option<String> {
        self.0
            .translate(text.to_owned(), from.to_owned(), to.to_owned())
    }
}

/// What "Translate" on a message came to. The text is plain: the app draws it, marked, beside the
/// original, which is never changed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TranslationFfi {
    Translated {
        text: String,
        from: String,
        to: String,
    },
    SameLanguage,
    UnknownLanguage,
    NotInstalled {
        from: String,
        to: String,
    },
    Failed,
    Unavailable,
}

impl From<Result<postio_ai::Translation, postio_ai::Untranslated>> for TranslationFfi {
    fn from(result: Result<postio_ai::Translation, postio_ai::Untranslated>) -> Self {
        match result {
            Ok(postio_ai::Translation { text, from, to }) => Self::Translated { text, from, to },
            Err(postio_ai::Untranslated::SameLanguage) => Self::SameLanguage,
            Err(postio_ai::Untranslated::UnknownLanguage) => Self::UnknownLanguage,
            Err(postio_ai::Untranslated::NotInstalled { from, to }) => {
                Self::NotInstalled { from, to }
            }
            Err(postio_ai::Untranslated::Failed) => Self::Failed,
        }
    }
}

/// What to say when "Translate" drew nothing. `None` for a translation, and for a pair that is not
/// installed: there macOS's own sheet asks.
#[uniffi::export]
pub fn translation_refusal(shown: TranslationFfi) -> Option<String> {
    use postio_ui::translation;
    let said = match shown {
        TranslationFfi::Translated { .. } | TranslationFfi::NotInstalled { .. } => return None,
        TranslationFfi::SameLanguage => translation::SAME_LANGUAGE,
        TranslationFfi::UnknownLanguage => translation::UNKNOWN_LANGUAGE,
        TranslationFfi::Failed => translation::FAILED,
        TranslationFfi::Unavailable => translation::UNAVAILABLE,
    };
    Some(said.to_owned())
}

/// A translated document's own words: the line that marks it, and the verb that takes the place
/// of `replaces` in the action row while it shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TranslatedWordsFfi {
    pub note: String,
    pub verb: crate::FocusVerbFfi,
    pub replaces: String,
}

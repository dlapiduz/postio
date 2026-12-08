use std::fmt;

/// The operating system's translation, as the app provides it. Every method blocks, and none of
/// them downloads anything: a pair that is not installed is the person's to install, on a gesture.
/// Languages are BCP 47 tags.
pub trait Translator: Send + Sync + fmt::Debug {
    fn language_of(&self, text: &str) -> Option<String>;

    fn installed(&self, from: &str, to: &str) -> bool;

    fn translate(&self, text: &str, from: &str, to: &str) -> Option<String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub text: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Untranslated {
    UnknownLanguage,
    SameLanguage,
    NotInstalled { from: String, to: String },
    Failed,
}

/// `text` in `into`, or why not. The caller shows it as plain text and keeps the original.
pub fn translate(
    translator: &dyn Translator,
    text: &str,
    into: &str,
) -> Result<Translation, Untranslated> {
    let from = translator
        .language_of(text)
        .ok_or(Untranslated::UnknownLanguage)?;
    if primary(&from) == primary(into) {
        return Err(Untranslated::SameLanguage);
    }
    if !translator.installed(&from, into) {
        return Err(Untranslated::NotInstalled {
            from,
            to: into.to_owned(),
        });
    }
    let translated = translator
        .translate(text, &from, into)
        .ok_or(Untranslated::Failed)?;
    Ok(Translation {
        text: translated,
        from,
        to: into.to_owned(),
    })
}

/// `draft` in the language of `answering`, the message it replies to.
pub fn translate_reply(
    translator: &dyn Translator,
    draft: &str,
    answering: &str,
) -> Result<Translation, Untranslated> {
    let into = translator
        .language_of(answering)
        .ok_or(Untranslated::UnknownLanguage)?;
    translate(translator, draft, &into)
}

fn primary(tag: &str) -> &str {
    tag.split(['-', '_']).next().unwrap_or(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Fake {
        language: Option<&'static str>,
        installed: bool,
        says: Option<&'static str>,
    }

    impl Translator for Fake {
        fn language_of(&self, _: &str) -> Option<String> {
            self.language.map(str::to_owned)
        }

        fn installed(&self, _: &str, _: &str) -> bool {
            self.installed
        }

        fn translate(&self, _: &str, _: &str, _: &str) -> Option<String> {
            self.says.map(str::to_owned)
        }
    }

    fn german(installed: bool) -> Fake {
        Fake {
            language: Some("de"),
            installed,
            says: Some("Hello, the invoice is attached."),
        }
    }

    #[test]
    fn a_message_in_another_language_comes_back_with_both_languages_named() {
        let got = translate(&german(true), "Hallo, die Rechnung ist angehängt.", "en-GB");
        assert_eq!(
            got,
            Ok(Translation {
                text: "Hello, the invoice is attached.".to_owned(),
                from: "de".to_owned(),
                to: "en-GB".to_owned(),
            })
        );
    }

    #[test]
    fn a_pair_that_is_not_installed_is_reported_and_nothing_is_translated() {
        let got = translate(&german(false), "Hallo", "en");
        assert_eq!(
            got,
            Err(Untranslated::NotInstalled {
                from: "de".to_owned(),
                to: "en".to_owned()
            })
        );
    }

    #[derive(Debug)]
    struct GermanThread;

    impl Translator for GermanThread {
        fn language_of(&self, text: &str) -> Option<String> {
            if text.contains("Rechnung") || text.contains("Danke") {
                Some("de-DE".to_owned())
            } else if text.contains("Thanks") {
                Some("en".to_owned())
            } else {
                None
            }
        }

        fn installed(&self, _: &str, _: &str) -> bool {
            true
        }

        fn translate(&self, text: &str, from: &str, to: &str) -> Option<String> {
            (text == "Thanks, it is paid." && from == "en" && to == "de-DE")
                .then(|| "Danke, sie ist bezahlt.".to_owned())
        }
    }

    const ANSWERING: &str = "Hallo, die Rechnung ist angehängt.";

    #[test]
    fn a_reply_is_translated_into_the_language_of_the_message_it_answers() {
        assert_eq!(
            translate_reply(&GermanThread, "Thanks, it is paid.", ANSWERING),
            Ok(Translation {
                text: "Danke, sie ist bezahlt.".to_owned(),
                from: "en".to_owned(),
                to: "de-DE".to_owned(),
            })
        );
    }

    #[test]
    fn a_reply_already_in_the_threads_language_is_left_alone() {
        assert_eq!(
            translate_reply(&GermanThread, "Danke, bezahlt.", ANSWERING),
            Err(Untranslated::SameLanguage)
        );
    }

    #[test]
    fn a_thread_whose_language_cannot_be_told_gives_the_reply_nowhere_to_go() {
        assert_eq!(
            translate_reply(&GermanThread, "Thanks, it is paid.", "ok"),
            Err(Untranslated::UnknownLanguage)
        );
    }

    #[test]
    fn the_persons_own_language_is_left_alone_whatever_the_region() {
        let english = Fake {
            language: Some("en-US"),
            ..german(true)
        };
        assert_eq!(
            translate(&english, "Hello", "en-GB"),
            Err(Untranslated::SameLanguage)
        );
    }

    #[test]
    fn a_text_whose_language_cannot_be_told_or_that_will_not_translate_is_said_so() {
        let unknown = Fake {
            language: None,
            ..german(true)
        };
        assert_eq!(
            translate(&unknown, "ok", "en"),
            Err(Untranslated::UnknownLanguage)
        );
        let refused = Fake {
            says: None,
            ..german(true)
        };
        assert_eq!(
            translate(&refused, "Hallo", "en"),
            Err(Untranslated::Failed)
        );
    }
}

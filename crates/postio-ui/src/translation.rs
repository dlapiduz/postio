use postio_core::CommandId;

pub const TRANSLATED_NOTE: &str = "Translated on this computer";

pub const SAME_LANGUAGE: &str = "This message is already in your language";
pub const UNKNOWN_LANGUAGE: &str = "Postio can\u{2019}t tell what language this message is in";
pub const FAILED: &str = "This message couldn\u{2019}t be translated";
pub const UNAVAILABLE: &str = "Translation isn\u{2019}t available here";

pub fn translated_note(keymap: &postio_core::Keymap) -> String {
    format!(
        "Translated on {}",
        crate::contacts_view::this_computer(keymap)
    )
}

/// What the open message's Translate button says and does.
#[derive(Debug, PartialEq, Eq)]
pub struct TranslateButton {
    pub label: &'static str,
    pub command: CommandId,
}

/// While the words are translated the button is the way back, and runs what Esc runs.
pub fn translate_button(translated: bool) -> TranslateButton {
    if translated {
        TranslateButton {
            label: "Original",
            command: CommandId::Back,
        }
    } else {
        TranslateButton {
            label: "Translate",
            command: CommandId::TranslateMessage,
        }
    }
}

/// The person's language as a BCP 47 tag, `en` when the locale names none.
pub fn language_from_environment(var: impl Fn(&str) -> Option<String>) -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(var)
        .map(|value| {
            let language = value.split(['.', '@']).next().unwrap_or_default();
            language.replace('_', "-")
        })
        .find(|tag| !tag.is_empty() && tag != "C" && tag != "POSIX")
        .unwrap_or_else(|| "en".to_owned())
}

#[cfg(test)]
mod language_tests {
    use super::language_from_environment;

    fn from(pairs: &'static [(&str, &str)]) -> String {
        language_from_environment(|name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn the_locale_becomes_a_language_tag() {
        assert_eq!(from(&[("LANG", "de_DE.UTF-8")]), "de-DE");
        assert_eq!(from(&[("LC_ALL", "C"), ("LANG", "fr_CA@euro")]), "fr-CA");
        assert_eq!(from(&[]), "en");
        assert_eq!(from(&[("LANG", "POSIX")]), "en");
    }
}

#[cfg(test)]
mod button_tests {
    use super::*;

    #[test]
    fn the_note_names_the_machine_the_way_the_rest_of_the_app_does() {
        use postio_config::paths::Platform;
        let on = |platform| {
            let keys = postio_config::KeyBindings::default();
            translated_note(&postio_core::Keymap::resolve_on(&keys, platform))
        };
        assert_eq!(on(Platform::Apple), "Translated on this Mac");
        assert_eq!(on(Platform::Freedesktop), TRANSLATED_NOTE);
    }

    #[test]
    fn the_button_offers_the_original_while_translated_and_esc_is_its_command() {
        assert_eq!(
            translate_button(false),
            TranslateButton {
                label: "Translate",
                command: CommandId::TranslateMessage
            }
        );
        assert_eq!(
            translate_button(true),
            TranslateButton {
                label: "Original",
                command: CommandId::Back
            }
        );
    }
}

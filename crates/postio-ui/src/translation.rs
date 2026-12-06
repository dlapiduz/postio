//! The words that mark a message as translated, one for every frontend.

/// Said where the translation is drawn; `Esc` shows the original.
pub const TRANSLATED_NOTE: &str = "Translated on this computer";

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

use std::sync::LazyLock;

use serde::Deserialize;

static SHIPPED: LazyLock<Coming> = LazyLock::new(|| {
    Coming::parse(include_str!("../data/coming.toml")).expect("data/coming.toml is a coming table")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComingError(String);

impl std::fmt::Display for ComingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "coming table: {}", self.0)
    }
}

impl std::error::Error for ComingError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    subject_words: Vec<String>,
    sender_words: Vec<String>,
}

/// Mail that may carry something dated to attend; the model reads only what this lets through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coming {
    subject: Vec<String>,
    sender: Vec<String>,
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

impl Coming {
    pub fn shipped() -> &'static Coming {
        &SHIPPED
    }

    pub fn parse(text: &str) -> Result<Coming, ComingError> {
        let file: File = toml::from_str(text).map_err(|error| ComingError(error.to_string()))?;
        if file.subject_words.is_empty() {
            return Err(ComingError("`subject_words` cannot be empty".to_owned()));
        }
        let fold = |list: Vec<String>| list.into_iter().map(|word| word.to_lowercase()).collect();
        Ok(Coming {
            subject: fold(file.subject_words),
            sender: fold(file.sender_words),
        })
    }

    pub fn is_candidate(&self, subject: &str, from: &str) -> bool {
        let lowered = subject.to_lowercase();
        let heard: Vec<String> = words(subject).collect();
        let in_subject = self.subject.iter().any(|phrase| {
            if phrase.contains(' ') {
                lowered.contains(phrase.as_str())
            } else {
                heard.iter().any(|word| word == phrase)
            }
        });
        let local = from.split('@').next().unwrap_or_default().to_lowercase();
        in_subject || self.sender.iter().any(|word| local == *word)
    }
}

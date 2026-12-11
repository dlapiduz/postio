use std::fmt;

use serde::Deserialize;

pub const STATUSES: &[&str] = &[
    "ordered",
    "shipped",
    "out-for-delivery",
    "delivered",
    "cancelled",
    "returned",
];

/// A phrase's words, lowercased; `#` stands for an order number, and a leading `^` for the start.
pub type Phrase = Vec<String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub name: String,
    pub status: String,
    pub subject: Vec<Phrase>,
    pub text: Vec<Phrase>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
    pub after: Vec<Phrase>,
    pub min: usize,
    pub max: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub statuses: Vec<Status>,
    pub strips: Vec<Phrase>,
    pub number: Number,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableError {
    /// `None` when the file itself is not a table.
    pub entry: Option<String>,
    pub problem: String,
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.entry {
            Some(entry) => write!(f, "orders table, entry {entry}: {}", self.problem),
            None => write!(f, "orders table: {}", self.problem),
        }
    }
}

impl std::error::Error for TableError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    strip: Vec<String>,
    #[serde(default)]
    status: Vec<toml::Table>,
    number: Option<NumberEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusEntry {
    name: String,
    status: String,
    #[serde(default)]
    subject: Vec<String>,
    #[serde(default)]
    text: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NumberEntry {
    #[serde(default)]
    after: Vec<String>,
    min: usize,
    max: usize,
}

/// A status entry is named by its `name`, or by its position when it has none.
pub fn parse(text: &str) -> Result<Table, TableError> {
    let file: File = toml::from_str(text).map_err(|error| TableError {
        entry: None,
        problem: error.to_string(),
    })?;
    let mut statuses: Vec<Status> = Vec::new();
    for (index, table) in file.status.into_iter().enumerate() {
        let entry = match table.get("name").and_then(toml::Value::as_str) {
            Some(name) => format!("`{name}`"),
            None => format!("#{}", index + 1),
        };
        let fail = |problem: String| TableError {
            entry: Some(entry.clone()),
            problem,
        };
        let raw: StatusEntry = table
            .try_into()
            .map_err(|error: toml::de::Error| fail(error.message().to_owned()))?;
        let one = status(raw).map_err(fail)?;
        if statuses.iter().any(|earlier| earlier.name == one.name) {
            return Err(fail("another entry has this name".to_owned()));
        }
        statuses.push(one);
    }
    let number = file.number.ok_or_else(|| TableError {
        entry: None,
        problem: "it has no [number] section".to_owned(),
    })?;
    let number = number_entry(number).map_err(|problem| TableError {
        entry: Some("number".to_owned()),
        problem,
    })?;
    let strips = phrases(&file.strip)
        .ok()
        .filter(|strips| strips.iter().flatten().all(|word| is_word(word)))
        .ok_or_else(|| TableError {
            entry: Some("strip".to_owned()),
            problem: "a strip is words of letters and digits".to_owned(),
        })?;
    Ok(Table {
        statuses,
        strips,
        number,
    })
}

fn is_word(word: &str) -> bool {
    word.chars().all(|c| c.is_ascii_alphanumeric())
}

fn status(entry: StatusEntry) -> Result<Status, String> {
    if entry.name.trim().is_empty() {
        return Err("its name is empty".to_owned());
    }
    if !STATUSES.contains(&entry.status.as_str()) {
        return Err(format!(
            "status {:?} is not one of {}",
            entry.status,
            STATUSES.join(", ")
        ));
    }
    if entry.subject.is_empty() && entry.text.is_empty() {
        return Err("it has no subject or text phrase".to_owned());
    }
    Ok(Status {
        name: entry.name,
        status: entry.status,
        subject: phrases(&entry.subject)?,
        text: phrases(&entry.text)?,
    })
}

fn number_entry(entry: NumberEntry) -> Result<Number, String> {
    if entry.after.is_empty() {
        return Err("it has no phrase".to_owned());
    }
    if entry.min == 0 || entry.min > entry.max {
        return Err(format!(
            "min {} and max {} are not a range of length from 1",
            entry.min, entry.max
        ));
    }
    let after = phrases(&entry.after)?;
    for phrase in &after {
        let marks = phrase.iter().filter(|word| *word == "#").count();
        let anchored = phrase.first().map(String::as_str) == Some("^");
        if anchored || marks != 1 || phrase.last().map(String::as_str) != Some("#") {
            return Err(format!(
                "phrase {:?} must end with # and have no other",
                phrase.join(" ")
            ));
        }
    }
    Ok(Number {
        after,
        min: entry.min,
        max: entry.max,
    })
}

fn phrases(spelled: &[String]) -> Result<Vec<Phrase>, String> {
    spelled
        .iter()
        .map(|phrase| {
            let words: Vec<String> = phrase.split_whitespace().map(str::to_lowercase).collect();
            let said = words.strip_prefix(&["^".to_owned()]).unwrap_or(&words);
            if !said.is_empty() && said.iter().all(|word| word == "#" || is_word(word)) {
                Ok(words)
            } else {
                Err(format!(
                    "phrase {phrase:?} is not words of letters and digits, or #, after an optional ^"
                ))
            }
        })
        .collect()
}

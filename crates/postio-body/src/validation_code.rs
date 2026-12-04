//! One conservative one-time code from what the reader shows of the newest message.

use postio_model::MessageBody;

use crate::own_text::own_text;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    value: String,
    explicit: bool,
}

/// The single code the visible subject and own text make clear, if any.
pub fn validation_code(subject: Option<&str>, body: &MessageBody) -> Option<String> {
    let own = own_text(body);
    let mut found = subject
        .map(|subject| candidates(subject, true))
        .unwrap_or_default();
    found.extend(candidates(&own, false));

    let mut values: Vec<&str> = found
        .iter()
        .map(|candidate| candidate.value.as_str())
        .collect();
    values.sort_unstable();
    values.dedup();
    if let [only] = values[..] {
        return Some(only.to_owned());
    }
    let explicit: Vec<&str> = found
        .iter()
        .filter(|candidate| candidate.explicit)
        .map(|candidate| candidate.value.as_str())
        .collect();
    let mut explicit: Vec<&str> = explicit.into_iter().collect();
    explicit.sort_unstable();
    explicit.dedup();
    match explicit[..] {
        [only] if values.len() > 1 => Some(only.to_owned()),
        _ => None,
    }
}

fn candidates(text: &str, subject: bool) -> Vec<Candidate> {
    let mut found = Vec::new();
    for (start, end) in tokens(text) {
        let value = &text[start..end];
        let before = &text[..start];
        let after = &text[end..];
        let explicit = labeled_before(before) || labeled_after(after);
        if subject && !explicit {
            continue;
        }
        if in_url_or_address(text, start, end) || hyphenated(text, start, end) {
            continue;
        }
        let context = sentence_context(text, start, end);
        if negative_context(&context) {
            continue;
        }
        let numeric = value.bytes().all(|byte| byte.is_ascii_digit());
        let candidate = if numeric {
            (4..=8).contains(&value.len()) && (explicit || code_context(&context))
        } else {
            (4..=12).contains(&value.len())
                && value.bytes().any(|byte| byte.is_ascii_alphabetic())
                && value.bytes().any(|byte| byte.is_ascii_digit())
                && explicit
        };
        if candidate {
            found.push(Candidate {
                value: value.to_owned(),
                explicit,
            });
        }
    }
    found
}

fn tokens(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_alphanumeric() {
            at += 1;
            continue;
        }
        let start = at;
        while at < bytes.len() && bytes[at].is_ascii_alphanumeric() {
            at += 1;
        }
        tokens.push((start, at));
    }
    tokens
}

fn hyphenated(text: &str, start: usize, end: usize) -> bool {
    let bytes = text.as_bytes();
    (start > 0 && bytes[start - 1] == b'-') || (end < bytes.len() && bytes[end] == b'-')
}

fn in_url_or_address(text: &str, start: usize, end: usize) -> bool {
    let word_start = text[..start]
        .rfind(char::is_whitespace)
        .map_or(0, |at| at + 1);
    let word_end = text[end..]
        .find(char::is_whitespace)
        .map_or(text.len(), |at| end + at);
    let word = &text[word_start..word_end];
    word.contains("://") || word.starts_with("www.") || word.contains('@')
}

fn sentence_context(text: &str, start: usize, end: usize) -> String {
    let before = text[..start]
        .rfind(['.', '!', '?', '\n'])
        .map_or(0, |at| at + 1);
    let after = text[end..]
        .find(['.', '!', '?', '\n'])
        .map_or(text.len(), |at| end + at);
    text[before..after].to_lowercase()
}

fn code_context(context: &str) -> bool {
    [
        "verification",
        "verify",
        "sign-in",
        "signin",
        "sign in",
        "signing in",
        "log-in",
        "login",
        "log in",
        "security",
        "one-time",
        "one time",
        "passcode",
        "password",
        "otp",
        "code",
        "pin",
    ]
    .iter()
    .any(|word| contains_phrase(context, word))
}

fn negative_context(context: &str) -> bool {
    [
        "order",
        "tracking",
        "invoice",
        "account",
        "price",
        "total",
        "amount",
        "phone",
        "tel",
        "zip",
        "postal",
        "reference",
        "ref",
        "promo",
        "discount",
        "deal",
        "payment",
        "confirmation number",
    ]
    .iter()
    .any(|word| contains_phrase(context, word))
}

fn contains_phrase(text: &str, phrase: &str) -> bool {
    let mut from = 0;
    while let Some(found) = text[from..].find(phrase) {
        let start = from + found;
        let end = start + phrase.len();
        let before_ok = start == 0 || !text[..start].ends_with(|c: char| c.is_ascii_alphanumeric());
        let after_ok =
            end == text.len() || !text[end..].starts_with(|c: char| c.is_ascii_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        from = end;
    }
    false
}

fn labeled_before(before: &str) -> bool {
    let trimmed = before.trim_end();
    let trimmed = trimmed.trim_end_matches([':', '=', '-', ' ']).trim_end();
    let trimmed = match trimmed.strip_suffix("is") {
        Some(head) if head.is_empty() || head.ends_with(char::is_whitespace) => head.trim_end(),
        _ => trimmed,
    };
    ends_with_label(trimmed)
}

fn labeled_after(after: &str) -> bool {
    let after = after.trim_start();
    let after = after.trim_start_matches([':', '=', '-', ' ']).trim_start();
    let lower = after.to_lowercase();
    for prefix in ["is your ", "is the ", "is "] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return starts_with_label(rest);
        }
    }
    false
}

fn ends_with_label(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["code", "passcode", "password", "pin", "otp"]
        .iter()
        .any(|label| {
            lower.strip_suffix(label).is_some_and(|head| {
                head.is_empty() || !head.ends_with(|c: char| c.is_ascii_alphanumeric())
            })
        })
}

fn starts_with_label(text: &str) -> bool {
    ["code", "passcode", "password", "pin", "otp"]
        .iter()
        .any(|label| {
            text.strip_prefix(label).is_some_and(|rest| {
                rest.is_empty() || !rest.starts_with(|c: char| c.is_ascii_alphanumeric())
            })
        })
}

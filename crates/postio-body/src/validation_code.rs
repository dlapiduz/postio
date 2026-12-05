use std::collections::BTreeSet;

use postio_model::MessageBody;

use crate::own_text::own_text;

pub fn validation_code(subject: Option<&str>, body: &MessageBody) -> Option<String> {
    let own = own_text(body);
    let body = candidates(&own);
    let subject = subject.map(candidates).unwrap_or_default();
    choose(&subject, &body)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    value: String,
}

fn choose(subject: &[Candidate], body: &[Candidate]) -> Option<String> {
    fn distinct(found: &[Candidate]) -> BTreeSet<&str> {
        found
            .iter()
            .map(|candidate| candidate.value.as_str())
            .collect()
    }
    let subject = distinct(subject);
    let body = distinct(body);
    match (subject.len(), body.len()) {
        (1, 0) => subject.first().map(|code| (*code).to_owned()),
        (0, 1) => body.first().map(|code| (*code).to_owned()),
        (1, 1) if subject == body => subject.first().map(|code| (*code).to_owned()),
        _ => None,
    }
}

fn candidates(text: &str) -> Vec<Candidate> {
    let mut found = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, character)) = chars.next() {
        if !character.is_ascii_alphanumeric() {
            continue;
        }
        let mut end = start + character.len_utf8();
        while let Some(&(at, next)) = chars.peek() {
            if !next.is_ascii_alphanumeric() {
                break;
            }
            end = at + next.len_utf8();
            chars.next();
        }
        let value = &text[start..end];
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if before.is_some_and(word_character) || after.is_some_and(word_character) {
            continue;
        }
        if glued_to_another_number(text, start, end)
            || inside_a_url_or_address(text, start, end)
            || beside_currency(text, start, end)
            || identifier_context(text, start, end)
        {
            continue;
        }
        let labeled = label_before(&text[..start]) || label_after(&text[end..]);
        let numeric = value.bytes().all(|byte| byte.is_ascii_digit());
        let shape = if numeric {
            (4..=8).contains(&value.len())
        } else {
            (4..=12).contains(&value.len())
                && value.bytes().any(|byte| byte.is_ascii_alphabetic())
                && value.bytes().any(|byte| byte.is_ascii_digit())
        };
        if !shape {
            continue;
        }
        if numeric {
            if labeled || clear_numeric_context(text, start, end) {
                found.push(Candidate {
                    value: value.to_owned(),
                });
            }
        } else if labeled {
            found.push(Candidate {
                value: value.to_owned(),
            });
        }
    }
    found
}

fn word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn glued_to_another_number(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    if let Some(separator) = before
        && matches!(separator, '-' | '.' | ',' | ':' | '/' | '\\')
    {
        let before_separator = start - separator.len_utf8();
        if text[..before_separator]
            .chars()
            .next_back()
            .is_some_and(|character| character.is_ascii_alphanumeric())
        {
            return true;
        }
    }
    if let Some(separator) = after
        && matches!(separator, '-' | '.' | ',' | ':' | '/' | '\\')
        && text[end + separator.len_utf8()..]
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric())
    {
        return true;
    }
    false
}

fn inside_a_url_or_address(text: &str, start: usize, end: usize) -> bool {
    let word_start = text[..start]
        .char_indices()
        .rev()
        .find(|(_, character)| character.is_whitespace())
        .map_or(0, |(at, character)| at + character.len_utf8());
    let word_end = text[end..]
        .char_indices()
        .find(|(_, character)| character.is_whitespace())
        .map_or(text.len(), |(at, _)| end + at);
    let word = &text[word_start..word_end];
    word.contains("://") || word.contains('@') || word.starts_with("www.") || word.contains('/')
}

fn beside_currency(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].trim_end();
    let after = text[end..].trim_start();
    if before.ends_with(['$', '€', '£', '¥']) || after.starts_with(['$', '€', '£', '¥', '%'])
    {
        return true;
    }
    let before = before.to_lowercase();
    let after = after.to_lowercase();
    const CURRENCIES: &[&str] = &["usd", "eur", "gbp", "jpy", "cad", "aud", "chf"];
    CURRENCIES
        .iter()
        .any(|currency| ends_at_word(&before, currency) || starts_at_word(&after, currency))
}

fn ends_at_word(text: &str, word: &str) -> bool {
    text.strip_suffix(word).is_some_and(|head| {
        head.chars()
            .next_back()
            .is_none_or(|character| !character.is_alphanumeric())
    })
}

fn starts_at_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word).is_some_and(|tail| {
        tail.chars()
            .next()
            .is_none_or(|character| !character.is_alphanumeric())
    })
}

fn identifier_context(text: &str, start: usize, end: usize) -> bool {
    const IDENTIFIERS: &[&str] = &[
        "order",
        "order number",
        "order no",
        "order id",
        "order code",
        "tracking",
        "tracking number",
        "tracking id",
        "tracking code",
        "invoice",
        "invoice number",
        "invoice id",
        "receipt",
        "receipt number",
        "account",
        "account number",
        "account id",
        "account code",
        "transaction",
        "transaction id",
        "transaction number",
        "reference",
        "reference number",
        "reference id",
        "ref",
        "confirmation number",
        "booking",
        "booking reference",
        "reservation",
        "ticket",
        "ticket number",
        "policy",
        "policy number",
        "member id",
        "customer id",
        "shipment",
        "parcel",
        "phone",
        "phone number",
        "tel",
        "telephone",
        "call",
        "total",
        "price",
        "amount",
        "balance",
        "payment",
        "date",
        "time",
        "meeting",
        "appointment",
    ];
    let before_lowered = text[..start].to_lowercase();
    let before = last_chars(&before_lowered, 48);
    let before = before.trim_end();
    let before = before
        .strip_suffix("is")
        .or_else(|| before.strip_suffix("was"))
        .unwrap_or(before)
        .trim_end();
    let before = before.trim_end_matches([':', '=', '-', '#', '.']);
    if IDENTIFIERS
        .iter()
        .any(|identifier| ends_at_word(before, identifier))
    {
        return true;
    }
    let after_lowered = text[end..].to_lowercase();
    let after = first_chars(&after_lowered, 48);
    let after = after.trim_start();
    let after = after
        .strip_prefix("is")
        .or_else(|| after.strip_prefix("was"))
        .unwrap_or(after)
        .trim_start();
    let after = after
        .strip_prefix("your")
        .or_else(|| after.strip_prefix("the"))
        .unwrap_or(after)
        .trim_start();
    IDENTIFIERS
        .iter()
        .any(|identifier| starts_at_word(after, identifier))
}

fn label_before(prefix: &str) -> bool {
    let mut text = prefix.to_lowercase();
    text.truncate(text.trim_end().len());
    loop {
        let trimmed = text.trim_end_matches([':', '=', '-', '#', '.', ' ', '\t', '\n', '\r']);
        let stripped = trimmed
            .strip_suffix("is")
            .or_else(|| trimmed.strip_suffix("was"))
            .or_else(|| trimmed.strip_suffix("the"))
            .or_else(|| trimmed.strip_suffix("your"));
        match stripped {
            Some(rest)
                if rest
                    .chars()
                    .next_back()
                    .is_none_or(|character| !character.is_alphanumeric()) =>
            {
                text.truncate(rest.len());
            }
            _ => {
                text.truncate(trimmed.len());
                break;
            }
        }
    }
    LABELS.iter().any(|label| ends_at_word(&text, label))
}

fn label_after(suffix: &str) -> bool {
    let mut text = suffix.to_lowercase();
    loop {
        let trimmed = text.trim_start_matches([':', '=', '-', '#', '.', ' ', '\t', '\n', '\r']);
        let stripped = trimmed
            .strip_prefix("is")
            .or_else(|| trimmed.strip_prefix("was"))
            .or_else(|| trimmed.strip_prefix("as"))
            .or_else(|| trimmed.strip_prefix("your"))
            .or_else(|| trimmed.strip_prefix("the"))
            .or_else(|| trimmed.strip_prefix("a"))
            .or_else(|| trimmed.strip_prefix("an"));
        match stripped {
            Some(rest)
                if rest
                    .chars()
                    .next()
                    .is_none_or(|character| !character.is_alphanumeric()) =>
            {
                text = rest.trim_start().to_owned();
            }
            _ => {
                text = trimmed.to_owned();
                break;
            }
        }
    }
    LABELS.iter().any(|label| starts_at_word(&text, label))
}

const LABELS: &[&str] = &[
    "verification code",
    "security code",
    "confirmation code",
    "one-time code",
    "one time code",
    "sign-in code",
    "sign in code",
    "signin code",
    "login code",
    "log-in code",
    "access code",
    "authentication code",
    "two-factor code",
    "two factor code",
    "2fa code",
    "verification passcode",
    "verification pin",
    "security pin",
    "one-time password",
    "one time password",
    "passcode",
    "password",
    "code",
    "pin",
    "otp",
];

fn clear_numeric_context(text: &str, start: usize, end: usize) -> bool {
    let before_lowered = text[..start].to_lowercase();
    let after_lowered = text[end..].to_lowercase();
    let before = last_chars(&before_lowered, 48);
    let after = first_chars(&after_lowered, 48);
    let context = format!("{before} {after}");
    const CONTEXT: &[&str] = &[
        "verification",
        "verify",
        "signing in",
        "sign in",
        "sign-in",
        "signin",
        "log in",
        "login",
        "log-in",
        "authenticate",
        "authentication",
        "one-time",
        "one time",
        "two-factor",
        "2fa",
        "security",
        "passcode",
        "password",
        "otp",
    ];
    if !CONTEXT.iter().any(|phrase| context.contains(phrase)) {
        return false;
    }
    let value = &text[start..end];
    if value.len() == 4
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && let Ok(year) = value.parse::<u16>()
        && (1900..=2099).contains(&year)
    {
        return false;
    }
    true
}

fn last_chars(text: &str, count: usize) -> &str {
    let mut start = text.len();
    for (at, _) in text.char_indices().rev().take(count) {
        start = at;
    }
    &text[start..]
}

fn first_chars(text: &str, count: usize) -> &str {
    text.char_indices()
        .nth(count)
        .map_or(text, |(at, _)| &text[..at])
}

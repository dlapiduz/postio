use std::sync::LazyLock;

use jiff::civil::Date;
use postio_model::{BillKind, Found, Part};
use serde::Deserialize;

static SHIPPED: LazyLock<Bills> = LazyLock::new(|| {
    Bills::parse(include_str!("../data/bills.toml")).expect("data/bills.toml is a bills table")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub kind: BillKind,
    pub due: Option<Date>,
    pub amount: Option<String>,
    pub at: Found,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillsError(String);

impl std::fmt::Display for BillsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "bills table: {}", self.0)
    }
}

impl std::error::Error for BillsError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    bill_words: Vec<String>,
    due_phrases: Vec<String>,
    paid_phrases: Vec<String>,
    months: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bills {
    bill_words: Vec<Vec<char>>,
    due: Vec<Vec<char>>,
    paid: Vec<Vec<char>>,
    months: Vec<Vec<Vec<char>>>,
}

fn fold(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

impl Bills {
    pub fn shipped() -> &'static Bills {
        &SHIPPED
    }

    pub fn parse(text: &str) -> Result<Bills, BillsError> {
        let file: File = toml::from_str(text).map_err(|error| BillsError(error.to_string()))?;
        if file.months.len() != 12 || file.months.iter().any(Vec::is_empty) {
            return Err(BillsError("`months` names each of the twelve".to_owned()));
        }
        let all = |phrases: &[String]| phrases.iter().map(|phrase| fold(phrase)).collect();
        if file.bill_words.is_empty() || file.due_phrases.is_empty() {
            return Err(BillsError(
                "`bill_words` and `due_phrases` cannot be empty".to_owned(),
            ));
        }
        Ok(Bills {
            bill_words: all(&file.bill_words),
            due: all(&file.due_phrases),
            paid: all(&file.paid_phrases),
            months: file.months.iter().map(|names| all(names)).collect(),
        })
    }

    /// A paid notice is read before a bill, since one may mention the next due date. Spans are
    /// character offsets into `subject` or `text`.
    pub fn read(&self, subject: &str, text: &str) -> Option<Reading> {
        let parts = [(Part::Subject, fold(subject)), (Part::Text, fold(text))];
        for (part, chars) in &parts {
            if let Some(span) = self
                .paid
                .iter()
                .find_map(|phrase| find_from(chars, phrase, 0).map(|at| at..at + phrase.len()))
            {
                return Some(Reading {
                    kind: BillKind::Paid,
                    due: None,
                    amount: None,
                    at: Found { part: *part, span },
                });
            }
        }
        let named = &parts[0].1;
        if !self
            .bill_words
            .iter()
            .any(|word| find_word(named, word).is_some())
        {
            return None;
        }
        let amount = find_amount(subject).or_else(|| find_amount(text));
        parts.iter().find_map(|(part, chars)| {
            self.due.iter().find_map(|phrase| {
                let mut from = 0;
                while let Some(start) = find_from(chars, phrase, from) {
                    let after = start + phrase.len();
                    if let Some((date, end)) = self.date_after(chars, after) {
                        return Some(Reading {
                            kind: BillKind::Due,
                            due: Some(date),
                            amount: amount.clone(),
                            at: Found {
                                part: *part,
                                span: start..end,
                            },
                        });
                    }
                    from = start + 1;
                }
                None
            })
        })
    }

    fn date_after(&self, chars: &[char], mut at: usize) -> Option<(Date, usize)> {
        let skipped = at;
        while at < chars.len() && matches!(chars[at], ' ' | ':' | '-' | '\u{a0}') {
            at += 1;
        }
        if at - skipped > 3 {
            return None;
        }
        self.iso(chars, at)
            .or_else(|| slashed(chars, at))
            .or_else(|| self.month_first(chars, at))
            .or_else(|| self.day_first(chars, at))
    }

    fn iso(&self, chars: &[char], at: usize) -> Option<(Date, usize)> {
        let (year, at) = number(chars, at, 4, 4)?;
        let at = expect(chars, at, '-')?;
        let (month, at) = number(chars, at, 2, 2)?;
        let at = expect(chars, at, '-')?;
        let (day, at) = number(chars, at, 2, 2)?;
        Some((date(year, month, day)?, at))
    }

    fn month_first(&self, chars: &[char], at: usize) -> Option<(Date, usize)> {
        let (month, at) = self.month(chars, at)?;
        let at = spaces(chars, at)?;
        let (day, at) = number(chars, at, 1, 2)?;
        let at = ordinal(chars, at);
        let at = comma(chars, at);
        let at = spaces(chars, at)?;
        let (year, at) = number(chars, at, 4, 4)?;
        Some((date(year, month, day)?, at))
    }

    fn day_first(&self, chars: &[char], at: usize) -> Option<(Date, usize)> {
        let (day, at) = number(chars, at, 1, 2)?;
        let at = ordinal(chars, at);
        let at = spaces(chars, at)?;
        let (month, at) = self.month(chars, at)?;
        let at = comma(chars, at);
        let at = spaces(chars, at)?;
        let (year, at) = number(chars, at, 4, 4)?;
        Some((date(year, month, day)?, at))
    }

    fn month(&self, chars: &[char], at: usize) -> Option<(u32, usize)> {
        let mut end = at;
        while end < chars.len() && chars[end].is_alphabetic() {
            end += 1;
        }
        let word = &chars[at..end];
        let found = self
            .months
            .iter()
            .position(|names| names.iter().any(|name| name == word))?;
        let end = if chars.get(end) == Some(&'.') {
            end + 1
        } else {
            end
        };
        Some((found as u32 + 1, end))
    }
}

fn date(year: u32, month: u32, day: u32) -> Option<Date> {
    Date::new(i16::try_from(year).ok()?, month as i8, day as i8).ok()
}

fn slashed(chars: &[char], at: usize) -> Option<(Date, usize)> {
    let (month, at) = number(chars, at, 1, 2)?;
    let at = expect(chars, at, '/')?;
    let (day, at) = number(chars, at, 1, 2)?;
    let at = expect(chars, at, '/')?;
    let (year, at) = number(chars, at, 4, 4)?;
    Some((date(year, month, day)?, at))
}

fn number(chars: &[char], at: usize, min: usize, max: usize) -> Option<(u32, usize)> {
    let mut end = at;
    while end < chars.len() && chars[end].is_ascii_digit() && end - at < max {
        end += 1;
    }
    let digits = end - at;
    if digits < min || chars.get(end).is_some_and(char::is_ascii_digit) {
        return None;
    }
    let text: String = chars[at..end].iter().collect();
    Some((text.parse().ok()?, end))
}

fn expect(chars: &[char], at: usize, wanted: char) -> Option<usize> {
    (chars.get(at) == Some(&wanted)).then_some(at + 1)
}

fn spaces(chars: &[char], mut at: usize) -> Option<usize> {
    let from = at;
    while chars.get(at).is_some_and(|c| *c == ' ' || *c == '\u{a0}') {
        at += 1;
    }
    (at > from).then_some(at)
}

fn comma(chars: &[char], at: usize) -> usize {
    if chars.get(at) == Some(&',') {
        at + 1
    } else {
        at
    }
}

fn ordinal(chars: &[char], at: usize) -> usize {
    let suffix: String = chars.iter().skip(at).take(2).collect();
    if matches!(suffix.as_str(), "st" | "nd" | "rd" | "th") {
        at + 2
    } else {
        at
    }
}

fn find_from(chars: &[char], phrase: &[char], from: usize) -> Option<usize> {
    if phrase.is_empty() || chars.len() < phrase.len() {
        return None;
    }
    (from..=chars.len() - phrase.len()).find(|at| {
        chars[*at..*at + phrase.len()] == *phrase && (*at == 0 || !chars[*at - 1].is_alphanumeric())
    })
}

fn find_amount(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if !matches!(ch, '$' | '€' | '£') {
            continue;
        }
        let mut at = idx + 1;
        while chars.get(at) == Some(&' ') {
            at += 1;
        }
        let start_digits = at;
        while chars
            .get(at)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
        {
            at += 1;
        }
        while at > start_digits && matches!(chars[at - 1], ',' | '.') {
            at -= 1;
        }
        if at > start_digits && chars[start_digits..at].iter().any(char::is_ascii_digit) {
            let digits: String = chars[start_digits..at].iter().collect();
            return Some(format!("{ch}{digits}"));
        }
    }
    None
}

fn find_word(chars: &[char], word: &[char]) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = find_from(chars, word, from) {
        if !chars
            .get(at + word.len())
            .is_some_and(|c| c.is_alphanumeric())
        {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(subject: &str, text: &str) -> Option<Reading> {
        Bills::shipped().read(subject, text)
    }

    fn day(year: i16, month: i8, day: i8) -> Option<Date> {
        Some(Date::constant(year, month, day))
    }

    fn quoted(reading: &Reading, subject: &str, text: &str) -> String {
        let from = match reading.at.part {
            Part::Subject => subject,
            Part::Text => text,
        };
        from.chars()
            .skip(reading.at.span.start)
            .take(reading.at.span.len())
            .collect()
    }

    #[test]
    fn a_statement_with_a_written_due_date_is_a_bill_that_quotes_its_words() {
        let (subject, text) = (
            "Your statement is ready",
            "Your balance is $120.00. Payment due on March 14, 2027. Thank you.",
        );
        let reading = read(subject, text).expect("a bill");
        assert_eq!(reading.kind, BillKind::Due);
        assert_eq!(reading.due, day(2027, 3, 14));
        assert_eq!(reading.amount.as_deref(), Some("$120.00"));
        assert_eq!(
            quoted(&reading, subject, text),
            "Payment due on March 14, 2027"
        );
    }

    #[test]
    fn every_written_form_of_a_date_is_read() {
        for (words, expected) in [
            ("due by 2027-03-14", day(2027, 3, 14)),
            ("due on 14 March 2027", day(2027, 3, 14)),
            ("due on 14th Mar. 2027", day(2027, 3, 14)),
            ("due on 3/14/2027", day(2027, 3, 14)),
            ("due date: Sept 5, 2027", day(2027, 9, 5)),
        ] {
            let reading = read("Invoice 4471", words).unwrap_or_else(|| panic!("{words}"));
            assert_eq!(reading.due, expected, "{words}");
        }
    }

    #[test]
    fn a_date_without_a_year_or_a_day_that_does_not_exist_is_not_read() {
        assert!(read("Invoice 4471", "due on March 14").is_none());
        assert!(read("Invoice 4471", "due on 31 February 2027").is_none());
    }

    #[test]
    fn mail_that_names_no_bill_in_its_subject_is_not_a_bill() {
        assert!(read("Slides for Thursday", "The draft is due on March 14, 2027.").is_none());
    }

    #[test]
    fn a_paid_notice_is_read_before_a_bill_and_has_no_due_date() {
        let reading = read(
            "Payment received",
            "Thank you for your payment. Next statement due on April 1, 2027.",
        )
        .expect("a paid notice");
        assert_eq!(reading.kind, BillKind::Paid);
        assert_eq!(reading.due, None);
    }

    #[test]
    fn the_shipped_table_loads() {
        assert!(Bills::parse(include_str!("../data/bills.toml")).is_ok());
    }
}

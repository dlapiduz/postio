mod table;

use std::fmt;
use std::sync::LazyLock;

use postio_model::{Found, OrderNumber as Number, OrderStatus, Part};

use crate::outcome::Span;

static SHIPPED: LazyLock<Orders> = LazyLock::new(|| {
    Orders::parse(include_str!("../../data/orders.toml"))
        .expect("build.rs validated data/orders.toml")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub status: OrderStatus,
    pub status_at: Found,
    pub number: Option<Number>,
    pub arrival: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orders {
    table: table::Table,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrdersError(table::TableError);

impl fmt::Display for OrdersError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for OrdersError {}

const FIRST_LINES_CHARS: usize = 600;

/// The part of a body an order phrase is read in, and what a `Part::Text` span counts into.
pub fn first_lines(body: &str) -> &str {
    body.char_indices()
        .nth(FIRST_LINES_CHARS)
        .map_or(body, |(end, _)| &body[..end])
}

impl Orders {
    pub fn shipped() -> &'static Orders {
        &SHIPPED
    }

    pub fn parse(text: &str) -> Result<Orders, OrdersError> {
        Ok(Orders {
            table: table::parse(text).map_err(OrdersError)?,
        })
    }

    /// `None` unless a phrase names a status: a number alone makes no event. Spans are character
    /// offsets into `subject` or `text`, so the reader can show exactly what was read.
    pub fn read(&self, subject: &str, text: &str) -> Option<Mention> {
        let parts = [
            (Part::Subject, Words::of(subject)),
            (Part::Text, Words::of(text)),
        ];
        let (status, status_at) = parts.iter().find_map(|(part, words)| {
            let strip = words.in_a_strip(&self.table.strips, &self.table.number);
            self.table.statuses.iter().find_map(|entry| {
                let phrases = match part {
                    Part::Subject => &entry.subject,
                    Part::Text => &entry.text,
                };
                let span = phrases
                    .iter()
                    .find_map(|phrase| words.find(phrase, &self.table.number, &strip))?;
                let status = OrderStatus::from_name(&entry.status)
                    .expect("table::parse accepts only the vocabulary's spellings");
                Some((status, Found { part: *part, span }))
            })
        })?;
        let number = parts.iter().find_map(|(part, words)| {
            let number = &self.table.number;
            number.after.iter().find_map(|phrase| {
                let span = words.find_number(phrase, number)?;
                Some(Number {
                    key: words.chars[span.clone()]
                        .iter()
                        .collect::<String>()
                        .to_lowercase(),
                    at: Found { part: *part, span },
                })
            })
        });
        let arrival = find_arrival(subject).or_else(|| find_arrival(text));
        Some(Mention {
            status,
            status_at,
            number,
            arrival,
        })
    }
}

/// Extracts a concise verbatim arrival phrase (e.g. `"Arriving today by 6:00 PM"`,
/// `"Expected delivery: Fri 12 Dec"`) from subject or first lines so packages show ETA without a
/// model.
fn find_arrival(text: &str) -> Option<String> {
    const PREFIXES: &[&str] = &[
        "arriving ",
        "arrives ",
        "estimated delivery:",
        "estimated delivery ",
        "expected delivery:",
        "expected delivery ",
        "expected arrival:",
        "expected arrival ",
        "delivery by ",
        "delivered by ",
        "should arrive ",
    ];
    for line in text.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        for prefix in PREFIXES {
            if let Some(pos) = lower.find(prefix) {
                let slice = &trimmed[pos..];
                let end = slice
                    .find(['.', '!', '?', ';', '\n'])
                    .unwrap_or(slice.len());
                let candidate = slice[..end].trim();
                let char_len = candidate.chars().count();
                if (8..=60).contains(&char_len) {
                    return Some(candidate.to_owned());
                }
            }
        }
    }
    None
}

struct Words {
    chars: Vec<char>,
    words: Vec<Span>,
    lowered: Vec<String>,
}

impl Words {
    fn of(text: &str) -> Words {
        let chars: Vec<char> = text.chars().collect();
        let mut words = Vec::new();
        let mut lowered = Vec::new();
        let mut start = None;
        for (at, c) in chars.iter().enumerate() {
            match (c.is_alphanumeric(), start) {
                (true, None) => start = Some(at),
                (false, Some(from)) => {
                    lowered.push(chars[from..at].iter().collect::<String>().to_lowercase());
                    words.push(from..at);
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(from) = start {
            lowered.push(chars[from..].iter().collect::<String>().to_lowercase());
            words.push(from..chars.len());
        }
        Words {
            chars,
            words,
            lowered,
        }
    }

    fn word(&self, index: usize) -> &str {
        &self.lowered[index]
    }

    fn run_from(&self, index: usize) -> usize {
        let mut end = index + 1;
        while end < self.words.len()
            && self.words[end].start == self.words[end - 1].end + 1
            && self.chars[self.words[end - 1].end] == '-'
        {
            end += 1;
        }
        end
    }

    fn without_sentence_end_between(&self, before: usize, after: usize) -> bool {
        !self.chars[self.words[before].end..self.words[after].start]
            .iter()
            .any(|c| matches!(c, '!' | '?' | ';'))
    }

    fn in_a_strip(&self, strips: &[table::Phrase], number: &table::Number) -> Vec<bool> {
        let mut inside = vec![false; self.words.len()];
        for strip in strips {
            for start in 0..self.words.len() {
                if self.matches(start, strip, number).is_some() {
                    inside[start..start + strip.len()].fill(true);
                }
            }
        }
        inside
    }

    fn find(&self, phrase: &[String], number: &table::Number, strip: &[bool]) -> Option<Span> {
        let (starts, phrase) = match phrase.split_first() {
            Some((mark, rest)) if mark == "^" => (0..self.words.len().min(1), rest),
            _ => (0..self.words.len(), phrase),
        };
        starts
            .filter(|start| !strip[*start])
            .find_map(|start| self.matches(start, phrase, number).map(|(span, _)| span))
    }

    fn find_number(&self, phrase: &[String], number: &table::Number) -> Option<Span> {
        (0..self.words.len()).find_map(|start| {
            self.matches(start, phrase, number)
                .and_then(|(_, slot)| slot)
        })
    }

    fn matches(
        &self,
        start: usize,
        phrase: &[String],
        number: &table::Number,
    ) -> Option<(Span, Option<Span>)> {
        let mut at = start;
        let mut slot = None;
        let mut last = start;
        for (position, wanted) in phrase.iter().enumerate() {
            if at >= self.words.len()
                || (position > 0 && !self.without_sentence_end_between(last, at))
            {
                return None;
            }
            if wanted == "#" {
                let end = self.run_from(at);
                let span = self.words[at].start..self.words[end - 1].end;
                let digits = self.chars[span.clone()].iter().any(char::is_ascii_digit);
                if !digits || !(number.min..=number.max).contains(&span.len()) {
                    return None;
                }
                slot = Some(span);
                last = end - 1;
                at = end;
            } else {
                if self.word(at) != *wanted {
                    return None;
                }
                last = at;
                at += 1;
            }
        }
        let span = self.words[start].start..self.words[last].end;
        Some((span, slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(subject: &str, text: &str) -> Option<Mention> {
        Orders::shipped().read(subject, text)
    }

    fn quoted<'a>(found: &Found, subject: &'a str, text: &'a str) -> String {
        let from = match found.part {
            Part::Subject => subject,
            Part::Text => text,
        };
        from.chars()
            .skip(found.span.start)
            .take(found.span.len())
            .collect()
    }

    #[test]
    fn a_confirmation_names_its_status_and_number_in_the_subject() {
        let subject = "Order confirmation #100482";
        let mention = read(subject, "").expect("an order");

        assert_eq!(mention.status, OrderStatus::Ordered);
        assert_eq!(
            quoted(&mention.status_at, subject, ""),
            "Order confirmation"
        );
        let number = mention.number.expect("a number");
        assert_eq!(number.key, "100482");
        assert_eq!(quoted(&number.at, subject, ""), "100482");
    }

    #[test]
    fn a_number_between_the_words_of_a_phrase_is_still_the_phrase() {
        let subject = "Your order #100517 has been cancelled";
        let mention = read(subject, "").expect("an order");

        assert_eq!(mention.status, OrderStatus::Cancelled);
        assert_eq!(
            quoted(&mention.status_at, subject, ""),
            "order #100517 has been cancelled"
        );
        assert_eq!(mention.number.expect("a number").key, "100517");
    }

    #[test]
    fn the_number_is_found_in_the_body_when_the_subject_has_none() {
        let text =
            "Your parcel is out for delivery.\n\nOrder number: 100482\nIt should arrive today.";
        let mention = read("Out for delivery", text).expect("an order");

        assert_eq!(mention.status, OrderStatus::OutForDelivery);
        let number = mention.number.expect("a number");
        assert_eq!(number.at.part, Part::Text);
        assert_eq!(quoted(&number.at, "", text), "100482");
    }

    #[test]
    fn the_subject_is_read_before_the_text() {
        let text = "Thank you for your order. Your parcel is out for delivery.";
        let mention = read("Your order #200-ab has shipped", text).expect("an order");

        assert_eq!(mention.status, OrderStatus::Shipped);
        assert_eq!(mention.status_at.part, Part::Subject);
    }

    #[test]
    fn a_status_in_the_first_lines_counts_when_the_subject_says_nothing() {
        let text = "Your parcel was delivered to the front door at 2:28 pm.";
        let mention = read("Your parcel from Harbor Goods", text).expect("an order");

        assert_eq!(mention.status, OrderStatus::Delivered);
        assert_eq!(mention.status_at.part, Part::Text);
        assert_eq!(mention.number, None);
    }

    #[test]
    fn a_hyphenated_number_is_one_number() {
        let mention = read("Your order EX-4417 has shipped", "").expect("an order");
        let number = mention.number.expect("a number");

        assert_eq!(number.key, "ex-4417");
        assert_eq!(number.at.span.len(), "EX-4417".len());
    }

    #[test]
    fn a_status_is_not_read_across_a_sentence() {
        assert_eq!(read("Order! Confirmation of the meeting", ""), None);
        assert_eq!(read("Our order; cancelled", ""), None);
    }

    #[test]
    fn mail_that_is_not_about_an_order_makes_none() {
        for subject in [
            "Meeting cancelled",
            "Lunch on Thursday?",
            "Your invoice 20417 is ready",
            "Order 12345",
        ] {
            assert_eq!(read(subject, "See you soon."), None, "{subject}");
        }
    }

    #[test]
    fn a_word_of_digits_too_short_is_not_a_number() {
        let mention = read("Order confirmation", "Order 2 items, ready soon.").expect("an order");

        assert_eq!(mention.number, None);
    }

    #[test]
    fn the_more_final_status_wins_in_one_part() {
        let mention = read("Your order has shipped, then was cancelled", "");

        assert_eq!(mention.map(|m| m.status), Some(OrderStatus::Shipped));
        let mention = read("Order cancelled: it had shipped", "").expect("an order");
        assert_eq!(mention.status, OrderStatus::Cancelled);
    }

    #[test]
    fn delivered_wins_when_mail_also_mentions_out_for_delivery() {
        let mention = read(
            "Your parcel from Harbor Goods",
            "Your parcel was out for delivery this morning and has been delivered to your door.",
        )
        .expect("an order");
        assert_eq!(mention.status, OrderStatus::Delivered);

        let subject_mention =
            read("Out for delivery update: your order has been delivered", "").expect("an order");
        assert_eq!(subject_mention.status, OrderStatus::Delivered);
    }

    #[test]
    fn a_progress_strip_names_every_stage_and_says_none() {
        let strip = "Ordered Shipped Out for delivery Delivered\nArriving Monday";
        let said = format!("Your parcel is out for delivery.\n{strip}");
        for (subject, text, status) in [
            ("Shipped 1 item: Lamps", strip, Some(OrderStatus::Shipped)),
            ("Ordered 2 items: Lamps", strip, Some(OrderStatus::Ordered)),
            ("Delivered: 1 item", strip, Some(OrderStatus::Delivered)),
            ("Your parcel from Harbor Goods", strip, None),
            (
                "Your parcel",
                said.as_str(),
                Some(OrderStatus::OutForDelivery),
            ),
            ("What you ordered in May", "", None),
            (
                "Item cancelled successfully: Lamps",
                "",
                Some(OrderStatus::Cancelled),
            ),
            (
                "About your items",
                "Your order was canceled.",
                Some(OrderStatus::Cancelled),
            ),
        ] {
            let mention = read(subject, text);
            assert_eq!(
                mention.as_ref().map(|found| found.status),
                status,
                "{subject}"
            );
            if status.is_some() && text == strip {
                assert_eq!(mention.unwrap().arrival.as_deref(), Some("Arriving Monday"));
            }
        }
    }

    #[test]
    fn spans_count_characters_not_bytes() {
        let subject = "Commande é à — order confirmation #A1-777";
        let mention = read(subject, "").expect("an order");

        assert_eq!(
            quoted(&mention.status_at, subject, ""),
            "order confirmation"
        );
        assert_eq!(
            quoted(&mention.number.expect("a number").at, subject, ""),
            "A1-777"
        );
    }

    #[test]
    fn a_table_that_does_not_load_names_its_entry() {
        let broken = r#"
[[status]]
name = "lost"
status = "misplaced"
subject = ["it is lost"]

[number]
after = ["order #"]
min = 3
max = 32
"#;
        let error = Orders::parse(broken).expect_err("not a status").to_string();

        assert!(error.contains("`lost`"), "{error}");
        assert!(error.contains("misplaced"), "{error}");
    }

    #[test]
    fn each_way_a_table_can_be_wrong_is_refused() {
        let number = "[number]\nafter = [\"order #\"]\nmin = 3\nmax = 32\n";
        for (what, text) in [
            (
                "a second entry with the name",
                format!(
                    "{e}{e}{number}",
                    e = "[[status]]\nname = \"a\"\nstatus = \"shipped\"\nsubject = [\"has shipped\"]\n"
                ),
            ),
            (
                "no phrase",
                format!("[[status]]\nname = \"a\"\nstatus = \"shipped\"\n{number}"),
            ),
            (
                "a phrase of punctuation",
                format!(
                    "[[status]]\nname = \"a\"\nstatus = \"shipped\"\nsubject = [\"has, shipped\"]\n{number}"
                ),
            ),
            (
                "no number section",
                "[[status]]\nname = \"a\"\nstatus = \"shipped\"\nsubject = [\"has shipped\"]\n"
                    .to_owned(),
            ),
            (
                "a start mark after the first word",
                format!(
                    "[[status]]\nname = \"a\"\nstatus = \"shipped\"\nsubject = [\"has ^ shipped\"]\n{number}"
                ),
            ),
            (
                "a number in a strip",
                format!("strip = [\"shipped # delivered\"]\n{number}"),
            ),
            (
                "a number phrase without the mark",
                "[number]\nafter = [\"order\"]\nmin = 3\nmax = 32\n".to_owned(),
            ),
            (
                "a range backwards",
                "[number]\nafter = [\"order #\"]\nmin = 9\nmax = 3\n".to_owned(),
            ),
        ] {
            assert!(Orders::parse(&text).is_err(), "{what} should not load");
        }
    }

    #[test]
    fn the_first_lines_are_cut_on_a_character_not_a_byte() {
        let body = "é".repeat(FIRST_LINES_CHARS + 50);

        assert_eq!(first_lines(&body).chars().count(), FIRST_LINES_CHARS);
        assert_eq!(first_lines("short"), "short");
    }
}

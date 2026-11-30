//! Read through `parse_when`, the reading the snooze and remind pickers give a typed date.
use postio_search::date::parse_when;

use super::lexicon::{DEADLINE_KEYWORDS, EVENT_OPENERS, IDIOMS, Idiom};

const WINDOW: usize = 8;

const LONGEST: usize = 4;

const EVENT_WORDS: usize = 5;

/// The first instant the clause's deadline can mean after `sent`; `None` when it names none or one
/// already past. The first keyword that names a day wins.
pub(super) fn deadline(lower: &str, sent: &jiff::ZonedDateTime) -> Option<jiff::ZonedDateTime> {
    deadline_after(lower, sent, DEADLINE_KEYWORDS)
}

pub(super) fn deadline_after(
    lower: &str,
    sent: &jiff::ZonedDateTime,
    keywords: &[&str],
) -> Option<jiff::ZonedDateTime> {
    let mut keywords: Vec<(usize, &str)> = keywords
        .iter()
        .flat_map(|keyword| lower.match_indices(keyword))
        .filter(|(at, keyword)| {
            let before = lower[..*at].chars().next_back();
            let after = lower[at + keyword.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_whitespace)
        })
        .collect();
    keywords.sort_unstable();
    keywords.into_iter().find_map(|(at, keyword)| {
        let words: Vec<&str> = lower[at + keyword.len()..]
            .split_whitespace()
            .take(WINDOW)
            .collect();
        after_keyword(&words, sent)
    })
}

fn after_keyword(words: &[&str], sent: &jiff::ZonedDateTime) -> Option<jiff::ZonedDateTime> {
    let bare: Vec<&str> = words.iter().map(|word| bare(word)).collect();
    if let Some(idiom) = idiom(&bare) {
        return parse_when(&idiom_phrase(idiom, sent), sent.clone());
    }
    if let Some(found) = phrase_at(words, 0, sent) {
        return found;
    }
    if EVENT_OPENERS.contains(bare.first()?) {
        let on = bare
            .iter()
            .take(EVENT_WORDS)
            .position(|word| matches!(*word, "on" | "at"))?;
        return phrase_at(words, on + 1, sent).flatten();
    }
    None
}

/// `Some(None)` when it reads a date but the time has gone by; `None` when no run is a date. A bare
/// number is not a date: "by 10 percent" is not ten o'clock.
fn phrase_at(
    words: &[&str],
    start: usize,
    sent: &jiff::ZonedDateTime,
) -> Option<Option<jiff::ZonedDateTime>> {
    let start_of_day = sent.start_of_day().unwrap_or_else(|_| sent.clone());
    let last = words.len().min(start + LONGEST);
    (start + 1..=last).rev().find_map(|end| {
        let phrase = words[start..end]
            .iter()
            .map(|word| word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'']))
            .collect::<Vec<_>>()
            .join(" ");
        if phrase
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_whitespace())
        {
            return None;
        }
        // Read from the start of the day, so a phrase whose time has passed is still known for a
        // date and not cut down to a shorter one that means something else.
        parse_when(&phrase, start_of_day.clone())?;
        Some(parse_when(&phrase, sent.clone()))
    })
}

fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

fn idiom(bare: &[&str]) -> Option<&'static Idiom> {
    let words = match bare.first() {
        Some(&"the") => &bare[1..],
        _ => bare,
    };
    IDIOMS
        .iter()
        .find(|(phrase, _)| words.starts_with(phrase))
        .map(|(_, idiom)| idiom)
}

fn idiom_phrase(idiom: &Idiom, sent: &jiff::ZonedDateTime) -> String {
    match idiom {
        Idiom::Tonight => "tonight".to_owned(),
        Idiom::Friday => "friday 18:00".to_owned(),
        Idiom::MonthEnd => {
            let last = sent.date().last_of_month();
            format!("{} 18:00", last.strftime("%Y-%m-%d"))
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn sent() -> jiff::ZonedDateTime {
        jiff::civil::datetime(2026, 9, 26, 12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::fixed(jiff::tz::offset(2)))
            .expect("a time")
    }

    fn due(lower: &str) -> Option<jiff::civil::Date> {
        deadline(lower, &sent()).map(|when| when.date())
    }

    fn day(month: u32, day: u32) -> Option<jiff::civil::Date> {
        jiff::civil::Date::new(2026, month as i8, day as i8).ok()
    }

    #[test]
    fn a_weekday_is_the_next_one_after_the_message_was_sent() {
        assert_eq!(due("please leave comments by wednesday"), day(9, 30));
        assert_eq!(
            due("please sign the nda and send it back by monday."),
            day(9, 28)
        );
        assert_eq!(due("please complete it by friday."), day(10, 2));
    }

    #[test]
    fn a_deadline_is_by_before_or_no_later_than() {
        assert_eq!(due("please register before 15 october."), day(10, 15));
        assert_eq!(
            due("please confirm the final headcount no later than thursday."),
            day(10, 1)
        );
        assert_eq!(
            due("please rsvp by 5 october so we can confirm numbers."),
            day(10, 5)
        );
    }

    #[test]
    fn a_date_may_carry_its_weekday() {
        assert_eq!(
            due("please send the signed timesheet by monday, 28 september."),
            day(9, 28)
        );
    }

    #[test]
    fn what_follows_the_date_is_not_part_of_it() {
        assert_eq!(
            due("let me know by tuesday if you can make it."),
            day(9, 29)
        );
        assert_eq!(
            due("please upload your slides by tomorrow so we can merge the decks."),
            day(9, 27)
        );
    }

    #[test]
    fn before_an_event_on_a_day_is_that_day() {
        assert_eq!(
            due("please review it before the release on friday."),
            day(10, 2)
        );
        assert_eq!(
            due("please read the attached memo before our call on tuesday."),
            day(9, 29)
        );
    }

    #[test]
    fn the_end_of_the_day_the_week_and_the_month() {
        assert_eq!(due("please reply to them by end of day."), day(9, 26));
        assert_eq!(due("please send it by eod"), day(9, 26));
        assert_eq!(due("please send it by the end of the week"), day(10, 2));
        assert_eq!(
            due("send your abstracts by the end of the month"),
            day(9, 30)
        );
    }

    #[test]
    fn a_when_is_not_a_deadline() {
        assert_eq!(due("don't forget to bring your passport on monday."), None);
        assert_eq!(due("please send it by email on friday."), None);
        assert_eq!(due("please hold it until friday."), None);
    }

    #[test]
    fn a_by_that_names_no_day_is_no_deadline() {
        assert_eq!(due("please return them by then if you've finished."), None);
        assert_eq!(due("please raise the budget by 10 percent."), None);
        assert_eq!(
            due("check the numbers before the board meeting, they look off."),
            None
        );
        assert_eq!(due("make sure you add it before you send it out."), None);
        assert_eq!(due("by the way, send me the file."), None);
        assert_eq!(due("goodbye friday"), None);
    }

    #[test]
    fn a_deadline_already_past_is_none() {
        assert_eq!(due("please send it by 9am today"), None);
    }
}

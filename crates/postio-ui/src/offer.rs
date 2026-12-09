use postio_core::{CommandId, Keymap};
use postio_model::SignatureDetails;

use crate::hints;
use crate::thread_bar::BannerView;

pub const NEEDS_A_MODEL: &str =
    "This needs a model running on this computer. Set one under [focus.model] in the config file.";

pub const NO_EVENT: &str = "No event with a day and a time in this message";

pub const NO_DETAILS: &str = "No contact details in this message's signature";

const QUOTE_CHARS: usize = 120;

pub const ADD_EVENT: &str = "Add to calendar";

pub fn event_banner(
    title: &str,
    day: jiff::civil::Date,
    start: jiff::civil::Time,
    end: Option<jiff::civil::Time>,
    location: &str,
    quote: &str,
    keymap: &Keymap,
) -> BannerView {
    let mut parts = vec![
        format!(
            "{} {}{}",
            day.strftime("%a %-d %b"),
            crate::times::time(start),
            end.map(|end| format!("\u{2013}{}", crate::times::time(end)))
                .unwrap_or_default()
        ),
        title.to_owned(),
    ];
    if !location.is_empty() {
        parts.push(location.to_owned());
    }
    BannerView {
        text: format!(
            "{} \u{2014} \u{201c}{}\u{201d}",
            parts.join(" \u{b7} "),
            brief(quote)
        ),
        action: ADD_EVENT.to_owned(),
        key: hints::key(keymap, CommandId::OpenMessage),
    }
}

pub fn contact_banner(details: &SignatureDetails, keymap: &Keymap) -> BannerView {
    let said: Vec<&str> = details
        .name
        .iter()
        .chain(&details.title)
        .chain(&details.company)
        .map(String::as_str)
        .chain(details.phones.iter().map(String::as_str))
        .chain(details.websites.iter().map(String::as_str))
        .collect();
    BannerView {
        text: format!("{} \u{2014} from the signature", said.join(" \u{b7} ")),
        action: "Add contact".to_owned(),
        key: hints::key(keymap, CommandId::OpenMessage),
    }
}

fn brief(quote: &str) -> String {
    let flat = quote.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= QUOTE_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(QUOTE_CHARS).collect();
    format!("{}\u{2026}", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_reads_as_when_what_where_and_the_words_it_came_from() {
        let banner = event_banner(
            "Coffee with Tove",
            jiff::civil::date(2026, 6, 4),
            jiff::civil::time(15, 0, 0, 0),
            None,
            "the harbour cafe",
            "Can we meet Thursday at 3\nat the harbour cafe?",
            Keymap::defaults(),
        );

        assert_eq!(
            banner.text,
            "Thu 4 Jun 15:00 \u{b7} Coffee with Tove \u{b7} the harbour cafe \
             \u{2014} \u{201c}Can we meet Thursday at 3 at the harbour cafe?\u{201d}"
        );
        assert_eq!(banner.action, "Add to calendar");
        assert_eq!(banner.key.as_deref(), Some("Return"));
    }

    #[test]
    fn an_end_the_message_gives_is_shown_with_the_start() {
        let banner = event_banner(
            "Review",
            jiff::civil::date(2026, 6, 5),
            jiff::civil::time(10, 0, 0, 0),
            Some(jiff::civil::time(10, 45, 0, 0)),
            "",
            "Friday 10:00 to 10:45",
            Keymap::defaults(),
        );

        assert!(
            banner
                .text
                .starts_with("Fri 5 Jun 10:00\u{2013}10:45 \u{b7} Review"),
            "{}",
            banner.text
        );
    }

    #[test]
    fn a_long_quote_is_cut_on_a_word_and_says_so() {
        let quote = "word ".repeat(60);
        let banner = event_banner(
            "Meet",
            jiff::civil::date(2026, 6, 4),
            jiff::civil::time(9, 0, 0, 0),
            None,
            "",
            &quote,
            Keymap::defaults(),
        );

        assert!(
            banner.text.ends_with("word\u{2026}\u{201d}"),
            "{}",
            banner.text
        );
    }

    #[test]
    fn contact_details_read_in_the_order_a_signature_gives_them() {
        let details = SignatureDetails {
            name: Some("Tove Lindqvist".into()),
            title: Some("Head of Harbour Works".into()),
            company: Some("Example Port".into()),
            phones: vec!["+46 70 123 45 67".into()],
            websites: vec!["port.example.org".into()],
        };

        let banner = contact_banner(&details, Keymap::defaults());

        assert_eq!(
            banner.text,
            "Tove Lindqvist \u{b7} Head of Harbour Works \u{b7} Example Port \u{b7} \
             +46 70 123 45 67 \u{b7} port.example.org \u{2014} from the signature"
        );
        assert_eq!(banner.action, "Add contact");
    }
}

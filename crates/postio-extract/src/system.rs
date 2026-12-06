use std::time::Instant;

use crate::limits::Budget;
use crate::{Extracted, Format, Limits, Location, Outcome, Skip, Unit, parse_mime};

pub trait SystemReader: Send + Sync + std::fmt::Debug {
    /// Blocks. An image is one unit at `ImageText`; a PDF has one per page with words, at `Page`.
    fn read(&self, bytes: &[u8], mime_type: &str) -> Extracted;
}

pub fn is_scan_candidate(mime_type: &str, name: Option<&str>, bytes: &[u8]) -> bool {
    let (essence, _) = parse_mime(mime_type);
    essence.starts_with("image/") || Format::of(&essence, name, bytes) == Some(Format::Pdf)
}

pub fn is_audio(mime_type: &str, name: Option<&str>) -> bool {
    let (essence, _) = parse_mime(mime_type);
    essence.starts_with("audio/")
        || name
            .and_then(|name| name.rsplit_once('.'))
            .is_some_and(|(_, extension)| {
                ["m4a", "mp3", "wav", "aac", "caf", "ogg", "opus", "amr"]
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            })
}

/// What a spoken attachment says, one unit at [`Location::Transcript`] whatever place the reader
/// gave it.
pub fn read_transcript(
    reader: &dyn SystemReader,
    bytes: &[u8],
    mime_type: &str,
    name: Option<&str>,
    limits: &Limits,
) -> Extracted {
    if !is_audio(mime_type, name) {
        return Extracted {
            units: Vec::new(),
            outcome: Outcome::Skipped(Skip::Unsupported),
        };
    }
    let mut read = read_bounded(reader, bytes, mime_type, limits);
    for unit in &mut read.units {
        unit.location = Location::Transcript;
    }
    read
}

pub fn read_scan(
    reader: &dyn SystemReader,
    bytes: &[u8],
    mime_type: &str,
    name: Option<&str>,
    limits: &Limits,
) -> Extracted {
    if bytes.len() as u64 <= limits.max_input && !is_scan_candidate(mime_type, name, bytes) {
        return Extracted {
            units: Vec::new(),
            outcome: Outcome::Skipped(Skip::Unsupported),
        };
    }
    read_bounded(reader, bytes, mime_type, limits)
}

fn read_bounded(
    reader: &dyn SystemReader,
    bytes: &[u8],
    mime_type: &str,
    limits: &Limits,
) -> Extracted {
    if bytes.len() as u64 > limits.max_input {
        return Extracted {
            units: Vec::new(),
            outcome: Outcome::Skipped(Skip::TooLarge),
        };
    }
    let read = reader.read(bytes, mime_type);
    if matches!(
        read.outcome,
        Outcome::Failed | Outcome::Skipped(Skip::Unavailable)
    ) {
        return Extracted {
            units: Vec::new(),
            outcome: read.outcome,
        };
    }
    let mut budget = Budget::new(limits, Instant::now());
    let stopped = read
        .units
        .into_iter()
        .try_for_each(|Unit { location, text }| budget.push(location, &text))
        .err();
    let outcome = match stopped {
        Some(limit) => Outcome::Truncated(limit),
        None if budget.units.is_empty() => Outcome::Skipped(Skip::Empty),
        None => Outcome::Complete,
    };
    Extracted {
        units: budget.units,
        outcome,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Limit, Location};

    #[derive(Debug)]
    struct Fixed(Extracted);

    impl SystemReader for Fixed {
        fn read(&self, _: &[u8], _: &str) -> Extracted {
            self.0.clone()
        }
    }

    fn found(units: &[(Location, &str)]) -> Fixed {
        Fixed(Extracted {
            units: units
                .iter()
                .map(|(location, text)| Unit {
                    location: location.clone(),
                    text: (*text).to_owned(),
                })
                .collect(),
            outcome: Outcome::Complete,
        })
    }

    #[test]
    fn spoken_attachments_are_audio_by_type_or_by_extension_and_read_as_a_transcript() {
        assert!(is_audio("audio/mp4", None));
        assert!(is_audio("application/octet-stream", Some("Voice 3.M4A")));
        assert!(!is_audio("image/png", Some("a.png")));

        let reader = found(&[(Location::ImageText, "Meet at nine")]);
        let read = read_transcript(&reader, b"aac", "audio/mp4", None, &Limits::default());
        assert_eq!(read.outcome, Outcome::Complete);
        assert_eq!(
            read.units,
            vec![Unit {
                location: Location::Transcript,
                text: "Meet at nine".to_owned()
            }]
        );
        let not_audio = read_transcript(&reader, b"png", "image/png", None, &Limits::default());
        assert_eq!(not_audio.outcome, Outcome::Skipped(Skip::Unsupported));
    }

    #[test]
    fn images_and_pdfs_are_scans_and_nothing_else_is() {
        assert!(is_scan_candidate("image/png", None, b""));
        assert!(is_scan_candidate("Image/HEIC; name=x", None, b""));
        assert!(is_scan_candidate("application/pdf", None, b""));
        assert!(is_scan_candidate(
            "application/octet-stream",
            Some("scan.pdf"),
            b""
        ));
        assert!(!is_scan_candidate("text/plain", Some("a.txt"), b"hello"));
        assert!(!is_scan_candidate("application/zip", Some("a.zip"), b"PK"));
    }

    #[test]
    fn an_images_words_keep_their_place_and_whitespace_is_collapsed() {
        let reader = found(&[(Location::ImageText, "Invoice  42\nDue Friday")]);
        let read = read_scan(&reader, b"png", "image/png", None, &Limits::default());
        assert_eq!(read.outcome, Outcome::Complete);
        assert_eq!(
            read.units,
            vec![Unit {
                location: Location::ImageText,
                text: "Invoice 42 Due Friday".to_owned()
            }]
        );
    }

    #[test]
    fn a_scanned_pdfs_pages_keep_their_numbers() {
        let reader = found(&[(Location::Page(1), "Cover"), (Location::Page(3), "Terms")]);
        let read = read_scan(
            &reader,
            b"%PDF-",
            "application/pdf",
            None,
            &Limits::default(),
        );
        let places: Vec<_> = read
            .units
            .iter()
            .map(|unit| unit.location.clone())
            .collect();
        assert_eq!(places, [Location::Page(1), Location::Page(3)]);
    }

    #[test]
    fn nothing_found_is_empty_and_an_unreadable_type_is_not_asked() {
        let nothing = found(&[]);
        let read = read_scan(&nothing, b"png", "image/png", None, &Limits::default());
        assert_eq!(read.outcome, Outcome::Skipped(Skip::Empty));
        let panics = Fixed(Extracted {
            units: vec![],
            outcome: Outcome::Complete,
        });
        let read = read_scan(&panics, b"hi", "text/plain", None, &Limits::default());
        assert_eq!(read.outcome, Outcome::Skipped(Skip::Unsupported));
    }

    #[test]
    fn what_the_reader_returns_is_held_to_the_limits() {
        let reader = found(&[(Location::Page(1), "a"), (Location::Page(2), "b")]);
        let limits = Limits {
            max_units: 1,
            ..Limits::default()
        };
        let read = read_scan(&reader, b"%PDF-", "application/pdf", None, &limits);
        assert_eq!(read.outcome, Outcome::Truncated(Limit::Units));
        assert_eq!(read.units.len(), 1);
        let small = Limits {
            max_input: 2,
            ..Limits::default()
        };
        let read = read_scan(&reader, b"too big", "image/png", None, &small);
        assert_eq!(read.outcome, Outcome::Skipped(Skip::TooLarge));
    }
}

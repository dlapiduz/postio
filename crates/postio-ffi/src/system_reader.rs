use std::sync::Arc;

use postio_extract::{Extracted, Location, Outcome, Unit};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognisedUnit {
    /// The PDF page counted from 1; `None` for an image.
    pub page: Option<u32>,
    pub text: String,
}

/// `recognise` blocks its caller, a Rust thread off the runtime, while the Mac reads the words in
/// an image or the pages of a PDF. It returns nothing when there are none.
#[uniffi::export(with_foreign)]
pub trait SystemReaderFfi: Send + Sync {
    fn recognise(&self, data: Vec<u8>, mime_type: String) -> Vec<RecognisedUnit>;
}

pub(crate) struct Provided(pub(crate) Arc<dyn SystemReaderFfi>);

impl std::fmt::Debug for Provided {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Provided")
    }
}

impl postio_extract::SystemReader for Provided {
    fn read(&self, bytes: &[u8], mime_type: &str) -> Extracted {
        let units = self
            .0
            .recognise(bytes.to_vec(), mime_type.to_owned())
            .into_iter()
            .map(|unit| Unit {
                location: unit.page.map_or(Location::ImageText, Location::Page),
                text: unit.text,
            })
            .collect();
        Extracted {
            units,
            outcome: Outcome::Complete,
        }
    }
}

#[cfg(test)]
mod tests {
    use postio_extract::SystemReader as _;

    use super::*;

    struct Swiftish(Vec<RecognisedUnit>);

    impl SystemReaderFfi for Swiftish {
        fn recognise(&self, _: Vec<u8>, _: String) -> Vec<RecognisedUnit> {
            self.0.clone()
        }
    }

    fn unit(page: Option<u32>, text: &str) -> RecognisedUnit {
        RecognisedUnit {
            page,
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_page_is_a_pdf_page_and_no_page_is_an_image() {
        let read = Provided(Arc::new(Swiftish(vec![
            unit(None, "Total 42"),
            unit(Some(3), "Terms"),
        ])))
        .read(b"bytes", "image/png");
        let places: Vec<_> = read
            .units
            .iter()
            .map(|unit| unit.location.clone())
            .collect();
        assert_eq!(places, [Location::ImageText, Location::Page(3)]);
        assert_eq!(read.units[1].text, "Terms");
    }
}

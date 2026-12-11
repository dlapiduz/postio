use crate::focus_surfaces::FocusHintFfi;

/// A thread's summary over the open message, or the catch-up brief over the inbox; the same
/// card either way, driven by the controller's keys.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ThreadSummaryFfi {
    pub message: i64,
    pub title: Option<String>,
    pub body: ThreadSummaryBodyFfi,
    pub footer: Option<String>,
    pub keys: Vec<FocusHintFfi>,
    /// The cited sentence to mark in `message`'s body while its line has the cursor.
    pub reference: Option<SummaryReferenceFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ThreadSummaryBodyFfi {
    Waiting { words: String },
    Notice { words: String },
    Sections { sections: Vec<SummarySectionFfi> },
    Passage { title: String, quote: String },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SummarySectionFfi {
    pub heading: String,
    pub lines: Vec<SummaryLineFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SummaryLineFfi {
    pub said: String,
    pub message: i64,
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SummaryReferenceFfi {
    pub message: i64,
    pub quote: String,
}

impl From<postio_focus::ThreadSummaryView> for ThreadSummaryFfi {
    fn from(view: postio_focus::ThreadSummaryView) -> Self {
        use postio_focus::ThreadSummaryBody as Body;
        let body = match view.body {
            Body::Waiting(words) => ThreadSummaryBodyFfi::Waiting { words },
            Body::Notice(words) => ThreadSummaryBodyFfi::Notice { words },
            Body::Sections { sections, focused } => ThreadSummaryBodyFfi::Sections {
                sections: sections
                    .into_iter()
                    .map(|section| SummarySectionFfi {
                        heading: section.heading.to_owned(),
                        lines: section
                            .lines
                            .iter()
                            .map(|line| SummaryLineFfi {
                                said: line.said(),
                                message: line.message.get(),
                                focused: Some(line.index) == focused,
                            })
                            .collect(),
                    })
                    .collect(),
            },
            Body::Passage { title, quote } => ThreadSummaryBodyFfi::Passage { title, quote },
        };
        ThreadSummaryFfi {
            message: view.message.get(),
            title: view.title,
            body,
            footer: view.footer,
            keys: view
                .keys
                .into_iter()
                .map(|(label, key)| FocusHintFfi {
                    key,
                    label: label.to_owned(),
                    command: None,
                })
                .collect(),
            reference: view.reference.map(|(message, quote)| SummaryReferenceFfi {
                message: message.get(),
                quote,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use postio_focus::{ThreadSummaryBody, ThreadSummaryView};
    use postio_model::MessageId;
    use postio_ui::thread_summary::{Line, Section};

    use super::*;

    #[test]
    fn the_card_crosses_with_its_words_its_cursor_and_the_quote_to_mark() {
        let line = |index, text: &str, number| Line {
            index,
            text: text.to_owned(),
            number,
            message: MessageId::new(40 + i64::from(number)),
        };
        let view = ThreadSummaryView {
            message: MessageId::new(41),
            title: Some("Summary".to_owned()),
            body: ThreadSummaryBody::Sections {
                sections: vec![Section {
                    heading: "Decided",
                    lines: vec![
                        line(0, "The venue is the boathouse", 1),
                        line(1, "Ada sends the deck", 2),
                    ],
                }],
                focused: Some(1),
            },
            footer: Some("From 3 messages".to_owned()),
            keys: vec![("open", "Return".to_owned())],
            reference: Some((MessageId::new(42), "I will send the deck".to_owned())),
        };

        let crossed = ThreadSummaryFfi::from(view);

        assert_eq!(crossed.message, 41);
        let ThreadSummaryBodyFfi::Sections { sections } = &crossed.body else {
            panic!("sections, not {:?}", crossed.body);
        };
        assert_eq!(sections[0].heading, "Decided");
        let lines: Vec<(&str, i64, bool)> = sections[0]
            .lines
            .iter()
            .map(|line| (line.said.as_str(), line.message, line.focused))
            .collect();
        assert_eq!(
            lines,
            [
                ("The venue is the boathouse [1]", 41, false),
                ("Ada sends the deck [2]", 42, true)
            ]
        );
        assert_eq!(
            crossed.keys,
            [FocusHintFfi {
                key: "Return".to_owned(),
                label: "open".to_owned(),
                command: None,
            }]
        );
        assert_eq!(
            crossed.reference,
            Some(SummaryReferenceFfi {
                message: 42,
                quote: "I will send the deck".to_owned()
            })
        );
    }
}

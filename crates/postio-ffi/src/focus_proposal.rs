//! `postio_ui::proposal`'s review of an agent's cleanup, counted against the mail now.

ffi_record! {
    pub struct ProposalSenderFfi from &postio_ui::proposal::SenderLine {
        pub address: String => clone,
        pub count: String => clone,
    }
}

ffi_record! {
    pub struct ProposalSampleFfi from &postio_ui::proposal::SampleLine {
        pub from: String => clone,
        pub subject: String => clone,
        pub when: String => clone,
    }
}

ffi_record! {
    pub struct ProposalButtonFfi from &postio_ui::proposal::ReviewButton {
        pub command: String => string,
        pub label: String => clone,
        pub key: Option<String> => clone,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProposalEmptyFfi {
    pub title: String,
    pub why: String,
}

ffi_record! {
    pub struct ProposalReviewFfi from (view: &postio_ui::proposal::ReviewView) {
        pub title: String => clone,
        pub subtitle: String = view.subtitle.to_owned(),
        pub count: String => clone,
        pub moved: Option<String> => clone,
        pub range: Option<String> => clone,
        pub senders: Vec<ProposalSenderFfi> => vec_ref,
        pub samples: Vec<ProposalSampleFfi> => vec_ref,
        pub warnings: Vec<String> => clone,
        pub empty: Option<ProposalEmptyFfi> = view.empty.as_ref().map(|(title, why)| ProposalEmptyFfi {
            title: title.clone(),
            why: why.clone(),
        }),
        pub buttons: Vec<ProposalButtonFfi> => vec_ref,
        pub footer: Vec<crate::settings::KeyHintFfi> = view
            .footer
            .iter()
            .map(|hint| crate::settings::KeyHintFfi {
                key: hint.key.clone(),
                label: hint.label.clone(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postio_ui::hints::Hint;
    use postio_ui::proposal::{ReviewButton, ReviewView, SampleLine, SenderLine};

    #[test]
    fn every_part_of_the_review_crosses() {
        let view = ReviewView {
            title: "Cleanup proposal 2 of 3".to_owned(),
            subtitle: postio_ui::proposal::SUBTITLE,
            count: "Delete 42 messages".to_owned(),
            moved: Some("Proposed as 44; 42 match now".to_owned()),
            range: Some("3 Mar 2025 \u{2013} 12 Nov 2026".to_owned()),
            senders: vec![SenderLine {
                address: "news@example.com".to_owned(),
                count: "40".to_owned(),
            }],
            samples: vec![SampleLine {
                from: "Weekly News".to_owned(),
                subject: "This week's offers".to_owned(),
                when: "08:00".to_owned(),
            }],
            warnings: vec!["1 is flagged".to_owned()],
            empty: Some((
                postio_ui::proposal::NOTHING_WAITING.to_owned(),
                postio_ui::proposal::NOTHING_WAITING_WHY.to_owned(),
            )),
            buttons: vec![ReviewButton {
                command: postio_core::CommandId::AcceptProposal,
                label: "Delete 42".to_owned(),
                key: Some("Return".to_owned()),
            }],
            footer: vec![Hint {
                key: "Return".to_owned(),
                label: "delete".to_owned(),
                command: None,
            }],
        };

        let crossed = ProposalReviewFfi::from(&view);
        assert_eq!(crossed.title, view.title);
        assert_eq!(crossed.subtitle, view.subtitle);
        assert_eq!(crossed.count, view.count);
        assert_eq!(crossed.moved, view.moved);
        assert_eq!(crossed.range, view.range);
        assert_eq!(crossed.senders[0].address, "news@example.com");
        assert_eq!(crossed.senders[0].count, "40");
        assert_eq!(crossed.samples[0].from, "Weekly News");
        assert_eq!(crossed.samples[0].subject, "This week's offers");
        assert_eq!(crossed.samples[0].when, "08:00");
        assert_eq!(crossed.warnings, view.warnings);
        assert_eq!(
            crossed.empty,
            Some(ProposalEmptyFfi {
                title: postio_ui::proposal::NOTHING_WAITING.to_owned(),
                why: postio_ui::proposal::NOTHING_WAITING_WHY.to_owned(),
            })
        );
        assert_eq!(crossed.buttons[0].command, "accept_proposal");
        assert_eq!(crossed.buttons[0].label, "Delete 42");
        assert_eq!(crossed.buttons[0].key.as_deref(), Some("Return"));
        assert_eq!(crossed.footer[0].key, "Return");
        assert_eq!(crossed.footer[0].label, "delete");
    }
}

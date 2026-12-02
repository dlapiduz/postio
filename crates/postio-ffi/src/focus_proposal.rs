//! `postio_ui::proposal`'s review of a cleanup an agent proposed: every word already the
//! engine's, counted against the mail now.

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProposalSenderFfi {
    pub address: String,
    pub count: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProposalSampleFfi {
    pub from: String,
    pub subject: String,
    pub when: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProposalButtonFfi {
    pub command: String,
    pub label: String,
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProposalEmptyFfi {
    pub title: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProposalReviewFfi {
    pub title: String,
    pub subtitle: String,
    /// "Delete 214 messages", or why there is nothing to delete.
    pub count: String,
    /// How far the count has moved since it was proposed, when it has.
    pub moved: Option<String>,
    pub range: Option<String>,
    pub senders: Vec<ProposalSenderFfi>,
    pub samples: Vec<ProposalSampleFfi>,
    pub warnings: Vec<String>,
    pub empty: Option<ProposalEmptyFfi>,
    pub buttons: Vec<ProposalButtonFfi>,
    pub footer: Vec<crate::settings::KeyHintFfi>,
}

impl From<&postio_ui::proposal::ReviewView> for ProposalReviewFfi {
    fn from(view: &postio_ui::proposal::ReviewView) -> Self {
        ProposalReviewFfi {
            title: view.title.clone(),
            subtitle: view.subtitle.to_owned(),
            count: view.count.clone(),
            moved: view.moved.clone(),
            range: view.range.clone(),
            senders: view
                .senders
                .iter()
                .map(|sender| ProposalSenderFfi {
                    address: sender.address.clone(),
                    count: sender.count.clone(),
                })
                .collect(),
            samples: view
                .samples
                .iter()
                .map(|sample| ProposalSampleFfi {
                    from: sample.from.clone(),
                    subject: sample.subject.clone(),
                    when: sample.when.clone(),
                })
                .collect(),
            warnings: view.warnings.clone(),
            empty: view.empty.as_ref().map(|(title, why)| ProposalEmptyFfi {
                title: title.clone(),
                why: why.clone(),
            }),
            buttons: view
                .buttons
                .iter()
                .map(|button| ProposalButtonFfi {
                    command: button.command.to_string(),
                    label: button.label.clone(),
                    key: button.key.clone(),
                })
                .collect(),
            footer: view
                .footer
                .iter()
                .map(|hint| crate::settings::KeyHintFfi {
                    key: hint.key.clone(),
                    label: hint.label.clone(),
                })
                .collect(),
        }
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

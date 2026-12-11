use postio_client::protocol::{ContactProposal, EventProposal};
use postio_config::ModelFeature;
use postio_core::{Command, CommandId, ContactEditAction};
use postio_model::MessageId;
use postio_model::calendar::EventFields;

use crate::feed::Step;
use crate::{FocusController, Intent, Reply, Request, ToastKind};

#[derive(Debug, Clone, PartialEq)]
enum Held {
    Event(Box<EventFields>),
    Contact {
        address: String,
        details: postio_model::SignatureDetails,
    },
}

#[derive(Debug, Default)]
pub(crate) struct Offers {
    pub(crate) asked: Option<(u64, MessageId)>,
    held: Option<(MessageId, Held)>,
}

impl Offers {
    pub(crate) fn clear(&mut self) -> bool {
        self.asked.take().is_some() | self.held.take().is_some()
    }
}

fn toast(text: &str) -> Step {
    Step::Show(Intent::Toast {
        text: text.to_owned(),
        kind: ToastKind::Notice,
    })
}

fn fields_of(proposal: &EventProposal) -> Option<EventFields> {
    let at = |time| {
        proposal
            .day
            .to_datetime(time)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .ok()
            .map(|at| at.timestamp())
    };
    let start = at(proposal.start)?;
    let end = proposal
        .end
        .and_then(at)
        .unwrap_or(start + jiff::SignedDuration::from_hours(1));
    Some(EventFields {
        title: proposal.title.clone(),
        start,
        end,
        all_day: false,
        location: proposal.location.clone(),
        notes: String::new(),
        attendees: Vec::new(),
        reminders: postio_model::calendar::Change::Keep,
        repeat: postio_model::calendar::Change::Keep,
    })
}

impl FocusController {
    pub(crate) fn offer_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let feature = match id {
            CommandId::EventFromMessage => ModelFeature::EventFromProse,
            CommandId::ContactFromSignature => ModelFeature::ContactFromSignature,
            CommandId::AcceptOffer => return Some(self.accept_offer()),
            CommandId::OpenMessage if self.offers.held.is_some() => {
                return Some(self.accept_offer());
            }
            _ => return None,
        };
        let message = self.surfaces.reading()?;
        if self.states.config.model_for(feature).is_none() {
            return Some(vec![toast(postio_ui::offer::NEEDS_A_MODEL)]);
        }
        let stamp = self.stamp();
        self.offers.asked = Some((stamp, message));
        Some(vec![Step::Ask(if id == CommandId::EventFromMessage {
            Request::EventFromProse { message, stamp }
        } else {
            Request::ContactFromSignature { message, stamp }
        })])
    }

    fn accept_offer(&mut self) -> Vec<Step> {
        let Some((message, held)) = self.offers.held.take() else {
            return Vec::new();
        };
        if self.surfaces.reading() != Some(message) {
            return Vec::new();
        }
        let command = match held {
            Held::Event(fields) => Command::SaveEvent {
                event: None,
                calendar: None,
                fields: Some(*fields),
                scope: None,
            },
            Held::Contact { address, details } => Command::ContactEdit {
                action: ContactEditAction::AddSender { address, details },
            },
        };
        let mut steps = vec![Step::Show(Intent::Offer(None))];
        steps.extend(self.verbs.post(command));
        steps
    }

    pub(crate) fn offer_reply(&mut self, reply: Reply) -> Vec<Step> {
        let (stamp, event, contact) = match reply {
            Reply::EventOffer { stamp, answer } => (stamp, Some(answer), None),
            Reply::ContactOffer { stamp, answer } => (stamp, None, Some(answer)),
            _ => return Vec::new(),
        };
        let Some((asked, message)) = self.offers.asked else {
            return Vec::new();
        };
        if asked != stamp || self.surfaces.reading() != Some(message) {
            return Vec::new();
        }
        self.offers.asked = None;
        if let Some(answer) = event {
            return match answer {
                Ok(Some(proposal)) => match fields_of(&proposal) {
                    Some(fields) => {
                        let banner = postio_ui::offer::event_banner(
                            &proposal.title,
                            proposal.day,
                            proposal.start,
                            proposal.end,
                            &proposal.location,
                            &proposal.quote,
                            self.keymap(),
                        );
                        self.offers.held = Some((message, Held::Event(Box::new(fields))));
                        vec![Step::Show(Intent::Offer(Some(banner)))]
                    }
                    None => vec![toast(postio_ui::offer::NO_EVENT)],
                },
                Ok(None) => vec![toast(postio_ui::offer::NO_EVENT)],
                Err(error) => vec![toast(&error)],
            };
        }
        match contact.unwrap_or(Ok(None)) {
            Ok(Some(ContactProposal {
                sender: address,
                details,
                ..
            })) => {
                let banner = postio_ui::offer::contact_banner(&details, self.keymap());
                self.offers.held = Some((message, Held::Contact { address, details }));
                vec![Step::Show(Intent::Offer(Some(banner)))]
            }
            Ok(None) => vec![toast(postio_ui::offer::NO_DETAILS)],
            Err(error) => vec![toast(&error)],
        }
    }
}

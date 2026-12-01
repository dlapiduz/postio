use postio_core::{CommandId, Event};
use postio_model::ProposalId;
use postio_model::proposal::{Proposal, ProposalRefusal, ProposalReview};
use postio_ui::proposal;

use crate::feed::Step;
use crate::{FocusController, Intent, Reply, Request, SurfaceKind, ToastKind};

#[derive(Debug, Default)]
pub(crate) struct Proposals {
    waiting: Vec<Proposal>,
    said: Option<Option<String>>,
    read: bool,
    review: Option<Review>,
}

#[derive(Debug, Default)]
struct Review {
    at: usize,
    shown: Option<Result<ProposalReview, ProposalRefusal>>,
    deciding: bool,
}

impl Proposals {
    fn current(&self) -> Option<ProposalId> {
        let review = self.review.as_ref()?;
        self.waiting.get(review.at).map(|proposal| proposal.id)
    }

    fn shown(&self) -> Option<&ProposalReview> {
        match self.review.as_ref()?.shown.as_ref()? {
            Ok(review) => Some(review),
            Err(_) => None,
        }
    }
}

impl FocusController {
    pub(crate) fn proposals_heard(&mut self, event: &Event) -> Vec<Step> {
        if matches!(event, Event::ProposalsChanged) {
            vec![Step::Ask(Request::Proposals)]
        } else {
            Vec::new()
        }
    }

    /// The first count means the store is open, so what waits is read once then; events keep it.
    pub(crate) fn proposals_counted(&mut self) -> Vec<Step> {
        if std::mem::replace(&mut self.proposals.read, true) {
            Vec::new()
        } else {
            vec![Step::Ask(Request::Proposals)]
        }
    }

    pub(crate) fn open_proposals(&mut self) -> Vec<Step> {
        let mut steps = self
            .surfaces
            .opened(SurfaceKind::Proposal, self.policy.caps.stacking);
        self.proposals.review = Some(Review::default());
        steps.extend(self.review_current());
        steps
    }

    pub(crate) fn proposal_answers(id: CommandId) -> bool {
        matches!(
            id,
            CommandId::AcceptProposal
                | CommandId::DismissProposal
                | CommandId::NextProposal
                | CommandId::PreviousProposal
                | CommandId::Back
        )
    }

    pub(crate) fn proposal_command(&mut self, id: CommandId) -> Option<Vec<Step>> {
        let last = self.proposals.waiting.len().saturating_sub(1);
        let review = self.proposals.review.as_mut()?;
        let steps = match id {
            CommandId::NextProposal | CommandId::PreviousProposal => {
                let at = if id == CommandId::NextProposal {
                    (review.at + 1).min(last)
                } else {
                    review.at.saturating_sub(1)
                };
                if at == review.at {
                    return Some(Vec::new());
                }
                review.at = at;
                self.review_current()
            }
            CommandId::AcceptProposal => {
                let Some(shown) = self.proposals.shown() else {
                    return Some(Vec::new());
                };
                let (id, expect) = (shown.proposal.id, shown.count);
                let review = self.proposals.review.as_mut()?;
                if expect == 0 || std::mem::replace(&mut review.deciding, true) {
                    return Some(Vec::new());
                }
                vec![Step::Ask(Request::AcceptProposal { id, expect })]
            }
            CommandId::DismissProposal => {
                let Some(id) = self.proposals.current() else {
                    return Some(Vec::new());
                };
                let review = self.proposals.review.as_mut()?;
                if std::mem::replace(&mut review.deciding, true) {
                    return Some(Vec::new());
                }
                vec![Step::Ask(Request::DismissProposal(id))]
            }
            CommandId::Back => self.close_proposals(),
            _ => return None,
        };
        Some(steps)
    }

    pub(crate) fn proposals_reply(&mut self, reply: Reply) -> Vec<Step> {
        match reply {
            Reply::Proposals(Ok(waiting)) => {
                let before = self.proposals.current();
                self.proposals.waiting = waiting;
                let mut steps = self.say_waiting();
                if self.proposals.review.is_some() && self.proposals.current() != before {
                    steps.extend(self.review_current());
                }
                steps
            }
            Reply::Proposals(Err(error)) => {
                tracing::debug!(%error, "proposals unavailable");
                Vec::new()
            }
            Reply::ProposalReview { id, answer } => {
                if self.proposals.current() != Some(id) {
                    return Vec::new();
                }
                if answer == Err(ProposalRefusal::Gone) {
                    return self.decided(id);
                }
                if let Some(review) = self.proposals.review.as_mut() {
                    review.shown = Some(answer.map(|review| *review));
                }
                self.draw_proposal()
            }
            Reply::ProposalAccepted { id, answer } => self.settled(id, answer, false),
            Reply::ProposalDismissed { id, answer } => self.settled(id, answer, true),
            _ => Vec::new(),
        }
    }

    fn settled(
        &mut self,
        id: ProposalId,
        answer: Result<(), ProposalRefusal>,
        dismissed: bool,
    ) -> Vec<Step> {
        if let Some(review) = self.proposals.review.as_mut() {
            review.deciding = false;
        }
        match answer {
            Ok(()) => {
                let mut steps = self.decided(id);
                if dismissed {
                    steps.push(Step::Show(Intent::Toast {
                        text: proposal::DISMISSED.to_owned(),
                        kind: ToastKind::Notice,
                    }));
                }
                steps
            }
            Err(ProposalRefusal::Gone) => {
                let mut steps = self.decided(id);
                steps.push(refusal(&ProposalRefusal::Gone));
                steps
            }
            Err(refused) => {
                let mut steps = Vec::new();
                if let ProposalRefusal::Moved { now } = refused
                    && let Some(Some(Ok(shown))) = self
                        .proposals
                        .review
                        .as_mut()
                        .map(|review| review.shown.as_mut())
                {
                    shown.count = now;
                    steps.extend(self.draw_proposal());
                    steps.push(Step::Ask(Request::ReviewProposal(id)));
                }
                steps.push(refusal(&refused));
                steps
            }
        }
    }

    /// `id` is no longer waiting: the review moves to the one after it, or closes on the last.
    fn decided(&mut self, id: ProposalId) -> Vec<Step> {
        self.proposals.waiting.retain(|proposal| proposal.id != id);
        let mut steps = self.say_waiting();
        let left = self.proposals.waiting.len();
        let Some(review) = self.proposals.review.as_mut() else {
            return steps;
        };
        if left == 0 {
            steps.extend(self.close_proposals());
            return steps;
        }
        review.at = review.at.min(left - 1);
        steps.extend(self.review_current());
        steps
    }

    fn review_current(&mut self) -> Vec<Step> {
        let Some(review) = self.proposals.review.as_mut() else {
            return Vec::new();
        };
        review.shown = None;
        review.deciding = false;
        match self.proposals.current() {
            Some(id) => vec![Step::Ask(Request::ReviewProposal(id))],
            None => vec![Step::Show(Intent::ProposalReview(Some(Box::new(
                proposal::nothing_waiting(self.keymap()),
            ))))],
        }
    }

    fn say_waiting(&mut self) -> Vec<Step> {
        let count = self.proposals.waiting.len();
        let line = (count > 0).then(|| proposal::waiting(count));
        if self.proposals.said.as_ref() == Some(&line) {
            return Vec::new();
        }
        self.proposals.said = Some(line.clone());
        vec![Step::Show(Intent::ProposalsWaiting(line))]
    }

    fn close_proposals(&mut self) -> Vec<Step> {
        self.proposals.review = None;
        self.surfaces.dismiss(SurfaceKind::Proposal);
        let mut steps = vec![
            Step::Show(Intent::ProposalReview(None)),
            Step::Show(Intent::CloseSurface(SurfaceKind::Proposal)),
        ];
        if !self.has_surface() {
            steps.push(Step::Show(Intent::KeyboardHome));
        }
        steps
    }

    pub(crate) fn forget_proposal_review(&mut self) {
        self.proposals.review = None;
    }

    fn draw_proposal(&self) -> Vec<Step> {
        let Some(review) = self.proposals.review.as_ref() else {
            return Vec::new();
        };
        let of = self.proposals.waiting.len();
        let view = match review.shown.as_ref() {
            None => return Vec::new(),
            Some(Ok(shown)) => proposal::review(shown, review.at, of, self.keymap(), &self.now()),
            Some(Err(refused)) => proposal::unreadable(review.at, of, refused, self.keymap()),
        };
        vec![Step::Show(Intent::ProposalReview(Some(Box::new(view))))]
    }
}

fn refusal(refused: &ProposalRefusal) -> Step {
    Step::Show(Intent::Toast {
        text: proposal::refused(refused),
        kind: ToastKind::Notice,
    })
}

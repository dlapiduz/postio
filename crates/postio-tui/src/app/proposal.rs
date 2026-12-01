//! A cleanup proposal's review over the list: its keys and buttons are the controller's commands.

use crossterm::event::KeyEvent;
use postio_core::CommandId;
use postio_focus::{Input as Told, Intent};
use postio_ui::keymap::{KeyContext, Outcome};
use postio_ui::proposal::ReviewView;

use super::{App, Effect};

impl App {
    pub fn proposal(&self) -> Option<&ReviewView> {
        self.surfaces.proposal.as_ref()
    }

    pub(super) fn show_proposal_intent(
        &mut self,
        intent: Intent,
    ) -> Result<Vec<Effect>, Box<Intent>> {
        match intent {
            Intent::ProposalsWaiting(line) => self.surfaces.proposals_waiting = line,
            Intent::ProposalReview(view) => self.surfaces.proposal = view.map(|view| *view),
            other => return Err(Box::new(other)),
        }
        Ok(vec![Effect::Redraw])
    }

    pub(super) fn proposal_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        let Outcome::Command(id) = self.keys.press(key, KeyContext::Proposal, false) else {
            return Vec::new();
        };
        match id.parse::<CommandId>() {
            Ok(command) => self.tell(Told::Command(command)),
            Err(_) => Vec::new(),
        }
    }

    pub(super) fn proposal_click(&mut self, index: usize) -> Vec<Effect> {
        let command = self
            .surfaces
            .proposal
            .as_ref()
            .and_then(|view| view.buttons.get(index))
            .map(|button| button.command);
        match command {
            Some(command) => self.tell(Told::Command(command)),
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{Input, update};
    use crate::test_support::{app, asked, press_keys, row, screen, show_rows};
    use postio_focus::{Reply, Request};
    use postio_model::proposal::{Proposal, ProposalReview, ProposalState};
    use postio_model::{AccountId, ProposalId};

    fn proposal() -> Proposal {
        Proposal {
            id: ProposalId::new(1),
            account: AccountId::new(1),
            query: "from:news@example.com".to_owned(),
            proposed: 42,
            created_at: "2026-09-26T09:00:00Z".parse().unwrap(),
            state: ProposalState::Waiting,
        }
    }

    #[test]
    fn g_p_reviews_what_waits_and_hash_accepts_the_count_shown() {
        let mut app = app((100, 30));
        show_rows(&mut app, &[row(0), row(1)]);
        let heard = update(&mut app, Input::Host(postio_core::Event::ProposalsChanged));
        let (ticket, _) = asked(&heard)
            .into_iter()
            .find(|(_, request)| *request == Request::Proposals)
            .expect("what waits is read");
        update(
            &mut app,
            Input::FocusReply(ticket, Reply::Proposals(Ok(vec![proposal()]))),
        );
        let drawn = screen(100, 30, &app);
        assert!(drawn.contains("1 cleanup proposal"), "{drawn}");

        let opened = press_keys(&mut app, "gp");
        let (ticket, request) = asked(&opened).into_iter().next().expect("reviewed");
        assert_eq!(request, Request::ReviewProposal(ProposalId::new(1)));
        update(
            &mut app,
            Input::FocusReply(
                ticket,
                Reply::ProposalReview {
                    id: ProposalId::new(1),
                    answer: Ok(Box::new(ProposalReview {
                        proposal: proposal(),
                        count: 42,
                        range: None,
                        senders: vec![("news@example.com".to_owned(), 42)],
                        samples: Vec::new(),
                        flagged: 2,
                        replied: 0,
                        attachments: 0,
                    })),
                },
            ),
        );
        let drawn = screen(100, 30, &app);
        assert!(drawn.contains("Delete 42 messages"), "{drawn}");
        assert!(drawn.contains("2 are flagged"), "{drawn}");

        let accept = press_keys(&mut app, "#");
        assert!(
            asked(&accept).iter().any(|(_, request)| *request
                == Request::AcceptProposal {
                    id: ProposalId::new(1),
                    expect: 42
                }),
            "{accept:?}"
        );
    }
}

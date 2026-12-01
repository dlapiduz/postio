use crate::search_support::{List, asks, run, shown};
use postio_config::paths::Platform;
use postio_core::{CommandId, Event};
use postio_focus::{
    Effect, FocusController, Input, Intent, Policy, Reply, Request, SurfaceKind, Ticket, ToastKind,
};
use postio_model::proposal::{Proposal, ProposalRefusal, ProposalReview, ProposalState};
use postio_model::{AccountId, ProposalId};
use postio_ui::keymap::KeyContext;
use postio_ui::proposal::ReviewView;

fn proposal(id: i64, proposed: u64) -> Proposal {
    Proposal {
        id: ProposalId::new(id),
        account: AccountId::new(1),
        query: "from:news@example.com".to_owned(),
        proposed,
        created_at: "2026-09-26T09:00:00Z".parse().unwrap(),
        state: ProposalState::Waiting,
    }
}

fn review_of(proposal: Proposal, count: u64) -> ProposalReview {
    ProposalReview {
        proposal,
        count,
        range: None,
        senders: vec![("news@example.com".to_owned(), 3)],
        samples: Vec::new(),
        flagged: 1,
        replied: 0,
        attachments: 0,
    }
}

fn linux() -> FocusController {
    FocusController::new(Policy::for_platform(Platform::Freedesktop))
}

fn the_one(effects: &[Effect]) -> (Ticket, Request) {
    let mut asked = asks(effects);
    assert_eq!(asked.len(), 1, "asked {asked:?}");
    asked.remove(0)
}

fn waiting_line(effects: &[Effect]) -> Option<Option<String>> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::ProposalsWaiting(line) => Some(line),
        _ => None,
    })
}

fn drawn(effects: &[Effect]) -> Option<Option<ReviewView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::ProposalReview(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

fn toast(effects: &[Effect]) -> Option<String> {
    shown(effects).into_iter().find_map(|intent| match intent {
        Intent::Toast { text, .. } => Some(text),
        _ => None,
    })
}

/// Two wait; `g p` opens the first, as Postio counted it now.
fn opened(focus: &mut FocusController, rows: &List) -> ReviewView {
    let heard = focus.handle_on(Input::Event(Event::ProposalsChanged), rows);
    let (ticket, asked) = the_one(&heard);
    assert_eq!(asked, Request::Proposals);
    let read = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::Proposals(Ok(vec![proposal(1, 42), proposal(2, 5)])),
        ),
        rows,
    );
    assert_eq!(
        waiting_line(&read),
        Some(Some("2 cleanup proposals".to_owned()))
    );
    let open = run(focus, CommandId::GoToProposals, rows);
    let (ticket, asked) = the_one(&open);
    assert_eq!(asked, Request::ReviewProposal(ProposalId::new(1)));
    let reviewed = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ProposalReview {
                id: ProposalId::new(1),
                answer: Ok(Box::new(review_of(proposal(1, 42), 42))),
            },
        ),
        rows,
    );
    assert_eq!(focus.key_context(), KeyContext::Proposal);
    drawn(&reviewed).flatten().expect("the review is drawn")
}

#[test]
fn g_p_opens_the_first_waiting_proposal_as_counted_now() {
    let rows = List::of(3);
    let mut focus = linux();
    let view = opened(&mut focus, &rows);
    assert_eq!(view.title, "Cleanup proposal 1 of 2");
    assert_eq!(view.count, "Delete 42 messages");
    assert_eq!(view.warnings, ["1 is flagged"]);
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Proposal));
}

#[test]
fn accepting_deletes_the_shown_count_and_moves_to_the_next() {
    let rows = List::of(3);
    let mut focus = linux();
    let _ = opened(&mut focus, &rows);
    let accept = run(&mut focus, CommandId::AcceptProposal, &rows);
    let (ticket, asked) = the_one(&accept);
    assert_eq!(
        asked,
        Request::AcceptProposal {
            id: ProposalId::new(1),
            expect: 42
        }
    );
    let accepted = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ProposalAccepted {
                id: ProposalId::new(1),
                answer: Ok(()),
            },
        ),
        &rows,
    );
    assert_eq!(
        waiting_line(&accepted),
        Some(Some("1 cleanup proposal".to_owned()))
    );
    let (_, next) = the_one(&accepted);
    assert_eq!(next, Request::ReviewProposal(ProposalId::new(2)));
}

#[test]
fn a_stale_accept_is_refused_and_redraws_the_new_count() {
    let rows = List::of(3);
    let mut focus = linux();
    let _ = opened(&mut focus, &rows);
    let accept = run(&mut focus, CommandId::AcceptProposal, &rows);
    let (ticket, _) = the_one(&accept);
    let refused = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ProposalAccepted {
                id: ProposalId::new(1),
                answer: Err(ProposalRefusal::Moved { now: 45 }),
            },
        ),
        &rows,
    );
    let view = drawn(&refused).flatten().expect("redrawn");
    assert_eq!(view.count, "Delete 45 messages");
    assert_eq!(view.moved.as_deref(), Some("Proposed as 42; 45 match now"));
    assert_eq!(
        toast(&refused),
        Some(postio_ui::proposal::refused(&ProposalRefusal::Moved {
            now: 45
        }))
    );
    let again = run(&mut focus, CommandId::AcceptProposal, &rows);
    let (_, asked) = asks(&again)
        .into_iter()
        .find(|(_, asked)| matches!(asked, Request::AcceptProposal { .. }))
        .expect("accepting again");
    assert_eq!(
        asked,
        Request::AcceptProposal {
            id: ProposalId::new(1),
            expect: 45
        },
        "the count the person now sees is the one expected"
    );
}

#[test]
fn dismissing_the_last_closes_the_review_and_escape_leaves_it_waiting() {
    let rows = List::of(3);
    let mut focus = linux();
    let _ = opened(&mut focus, &rows);
    let later = run(&mut focus, CommandId::Back, &rows);
    assert_eq!(drawn(&later), Some(None));
    assert!(asks(&later).is_empty(), "Escape decides nothing");
    assert!(shown(&later).contains(&Intent::CloseSurface(SurfaceKind::Proposal)));

    let mut focus = linux();
    let heard = focus.handle_on(Input::Event(Event::ProposalsChanged), &rows);
    let (ticket, _) = the_one(&heard);
    let _ = focus.handle_on(
        Input::Reply(ticket, Reply::Proposals(Ok(vec![proposal(1, 42)]))),
        &rows,
    );
    let open = run(&mut focus, CommandId::GoToProposals, &rows);
    let (ticket, _) = the_one(&open);
    let _ = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ProposalReview {
                id: ProposalId::new(1),
                answer: Ok(Box::new(review_of(proposal(1, 42), 42))),
            },
        ),
        &rows,
    );
    let dismiss = run(&mut focus, CommandId::DismissProposal, &rows);
    let (ticket, asked) = the_one(&dismiss);
    assert_eq!(asked, Request::DismissProposal(ProposalId::new(1)));
    let dismissed = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::ProposalDismissed {
                id: ProposalId::new(1),
                answer: Ok(()),
            },
        ),
        &rows,
    );
    assert_eq!(waiting_line(&dismissed), Some(None));
    assert_eq!(drawn(&dismissed), Some(None));
    assert!(shown(&dismissed).iter().any(|intent| matches!(
        intent,
        Intent::Toast { text, kind: ToastKind::Notice } if text == postio_ui::proposal::DISMISSED
    )));
    assert_eq!(focus.top_surface(), None);
}

#[test]
fn g_p_with_nothing_waiting_says_so() {
    let rows = List::of(3);
    let mut focus = linux();
    let open = run(&mut focus, CommandId::GoToProposals, &rows);
    assert!(asks(&open).is_empty());
    let view = drawn(&open).flatten().expect("drawn");
    assert_eq!(
        view.empty.map(|(line, _)| line).as_deref(),
        Some(postio_ui::proposal::NOTHING_WAITING)
    );
}

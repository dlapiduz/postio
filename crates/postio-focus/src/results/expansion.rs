use postio_model::{MessageId, ThreadId, ThreadView};
use postio_search::results::{ConversationMatch, ConversationOrder, ResultsTab};
use postio_ui::search_view::ResultChild;

use super::*;
use crate::feed::Step;
use crate::{FocusController, Intent, Request};

#[derive(Debug)]
pub(crate) struct ResultExpansion {
    anchor: u64,
    thread: ThreadId,
    stamp: u64,
    matches: Option<Vec<ConversationMatch>>,
    view: Option<ThreadView>,
    children: Vec<ResultChild>,
    focused: Option<usize>,
}

impl Results {
    /// `None` when it is not a thread of several messages. Any other expansion is folded.
    pub(super) fn expand_at(&mut self, position: u64, stamp: u64) -> Option<(Request, Request)> {
        if self.tab != ResultsTab::Conversations {
            return None;
        }
        let (hit, _, _) = self.hit_at(position)?;
        let thread = thread_of(hit).filter(|_| hit.messages > 1)?;
        let key = hit.key;
        self.expansion = Some(ResultExpansion {
            anchor: position,
            thread,
            stamp,
            matches: None,
            view: None,
            children: Vec::new(),
            focused: None,
        });
        Some((
            Request::QuickLookMatches {
                query: self.parsed.clone(),
                key,
                stamp,
            },
            Request::ReadThread(thread),
        ))
    }

    pub(super) fn expansion_matches(
        &mut self,
        stamp: u64,
        answer: &Result<Vec<ConversationMatch>, String>,
        now: jiff::ZonedDateTime,
    ) -> Option<bool> {
        let expansion = self.expansion.as_mut().filter(|each| each.stamp == stamp)?;
        match answer {
            Ok(matches) => expansion.matches = Some(matches.clone()),
            Err(error) => {
                tracing::debug!(%error, "the matches of an expanded result could not be read");
                self.expansion = None;
                return Some(false);
            }
        }
        Some(self.compose_children(now))
    }

    pub(crate) fn expansion_thread(
        &mut self,
        thread: ThreadId,
        view: Option<&ThreadView>,
        now: jiff::ZonedDateTime,
    ) -> bool {
        let Some(expansion) = self.expansion.as_mut().filter(|each| each.thread == thread) else {
            return false;
        };
        let Some(view) = view else {
            self.expansion = None;
            return false;
        };
        expansion.view = Some(view.clone());
        self.compose_children(now)
    }

    fn compose_children(&mut self, now: jiff::ZonedDateTime) -> bool {
        let Some(expansion) = self.expansion.as_mut() else {
            return false;
        };
        let (Some(matches), Some(view)) = (&expansion.matches, &expansion.view) else {
            return false;
        };
        let children = postio_ui::search_view::children(view, matches, now);
        if children == expansion.children {
            return false;
        }
        expansion.children = children;
        expansion.focused = None;
        true
    }

    pub(crate) fn splice(&self) -> Option<ResultSplice> {
        let expansion = self
            .expansion
            .as_ref()
            .filter(|each| !each.children.is_empty())?;
        Some(ResultSplice {
            anchor: expansion.anchor,
            children: expansion.children.clone(),
            focused: expansion.focused.map(|child| child as u32),
        })
    }

    pub(crate) fn draw_splice(&self) -> Vec<Step> {
        vec![Step::Show(Intent::ResultSplice(
            self.splice().map(Box::new),
        ))]
    }

    pub(crate) fn focused_child(&self) -> Option<u32> {
        self.expansion
            .as_ref()
            .and_then(|each| each.focused)
            .map(|child| child as u32)
    }

    pub(super) fn unfocus_child(&mut self) {
        if let Some(expansion) = self.expansion.as_mut() {
            expansion.focused = None;
        }
    }

    fn step_children(&mut self, by: i64) -> ChildStep {
        let Some(cursor) = self.cursor else {
            return ChildStep::NotMine;
        };
        let rows = self.rows();
        let Some(expansion) = self.expansion.as_mut() else {
            return ChildStep::NotMine;
        };
        let marks: Vec<usize> = expansion
            .children
            .iter()
            .enumerate()
            .filter_map(|(at, child)| matches!(child, ResultChild::Match { .. }).then_some(at))
            .collect();
        let (Some(&first), Some(&last)) = (marks.first(), marks.last()) else {
            return ChildStep::NotMine;
        };
        let to = |focus: usize, cursor: Option<u64>| ChildStep::To {
            focus: Some(focus as u32),
            cursor,
        };
        match expansion.focused {
            Some(at) => {
                let place = marks.iter().position(|mark| *mark == at).unwrap_or(0);
                if by > 0 {
                    match marks.get(place + 1) {
                        Some(&next) => {
                            expansion.focused = Some(next);
                            to(next, None)
                        }
                        None if cursor + 1 >= rows => ChildStep::Stay,
                        None => ChildStep::NotMine,
                    }
                } else if place > 0 {
                    expansion.focused = Some(marks[place - 1]);
                    to(marks[place - 1], None)
                } else {
                    expansion.focused = None;
                    ChildStep::To {
                        focus: None,
                        cursor: None,
                    }
                }
            }
            None if by > 0 && cursor == expansion.anchor => {
                expansion.focused = Some(first);
                to(first, None)
            }
            None if by < 0 && cursor == expansion.anchor + 1 => {
                expansion.focused = Some(last);
                self.cursor = Some(expansion.anchor);
                to(last, Some(expansion.anchor))
            }
            None => ChildStep::NotMine,
        }
    }

    pub(crate) fn opened_child(
        &self,
    ) -> Option<(MessageId, crate::walk::ThreadMatches, ThreadView)> {
        let expansion = self.expansion.as_ref()?;
        let ResultChild::Match { message, .. } = expansion.children.get(expansion.focused?)? else {
            return None;
        };
        let messages: Vec<MessageId> = expansion
            .children
            .iter()
            .filter_map(|child| match child {
                ResultChild::Match { message, .. } => Some(*message),
                ResultChild::Gap { .. } => None,
            })
            .collect();
        let at = messages.iter().position(|each| each == message)?;
        Some((
            *message,
            crate::walk::ThreadMatches {
                query: self.parsed.clone(),
                messages,
                at,
            },
            expansion.view.clone()?,
        ))
    }

    fn wants_default(&mut self) -> bool {
        if self.default_done || self.expansion.is_some() {
            return false;
        }
        let Some(top) = self.top.as_ref().filter(|_| self.top_len() > 0) else {
            return false;
        };
        self.default_done = true;
        self.order == ConversationOrder::BestMatch
            && self.tab == ResultsTab::Conversations
            && top.first().and_then(matched_messages).is_some()
    }
}

enum ChildStep {
    NotMine,
    Stay,
    To {
        focus: Option<u32>,
        cursor: Option<u64>,
    },
}

impl FocusController {
    pub(super) fn results_step(&mut self, by: i64) -> Vec<Step> {
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        let before = results.focused_child();
        if by.abs() == 1 {
            match results.step_children(by) {
                ChildStep::Stay => return Vec::new(),
                ChildStep::To { focus, cursor } => {
                    let mut steps: Vec<Step> = cursor
                        .map(|position| Step::Show(Intent::ResultsCursor(position)))
                        .into_iter()
                        .collect();
                    steps.push(Step::Show(Intent::ResultChildFocus(focus)));
                    return steps;
                }
                ChildStep::NotMine => {}
            }
        }
        let moved = results.step(by);
        let mut steps = Vec::new();
        if moved.is_some() && before.is_some() {
            steps.push(Step::Show(Intent::ResultChildFocus(None)));
        }
        steps.extend(cursor_moved(moved));
        steps
    }

    pub(super) fn default_expansion(&mut self) -> Vec<Step> {
        if !self.results.as_mut().is_some_and(Results::wants_default) {
            return Vec::new();
        }
        self.expand_row(0)
    }

    pub(super) fn expand_result(&mut self) -> Vec<Step> {
        let Some(position) = self.results.as_ref().and_then(|results| results.cursor) else {
            return Vec::new();
        };
        if self
            .results
            .as_ref()
            .and_then(|results| results.expansion.as_ref())
            .is_some_and(|each| each.anchor == position)
        {
            return Vec::new();
        }
        self.expand_row(position)
    }

    fn expand_row(&mut self, position: u64) -> Vec<Step> {
        let stamp = self.stamp();
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        let folded = results.expansion.take().is_some();
        let mut steps = Vec::new();
        if folded {
            steps.push(Step::Show(Intent::ResultChildFocus(None)));
            steps.push(Step::Show(Intent::ResultSplice(None)));
        }
        if let Some((matches, thread)) = results.expand_at(position, stamp) {
            steps.push(Step::Ask(matches));
            steps.push(Step::Ask(thread));
        }
        steps
    }

    pub(super) fn collapse_result(&mut self) -> Vec<Step> {
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        let Some(expansion) = results.expansion.take() else {
            return Vec::new();
        };
        let mut steps = Vec::new();
        if expansion.focused.is_some() {
            steps.push(Step::Show(Intent::ResultChildFocus(None)));
        }
        steps.push(Step::Show(Intent::ResultSplice(None)));
        steps
    }

    pub(crate) fn result_thread_read(
        &mut self,
        thread: ThreadId,
        view: Option<&ThreadView>,
    ) -> Vec<Step> {
        let now = self
            .pickers
            .clock
            .clone()
            .unwrap_or_else(postio_ui::clock::now);
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        if results.expansion_thread(thread, view, now) {
            results.draw_splice()
        } else {
            Vec::new()
        }
    }

    pub(crate) fn results_returned(&mut self) -> Vec<Step> {
        let Some(results) = self.results.as_mut() else {
            return Vec::new();
        };
        results.opening = None;
        let Some(expansion) = results.expansion.as_ref() else {
            return Vec::new();
        };
        let (Some(child), anchor) = (expansion.focused, expansion.anchor) else {
            return Vec::new();
        };
        vec![
            Step::Show(Intent::ResultsCursor(anchor)),
            Step::Show(Intent::ResultChildFocus(Some(child as u32))),
        ]
    }
}

use postio_client::protocol::{CatchUpReply, ThreadSummarySource};
use postio_core::CommandId;
use postio_model::summary::ThreadSynopsis;
use postio_model::{MessageId, ThreadId};
use postio_ui::hints;
use postio_ui::thread_summary as words;

use crate::bar::Hit;
use crate::cursor::Rows;
use crate::feed::Step;
use crate::thread_summary::{ThreadSummaryBody, ThreadSummaryView};
use crate::{FocusController, Intent, Reply, Request};

#[derive(Debug)]
pub(crate) struct Brief {
    stamp: u64,
    focused: Option<usize>,
    state: State,
}

#[derive(Debug)]
enum State {
    Waiting,
    Notice(String),
    Ready {
        synopsis: ThreadSynopsis,
        model: String,
        sources: Vec<ThreadSummarySource>,
        threads: Vec<(MessageId, ThreadId)>,
        since: String,
        covered: u32,
        total: u32,
    },
}

impl FocusController {
    fn catching_up(&self) -> bool {
        let config = &self.states.config;
        config
            .model_for(postio_config::ModelFeature::CatchUp)
            .is_some()
            && config
                .model_for(postio_config::ModelFeature::ThreadSummary)
                .is_some()
    }

    pub(crate) fn brief_command(&mut self, id: CommandId, _rows: &dyn Rows) -> Option<Vec<Step>> {
        if id == CommandId::CatchMeUp {
            return Some(if self.catching_up() {
                self.start_brief()
            } else {
                Vec::new()
            });
        }
        let reading = self.surfaces.reading().is_some();
        let ready = matches!(self.brief.as_ref()?.state, State::Ready { .. });
        match id {
            CommandId::Back if !reading => {
                self.brief = None;
                Some(vec![Step::Show(Intent::CatchUp(None))])
            }
            CommandId::NextInConversation | CommandId::PrevInConversation if !reading && ready => {
                let count = self.brief_lines().len();
                let brief = self.brief.as_mut()?;
                brief.focused = match (id, brief.focused) {
                    (CommandId::NextInConversation, None) => Some(0),
                    (CommandId::NextInConversation, Some(at)) => Some((at + 1) % count.max(1)),
                    (_, None) => count.checked_sub(1),
                    (_, Some(at)) => Some((at + count - 1) % count.max(1)),
                };
                Some(self.draw_brief())
            }
            CommandId::OpenMessage
                if !reading && ready && self.brief.as_ref()?.focused.is_some() =>
            {
                Some(self.open_brief_line())
            }
            _ => None,
        }
    }

    fn start_brief(&mut self) -> Vec<Step> {
        let stamp = self.stamp();
        self.brief = Some(Brief {
            stamp,
            focused: None,
            state: State::Waiting,
        });
        let mut steps = self.draw_brief();
        steps.push(Step::Ask(Request::CatchUp { stamp }));
        steps
    }

    pub(crate) fn caught_up(
        &mut self,
        stamp: u64,
        answer: Result<CatchUpReply, String>,
    ) -> Vec<Step> {
        let now = self.now();
        let Some(brief) = self.brief.as_mut().filter(|brief| brief.stamp == stamp) else {
            return Vec::new();
        };
        match answer {
            Ok(CatchUpReply::Written {
                synopsis,
                model,
                sources,
                threads,
                since,
                covered,
                total,
            }) => {
                brief.state = State::Ready {
                    synopsis,
                    model,
                    sources,
                    threads,
                    since: postio_ui::row::timestamp(since, now),
                    covered,
                    total,
                };
            }
            Ok(CatchUpReply::Nothing { since, .. }) => {
                let when = postio_ui::row::timestamp(since, now);
                brief.state = State::Notice(words::nothing_new(&when));
            }
            Ok(CatchUpReply::NotAnswering { at }) => {
                brief.state = State::Notice(words::not_answering(&at));
            }
            Ok(CatchUpReply::Off) | Err(_) => {
                self.brief = None;
                return vec![Step::Show(Intent::CatchUp(None))];
            }
        }
        self.draw_brief()
    }

    fn brief_lines(&self) -> Vec<(MessageId, u32)> {
        match self.brief.as_ref().map(|brief| &brief.state) {
            Some(State::Ready { synopsis, .. }) => words::ordered(synopsis)
                .iter()
                .map(|statement| (statement.reference.message, statement.reference.number))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn open_brief_line(&mut self) -> Vec<Step> {
        let Some(brief) = self.brief.as_ref() else {
            return Vec::new();
        };
        let State::Ready {
            synopsis,
            model,
            sources,
            threads,
            ..
        } = &brief.state
        else {
            return Vec::new();
        };
        let ordered = words::ordered(synopsis);
        let Some(statement) = brief.focused.and_then(|at| ordered.get(at)).copied() else {
            return Vec::new();
        };
        let mut found: Vec<Hit> = Vec::new();
        for line in &ordered {
            let message = line.reference.message;
            if !found.iter().any(|hit| hit.message == message) {
                found.push(Hit {
                    message,
                    thread: threads
                        .iter()
                        .find(|(member, _)| *member == message)
                        .map(|(_, thread)| *thread),
                });
            }
        }
        let message = statement.reference.message;
        let passage = ThreadSynopsis {
            statements: vec![statement.clone()],
            newest: message,
            used: 1,
            messages: 1,
        };
        let (model, sources) = (model.clone(), sources.clone());
        self.bar.found = found;
        self.bar.held = None;
        let mut steps = self.show_hit(message);
        steps.extend(self.passage_over(message, passage, model, sources));
        steps
    }

    pub(crate) fn draw_brief(&self) -> Vec<Step> {
        let Some(brief) = &self.brief else {
            return Vec::new();
        };
        let keymap = self.keymap();
        let (title, body, footer) = match &brief.state {
            State::Waiting => (
                None,
                ThreadSummaryBody::Waiting(words::WAITING.to_owned()),
                None,
            ),
            State::Notice(said) => (None, ThreadSummaryBody::Notice(said.clone()), None),
            State::Ready {
                synopsis,
                model,
                since,
                covered,
                total,
                ..
            } => (
                Some(words::brief_title(since, synopsis)),
                ThreadSummaryBody::Sections {
                    sections: words::brief_sections(synopsis),
                    focused: brief.focused.and_then(|at| u32::try_from(at).ok()),
                },
                Some(words::catch_up_footer(model, *covered, *total)),
            ),
        };
        let wanted: &[(&'static str, CommandId)] = if brief.focused.is_some() {
            &[
                ("Open", CommandId::OpenMessage),
                ("Next line", CommandId::NextInConversation),
                ("Previous line", CommandId::PrevInConversation),
                ("Close", CommandId::Back),
            ]
        } else if matches!(brief.state, State::Ready { .. }) {
            &[
                ("Next line", CommandId::NextInConversation),
                ("Close", CommandId::Back),
            ]
        } else {
            &[("Close", CommandId::Back)]
        };
        let keys = wanted
            .iter()
            .filter_map(|(words, id)| Some((*words, hints::key(keymap, *id)?)))
            .collect();
        vec![Step::Show(Intent::CatchUp(Some(Box::new(
            ThreadSummaryView {
                message: MessageId::new(0),
                title,
                body,
                footer,
                keys,
                reference: None,
            },
        ))))]
    }

    pub(crate) fn brief_reply(&mut self, reply: Reply) -> Vec<Step> {
        match reply {
            Reply::CaughtUp { stamp, answer } => self.caught_up(stamp, answer),
            _ => Vec::new(),
        }
    }
}

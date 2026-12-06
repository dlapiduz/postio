use postio_client::protocol::{ThreadSummaryReply, ThreadSummarySource};
use postio_core::CommandId;
use postio_model::MessageId;
use postio_model::summary::ThreadSynopsis;
use postio_ui::hints;
use postio_ui::thread_summary as words;

use crate::cursor::Rows;
use crate::feed::Step;
use crate::{FocusController, Intent, Reply, Request};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummaryView {
    pub message: MessageId,
    pub title: Option<String>,
    pub body: ThreadSummaryBody,
    pub footer: Option<String>,
    /// What each key does here, as the registry binds it.
    pub keys: Vec<(&'static str, String)>,
    pub reference: Option<(MessageId, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadSummaryBody {
    Waiting(String),
    Notice(String),
    Sections {
        sections: Vec<words::Section>,
        focused: Option<u32>,
    },
    Passage {
        title: String,
        quote: String,
    },
}

#[derive(Debug)]
pub(crate) struct Window {
    message: MessageId,
    stamp: u64,
    state: State,
    focused: usize,
    passage: bool,
    sent: Option<Sent>,
    from_brief: bool,
}

#[derive(Debug)]
enum Sent {
    Asked(u64),
    Said(Option<String>),
}

#[derive(Debug)]
enum State {
    Unasked,
    Waiting,
    Notice(String),
    Ready {
        synopsis: ThreadSynopsis,
        model: String,
        sources: Vec<ThreadSummarySource>,
    },
}

impl FocusController {
    fn summarising(&self) -> bool {
        self.states
            .config
            .model_for(postio_config::ModelFeature::ThreadSummary)
            .is_some()
    }

    pub(crate) fn thread_summary_command(
        &mut self,
        id: CommandId,
        rows: &dyn Rows,
    ) -> Option<Vec<Step>> {
        let Some(window) = self.thread_summary.as_mut() else {
            return match id {
                CommandId::SummariseThread => Some(self.summarise(rows, false)),
                CommandId::ShowModelInput => Some(self.summarise(rows, true)),
                _ => None,
            };
        };
        if id == CommandId::ShowModelInput {
            let stamp = self.stamp();
            if let Some(window) = self.thread_summary.as_mut() {
                window.sent = Some(Sent::Asked(stamp));
            }
            let mut steps = self.draw_thread_summary();
            steps.push(Step::Ask(Request::ModelInput { stamp }));
            return Some(steps);
        }
        if window.sent.is_some() && id == CommandId::Back {
            window.sent = None;
            if matches!(window.state, State::Unasked) {
                self.thread_summary = None;
                return Some(vec![Step::Show(Intent::ThreadSummary(None))]);
            }
            return Some(self.draw_thread_summary());
        }
        if window.sent.is_some() && id != CommandId::SummariseThread {
            return None;
        }
        let (mut cited, mut returning) = (false, None);
        let ready = matches!(window.state, State::Ready { .. });
        let count = match &window.state {
            State::Ready { synopsis, .. } => synopsis.statements.len(),
            _ => 0,
        };
        match id {
            CommandId::NextInConversation | CommandId::PrevInConversation
                if ready && !window.passage =>
            {
                let by = if id == CommandId::NextInConversation {
                    1
                } else {
                    count.saturating_sub(1)
                };
                window.focused = (window.focused + by) % count.max(1);
            }
            CommandId::OpenMessage if ready && !window.passage => {
                window.passage = true;
                cited = true;
            }
            // A passage opened from the brief has nothing behind it: Back leaves the message too.
            CommandId::Back if window.from_brief => return None,
            CommandId::Back if window.passage => {
                window.passage = false;
                returning = Some(window.message);
            }
            CommandId::Back | CommandId::SummariseThread => {
                self.thread_summary = None;
                return Some(vec![Step::Show(Intent::ThreadSummary(None))]);
            }
            _ => return None,
        }
        let mut steps = Vec::new();
        let target = if cited {
            self.cited_message()
        } else {
            returning
        };
        if let Some(index) = target.and_then(|message| self.walk_index_of(message)) {
            steps.extend(self.walk_show(index));
        }
        steps.extend(self.draw_thread_summary());
        Some(steps)
    }

    pub(crate) fn passage_over(
        &mut self,
        message: MessageId,
        synopsis: ThreadSynopsis,
        model: String,
        sources: Vec<ThreadSummarySource>,
    ) -> Vec<Step> {
        let stamp = self.stamp();
        self.thread_summary = Some(Window {
            message,
            stamp,
            state: State::Ready {
                synopsis,
                model,
                sources,
            },
            focused: 0,
            passage: true,
            sent: None,
            from_brief: true,
        });
        self.draw_thread_summary()
    }

    fn cited_message(&self) -> Option<MessageId> {
        let window = self.thread_summary.as_ref()?;
        let State::Ready { synopsis, .. } = &window.state else {
            return None;
        };
        words::ordered(synopsis)
            .get(window.focused)
            .map(|statement| statement.reference.message)
    }

    pub(crate) fn put_thread_summary_away(&mut self) -> Option<Step> {
        self.thread_summary
            .take()
            .map(|_| Step::Show(Intent::ThreadSummary(None)))
    }

    fn summarise(&mut self, rows: &dyn Rows, only_sent: bool) -> Vec<Step> {
        if !self.summarising() {
            return Vec::new();
        }
        let mut steps = Vec::new();
        let message = match self.surfaces.reading() {
            Some(message) => message,
            None => {
                let Some(position) = self.cursor.position() else {
                    return Vec::new();
                };
                let Some(row) = rows.facts(position) else {
                    return Vec::new();
                };
                if row.digest || row.writes {
                    return Vec::new();
                }
                steps.extend(self.open_at(position, rows));
                row.id
            }
        };
        let stamp = self.stamp();
        self.thread_summary = Some(Window {
            message,
            stamp,
            state: if only_sent {
                State::Unasked
            } else {
                State::Waiting
            },
            focused: 0,
            passage: false,
            sent: None,
            from_brief: false,
        });
        if only_sent {
            steps.extend(
                self.thread_summary_command(CommandId::ShowModelInput, rows)
                    .unwrap_or_default(),
            );
            return steps;
        }
        steps.extend(self.draw_thread_summary());
        steps.push(Step::Ask(Request::ThreadSummary { message, stamp }));
        steps
    }

    pub(crate) fn thread_summary_reply(&mut self, reply: Reply) -> Vec<Step> {
        let (stamp, answer) = match reply {
            Reply::ThreadSummary { stamp, answer } => (stamp, answer),
            Reply::ModelInput { stamp, text } => {
                if let Some(window) = self.thread_summary.as_mut()
                    && matches!(window.sent, Some(Sent::Asked(asked)) if asked == stamp)
                {
                    window.sent = Some(Sent::Said(text));
                    return self.draw_thread_summary();
                }
                return Vec::new();
            }
            _ => return Vec::new(),
        };
        let Some(window) = self
            .thread_summary
            .as_mut()
            .filter(|window| window.stamp == stamp)
        else {
            return Vec::new();
        };
        window.state = match answer {
            Ok(ThreadSummaryReply::Written {
                synopsis,
                model,
                sources,
            }) => State::Ready {
                synopsis,
                model,
                sources,
            },
            Ok(ThreadSummaryReply::NotAnswering { at }) => State::Notice(words::not_answering(&at)),
            Ok(ThreadSummaryReply::Nothing { .. }) => State::Notice(words::NOTHING.to_owned()),
            Ok(ThreadSummaryReply::Off) | Err(_) => {
                self.thread_summary = None;
                return vec![Step::Show(Intent::ThreadSummary(None))];
            }
        };
        self.draw_thread_summary()
    }

    fn draw_thread_summary(&self) -> Vec<Step> {
        let Some(window) = &self.thread_summary else {
            return Vec::new();
        };
        let keymap = self.keymap();
        let (body, footer) = match &window.state {
            _ if window.sent.is_some() => (
                match &window.sent {
                    Some(Sent::Said(Some(text))) => ThreadSummaryBody::Passage {
                        title: words::SENT.to_owned(),
                        quote: text.clone(),
                    },
                    Some(Sent::Said(None)) => {
                        ThreadSummaryBody::Notice(words::NOTHING_SENT.to_owned())
                    }
                    _ => ThreadSummaryBody::Waiting(words::WAITING.to_owned()),
                },
                None,
            ),
            State::Unasked => (ThreadSummaryBody::Waiting(words::WAITING.to_owned()), None),
            State::Waiting => (ThreadSummaryBody::Waiting(words::WAITING.to_owned()), None),
            State::Notice(said) => (ThreadSummaryBody::Notice(said.clone()), None),
            State::Ready {
                synopsis,
                model,
                sources,
            } => {
                let ordered = words::ordered(synopsis);
                let body = match ordered.get(window.focused).filter(|_| window.passage) {
                    Some(statement) => {
                        let source = sources
                            .iter()
                            .find(|source| source.message == statement.reference.message);
                        let when = source
                            .and_then(|source| source.sent)
                            .map(|sent| postio_ui::row::timestamp(sent, self.now()));
                        ThreadSummaryBody::Passage {
                            title: words::reference_line(
                                statement.reference.number,
                                source.map(|source| source.sender.as_str()),
                                when.as_deref(),
                            ),
                            quote: statement.reference.excerpt.clone(),
                        }
                    }
                    None => ThreadSummaryBody::Sections {
                        sections: words::sections(synopsis),
                        focused: u32::try_from(window.focused).ok(),
                    },
                };
                (
                    body,
                    (!window.from_brief).then(|| words::footer(model, synopsis)),
                )
            }
        };
        let ready = matches!(window.state, State::Ready { .. }) && window.sent.is_none();
        let wanted: &[(&'static str, CommandId)] = if ready && !window.passage {
            &[
                ("Open", CommandId::OpenMessage),
                ("Next statement", CommandId::NextInConversation),
                ("Previous statement", CommandId::PrevInConversation),
                ("What was sent", CommandId::ShowModelInput),
                ("Close", CommandId::Back),
            ]
        } else {
            &[("Back", CommandId::Back)]
        };
        let keys = wanted
            .iter()
            .filter_map(|(words, id)| Some((*words, hints::key(keymap, *id)?)))
            .collect();
        let reference = match (&window.state, window.passage) {
            (State::Ready { synopsis, .. }, true) => words::ordered(synopsis)
                .get(window.focused)
                .map(|statement| {
                    (
                        statement.reference.message,
                        statement.reference.excerpt.clone(),
                    )
                }),
            _ => None,
        };
        vec![Step::Show(Intent::ThreadSummary(Some(Box::new(
            ThreadSummaryView {
                title: None,
                reference,
                message: window.message,
                body,
                footer,
                keys,
            },
        ))))]
    }
}

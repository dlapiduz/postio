#![allow(dead_code)]

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{
    Effect, FocusController, Input, Intent, Policy, PopoverView, QueryView, QuickLookView, Reply,
    Request, ResultsView, RowFacts, Rows, Ticket,
};
use postio_model::{AddressId, EmailAddress, LabelId, MailboxId, MessageId, ThreadId};
use postio_search::facets::{Count, MonthCount, SearchFacets, months_ending};
use postio_search::results::{
    ConversationHit, ConversationKey, ConversationMatch, ConversationOrder, ConversationResults,
    FacetNames, Match, Passage, RankReason, Source,
};

pub struct List {
    pub rows: Vec<RowFacts>,
}

impl List {
    pub fn of(len: i64) -> Self {
        List {
            rows: (0..len)
                .map(|at| RowFacts {
                    id: MessageId::new(100 + at),
                    digest: false,
                    threads: vec![ThreadId::new(500 + at)],
                    writes: false,
                })
                .collect(),
        }
    }
}

impl Rows for List {
    fn len(&self) -> u32 {
        self.rows.len() as u32
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        self.rows.get(position as usize).cloned()
    }
    fn position_of(&self, message: MessageId) -> Option<u32> {
        self.rows
            .iter()
            .position(|row| row.id == message)
            .map(|at| at as u32)
    }
}

pub fn today() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 9, 26, 15, 0, 0).unwrap()
}

pub fn mac() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let _ = focus.handle(Input::Clock(Some(today())));
    focus
}

pub fn shown(effects: &[Effect]) -> Vec<Intent> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Show(intent) => Some(intent.clone()),
            _ => None,
        })
        .collect()
}

pub fn footer_of(effects: &[Effect]) -> Option<postio_ui::scope::FooterView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Footer(view) => Some(view),
            _ => None,
        })
}

pub fn shown_but_the_footer(effects: &[Effect]) -> Vec<Intent> {
    shown(effects)
        .into_iter()
        .filter(|intent| !matches!(intent, Intent::Footer(_)))
        .collect()
}

pub fn asks(effects: &[Effect]) -> Vec<(Ticket, Request)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Ask(ticket, request) => Some((*ticket, request.clone())),
            _ => None,
        })
        .collect()
}

pub fn asked(effects: &[Effect]) -> Vec<Request> {
    asks(effects)
        .into_iter()
        .map(|(_, request)| request)
        .collect()
}

pub fn results_view(effects: &[Effect]) -> Option<ResultsView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::ShowResults(view) => Some(*view),
            _ => None,
        })
}

pub fn query_view(effects: &[Effect]) -> Option<QueryView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Query(view) => Some(view),
            _ => None,
        })
}

pub fn popover_view(effects: &[Effect]) -> Option<Option<PopoverView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Popover(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

pub fn no_results_view(effects: &[Effect]) -> Option<Option<postio_focus::NoResultsView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Relaxations(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

pub fn quick_look_view(effects: &[Effect]) -> Option<Option<QuickLookView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::QuickLook(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

pub fn conversation_matches(key: ConversationKey) -> Vec<ConversationMatch> {
    let ConversationKey::Thread(thread) = key else {
        return Vec::new();
    };
    let n = thread.get() - 2000;
    let best = conversation(n);
    let subject = best.subject.clone().unwrap_or_default();
    let marks =
        postio_search::highlight::find(&subject, &["atlas".to_owned(), "budget".to_owned()]);
    vec![
        ConversationMatch {
            message: Some(MessageId::new(500 + n)),
            from: Some(ben()),
            found: Match {
                source: Source::Body,
                passage: Some(passage_for(MessageId::new(500 + n))),
                when: Some(postio_model::chrono_bridge::to_timestamp(
                    when(n) - chrono::TimeDelta::days(1),
                )),
            },
            to: Vec::new(),
        },
        ConversationMatch {
            message: Some(best.best),
            from: best.from.clone(),
            found: Match {
                source: Source::Body,
                passage: Some(passage_for(best.best)),
                when: Some(postio_model::chrono_bridge::to_timestamp(when(n))),
            },
            to: vec![
                postio_search::results::Addressee {
                    address: EmailAddress::new(Some("Finance team"), "finance@example.com"),
                    own: false,
                },
                postio_search::results::Addressee {
                    address: EmailAddress::new(Some("Sam Doe"), "sam@example.com"),
                    own: true,
                },
            ],
        },
        ConversationMatch {
            message: None,
            from: None,
            found: Match {
                source: Source::Subject,
                passage: Some(Passage {
                    text: subject,
                    ranges: marks,
                    elided_start: false,
                    elided_end: false,
                }),
                when: None,
            },
            to: Vec::new(),
        },
    ]
}

pub fn queries_asked(effects: &[Effect]) -> Vec<String> {
    asked(effects)
        .into_iter()
        .filter_map(|request| match request {
            Request::ResultsPage { query, .. } => Some(query.input().to_owned()),
            _ => None,
        })
        .collect()
}

pub fn run(focus: &mut FocusController, command: CommandId, rows: &List) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), rows)
}

pub fn ada() -> EmailAddress {
    EmailAddress::new(Some("Ada Moreno"), "ada@example.com")
}

pub fn tomas() -> EmailAddress {
    EmailAddress::new(Some("Tom\u{e1}s Reyes"), "tomas@example.com")
}

pub fn you() -> EmailAddress {
    EmailAddress::new(Some("You"), "you@example.com")
}

pub fn ben() -> EmailAddress {
    EmailAddress::new(Some("Ben Adeyemi"), "ben@example.com")
}

pub const CONVERSATIONS: i64 = 120;

pub fn when(n: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 9, 26, 12, 0, 0).unwrap() - chrono::TimeDelta::days(n * 2)
}

pub fn conversation(n: i64) -> ConversationHit {
    let from = if n % 2 == 0 { ada() } else { tomas() };
    ConversationHit {
        key: ConversationKey::Thread(ThreadId::new(2000 + n)),
        best: MessageId::new(1000 + n),
        best_number: if n == 0 { 3 } else { 1 },
        mailbox_id: MailboxId::new(1),
        subject: Some(format!("Atlas budget, part {n}")),
        from: Some(from),
        newest_match: postio_model::chrono_bridge::to_timestamp(when(n)),
        messages: if n == 0 { 3 } else { 1 },
        unread: n == 0,
        has_attachments: n == 0,
        labels: if n == 0 {
            vec![LabelId::new(3)]
        } else {
            Vec::new()
        },
        score: n as f64,
        reasons: match n {
            7 => vec![RankReason::Replied, RankReason::Matches(3)],
            2 => vec![RankReason::Flagged, RankReason::Matches(2)],
            30 => vec![RankReason::FrequentSender, RankReason::InFileName],
            _ => vec![RankReason::Matches(1)],
        },
        matched_messages: match n {
            7 => 3,
            2 => 2,
            30 => 0,
            _ => 1,
        },
        matches: std::iter::once(Match {
            source: if n == 4 { Source::Quoted } else { Source::Body },
            passage: None,
            when: None,
        })
        // The top hit's subject matches too, as the engine reports it, so
        // Quick Look over it draws two cards before its conversation is read.
        .chain((n == 7).then_some(Match {
            source: Source::Subject,
            passage: None,
            when: None,
        }))
        .collect(),
    }
}

pub fn best_match() -> Vec<i64> {
    let mut order = vec![7, 2, 30];
    order.extend((0..CONVERSATIONS).filter(|n| ![7, 2, 30].contains(n)));
    order
}

pub fn months() -> [MonthCount; 12] {
    let firsts = months_ending(postio_model::chrono_bridge::to_date(today().date_naive()));
    firsts.map(|month| MonthCount {
        month,
        conversations: (0..CONVERSATIONS)
            .filter(|n| {
                let day = when(*n).date_naive();
                day >= postio_model::chrono_bridge::from_date(month)
                    && day
                        < postio_model::chrono_bridge::from_date(
                            month.checked_add(jiff::Span::new().months(1)).unwrap(),
                        )
            })
            .count() as u64,
    })
}

pub fn matching(query: &postio_search::ParsedQuery) -> Vec<i64> {
    let ada = |negated: bool| {
        query.filters().any(|clause| {
            clause.negated == negated
                && matches!(&clause.filter, postio_search::query::Filter::From(who) if who.contains("ada"))
        })
    };
    let (only, never) = (ada(false), ada(true));
    if query.filters().any(|clause| {
        !clause.negated
            && matches!(&clause.filter, postio_search::query::Filter::Subject(words) if words.contains("v4"))
    }) {
        return Vec::new();
    }
    let (mut after, mut before) = (None, None);
    for clause in query.filters().filter(|clause| !clause.negated) {
        match clause.filter {
            postio_search::query::Filter::After(day) => after = Some(day),
            postio_search::query::Filter::Before(day) => before = Some(day),
            _ => {}
        }
    }
    (0..CONVERSATIONS)
        .filter(|n| !only || n % 2 == 0)
        .filter(|n| !never || n % 2 == 1)
        .filter(|n| {
            after.is_none_or(|day| {
                when(*n).date_naive() >= postio_model::chrono_bridge::from_date(day)
            })
        })
        .filter(|n| {
            before.is_none_or(|day| {
                when(*n).date_naive() < postio_model::chrono_bridge::from_date(day)
            })
        })
        .collect()
}

pub fn page(
    query: &postio_search::ParsedQuery,
    order: ConversationOrder,
    offset: u32,
    limit: u32,
) -> ConversationResults {
    let found = matching(query);
    let ranked: Vec<i64> = match order {
        ConversationOrder::Newest => found.clone(),
        _ => best_match()
            .into_iter()
            .filter(|n| found.contains(n))
            .collect(),
    };
    let hits = ranked
        .iter()
        .skip(offset as usize)
        .take(limit as usize)
        .map(|n| conversation(*n))
        .collect();
    // A facet counts what the query finds, its own `from:` included: with
    // one applied, only the people it names are left to list, and every one
    // of them is all of what the query finds (D27).
    let named: Vec<&str> = query
        .filters()
        .filter(|clause| !clause.negated)
        .flat_map(|clause| clause.filter.alternatives())
        .filter_map(|filter| match filter {
            postio_search::query::Filter::From(who) => Some(who.as_str()),
            _ => None,
        })
        .collect();
    // You sent the most of it, as you do of most threads you are in; the
    // facets count you, and what lists people leaves you out.
    let senders: Vec<Count<AddressId>> = [(9, "you"), (1, "ada"), (2, "tomas")]
        .into_iter()
        .filter(|(_, who)| named.is_empty() || named.iter().any(|name| name.contains(who)))
        .map(|(id, _)| Count {
            id: AddressId::new(id),
            conversations: if named.is_empty() {
                24
            } else {
                found.len() as u64
            },
        })
        .collect();
    let mut facets = SearchFacets {
        senders,
        recipients: vec![Count {
            id: AddressId::new(4),
            conversations: 7,
        }],
        labels: vec![Count {
            id: LabelId::new(3),
            conversations: 1,
        }],
        folders: vec![
            Count {
                id: MailboxId::new(1),
                conversations: 117,
            },
            Count {
                id: MailboxId::new(2),
                conversations: 3,
            },
        ],
        attachment: 1,
        months: months(),
        presets: [2, 6, 12, 17, found.len() as u64],
        ..SearchFacets::default()
    };
    if found.len() as i64 != CONVERSATIONS {
        facets.months = months_ending(postio_model::chrono_bridge::to_date(today().date_naive()))
            .map(|month| MonthCount {
                month,
                conversations: found
                    .iter()
                    .filter(|n| {
                        let day = when(**n).date_naive();
                        day >= postio_model::chrono_bridge::from_date(month)
                            && day
                                < postio_model::chrono_bridge::from_date(
                                    month.checked_add(jiff::Span::new().months(1)).unwrap(),
                                )
                    })
                    .count() as u64,
            });
    }
    ConversationResults {
        hits,
        total: found.len() as u64,
        capped: false,
        messages_searched: 18_204,
        corpus_complete: true,
        contents_complete: true,
        facets,
        files: 12,
        people: 6,
        names: FacetNames {
            people: vec![
                (AddressId::new(1), ada()),
                (AddressId::new(2), tomas()),
                (AddressId::new(4), ben()),
                (AddressId::new(9), you()),
            ],
            own: vec![AddressId::new(9)],
            labels: vec![(LabelId::new(3), "Atlas".to_owned())],
            label_colors: vec![(LabelId::new(3), "#c08a2e".to_owned())],
            folders: vec![
                (MailboxId::new(1), "Inbox".to_owned()),
                (MailboxId::new(2), "Archive".to_owned()),
            ],
            held: Vec::new(),
        },
        elapsed: std::time::Duration::from_millis(41),
    }
}

pub fn passage_for(message: MessageId) -> Passage {
    let text = format!("the final numbers for the Atlas budget, message {message}");
    let start = text.find("Atlas").unwrap();
    Passage {
        ranges: vec![start..start + 5, start + 6..start + 12],
        text,
        elided_start: true,
        elided_end: false,
    }
}

pub fn reply_to(request: &Request) -> Option<Reply> {
    match request {
        Request::ResultsPage {
            query,
            order,
            offset,
            limit,
            stamp,
        } => Some(Reply::ResultsPage {
            stamp: *stamp,
            order: *order,
            offset: *offset,
            answer: Ok(Box::new(page(query, *order, *offset, *limit))),
        }),
        Request::Facets { query, stamp } => Some(Reply::Facets {
            stamp: *stamp,
            answer: Ok(Box::new(page(query, ConversationOrder::Newest, 0, 0))),
        }),
        Request::ResultsPassages { hits, stamp, .. } => Some(Reply::ResultsPassages {
            stamp: *stamp,
            answer: Ok(hits
                .iter()
                .map(|(message, sources)| {
                    (
                        *message,
                        sources
                            .iter()
                            .map(|source| Match {
                                source: source.clone(),
                                passage: Some(passage_for(*message)),
                                when: None,
                            })
                            .collect(),
                    )
                })
                .collect()),
        }),
        Request::QuickLookMatches { key, stamp, .. } => Some(Reply::QuickLookMatches {
            stamp: *stamp,
            answer: Ok(conversation_matches(*key)),
        }),
        Request::Files { stamp, .. } => Some(Reply::Files {
            stamp: *stamp,
            answer: Ok(files()),
        }),
        Request::People { stamp, .. } => Some(Reply::People {
            stamp: *stamp,
            answer: Ok(people()),
        }),
        Request::AttachmentCopy {
            attachment,
            purpose,
            stamp,
        } => Some(Reply::AttachmentCopy {
            stamp: *stamp,
            purpose: *purpose,
            answer: Ok(Some(copy_of(*attachment))),
        }),
        _ => None,
    }
}

pub fn settle(focus: &mut FocusController, effects: Vec<Effect>, rows: &List) -> Vec<Effect> {
    let mut all = effects.clone();
    let mut waiting = effects;
    loop {
        let mut next = Vec::new();
        for (ticket, request) in asks(&waiting) {
            if let Some(reply) = reply_to(&request) {
                next.extend(focus.handle_on(Input::Reply(ticket, reply), rows));
            }
        }
        if next.is_empty() {
            return all;
        }
        all.extend(next.clone());
        waiting = next;
    }
}

pub fn show_all(focus: &mut FocusController, words: &str, rows: &List) -> Vec<Effect> {
    let _ = run(focus, CommandId::Search, rows);
    let _ = focus.handle_on(
        Input::Typed {
            text: words.to_owned(),
        },
        rows,
    );
    run(focus, CommandId::ShowAllResults, rows)
}

pub fn search(focus: &mut FocusController, words: &str, rows: &List) -> Vec<Effect> {
    let effects = show_all(focus, words, rows);
    settle(focus, effects, rows)
}

pub fn month(year: i32, month: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, 1).unwrap()
}

pub fn copy_of(attachment: postio_model::AttachmentId) -> std::path::PathBuf {
    std::env::temp_dir()
        .join("postio-files")
        .join(attachment.get().to_string())
        .join("copy")
}

pub fn files() -> Vec<postio_search::results::FileHit> {
    use postio_model::AttachmentId;
    use postio_search::results::{FileHit, Location};
    let atlas_budget = |text: &str| {
        let ranges = ["Atlas", "budget"]
            .iter()
            .filter_map(|word| text.find(word).map(|at| at..at + word.len()))
            .collect();
        Passage {
            text: text.to_owned(),
            ranges,
            elided_start: false,
            elided_end: false,
        }
    };
    vec![
        FileHit {
            attachment: AttachmentId::new(71),
            message: MessageId::new(1002),
            name: "Atlas-Q3-budget.xlsx".to_owned(),
            mime_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                .to_owned(),
            size: 48 * 1024,
            from: Some(ada()),
            received_at: postio_model::chrono_bridge::to_timestamp(when(0)),
            subject: Some("Re: Atlas Q3 budget, final numbers".to_owned()),
            matched: Some(Match {
                source: Source::FileContent {
                    attachment: AttachmentId::new(71),
                    name: "Atlas-Q3-budget.xlsx".to_owned(),
                    location: Location::Sheet {
                        name: "Q3".to_owned(),
                        row: 3,
                    },
                },
                passage: Some(atlas_budget("Total Atlas budget 1,240,000")),
                when: Some(postio_model::chrono_bridge::to_timestamp(when(0))),
            }),
        },
        FileHit {
            attachment: AttachmentId::new(72),
            message: MessageId::new(1030),
            name: "Atlas-Sep-actuals.pdf".to_owned(),
            mime_type: "application/pdf".to_owned(),
            size: 212 * 1024,
            from: Some(ada()),
            received_at: postio_model::chrono_bridge::to_timestamp(when(11)),
            subject: Some("Atlas September actuals".to_owned()),
            matched: Some(Match {
                source: Source::FileContent {
                    attachment: AttachmentId::new(72),
                    name: "Atlas-Sep-actuals.pdf".to_owned(),
                    location: Location::Page(2),
                },
                passage: Some(atlas_budget("Spend to date against budget: 71%")),
                when: Some(postio_model::chrono_bridge::to_timestamp(when(11))),
            }),
        },
        FileHit {
            attachment: AttachmentId::new(73),
            message: MessageId::new(1004),
            name: "budget-notes.pdf".to_owned(),
            mime_type: "application/pdf".to_owned(),
            size: 88 * 1024,
            from: Some(tomas()),
            received_at: postio_model::chrono_bridge::to_timestamp(when(20)),
            subject: Some("Notes".to_owned()),
            matched: Some(Match {
                source: Source::FileName {
                    attachment: AttachmentId::new(73),
                    name: "budget-notes.pdf".to_owned(),
                },
                passage: Some(atlas_budget("budget-notes.pdf")),
                when: Some(postio_model::chrono_bridge::to_timestamp(when(20))),
            }),
        },
    ]
}

pub fn people() -> Vec<postio_search::suggest::Person> {
    use postio_search::suggest::Person;
    vec![
        Person {
            name: ada().name,
            address: ada().address,
            received: 2,
            sent: 1,
            last: Some(postio_model::chrono_bridge::to_timestamp(when(0))),
        },
        Person {
            name: tomas().name,
            address: tomas().address,
            received: 1,
            sent: 0,
            last: Some(postio_model::chrono_bridge::to_timestamp(when(11))),
        },
    ]
}

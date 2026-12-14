//! The results view: the main window as a search's results, a mode of it and not a surface over
//! it. The query is edited only through `postio_search::edit`; rows are a window over the matching
//! conversations, Top hits first, then newest month first; pages of fifty are read when wanted.

use postio_core::Keymap;
use postio_model::{MailboxId, MessageId, ThreadId};
use postio_search::ParsedQuery;
use postio_search::facets::SearchFacets;
use postio_search::query::Filter;
use postio_search::relax::{Loosen, Relaxation};
use postio_search::results::{
    ConversationHit, ConversationOrder, ConversationResults, Counted, FacetNames, FileHit, Match,
    ResultsTab, Source,
};
use postio_ui::search_view::{self as words, FilterKind};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::dropdown::{self, Run};
use crate::feed::Step;
use crate::{Intent, Request};

mod controller;
mod events;
mod expansion;
mod render;
mod views;

pub use events::EventRow;
pub use views::{
    Chip, DatePresetView, FileCard, FileCopy, FilePurpose, FilesHeader, FilterButton, LabelPill,
    MatchCard, MonthBar, NoResultsView, PersonRow, PopoverRow, PopoverView, QueryView,
    QuickLookView, RelaxationView, ResultGroup, ResultRow, ResultSplice, ResultsTabView,
    ResultsView, SaveView, TermEdit, file_copies, filter_command,
};

pub(crate) use controller::{ResultsAim, results_key};
pub(crate) use expansion::ResultExpansion;
pub(crate) use views::{FILES_READ, PEOPLE_READ};
pub(crate) use views::{QuickLook, clause_of, remove_copy};

use controller::{cursor_moved, date_terms, dates_of, undated_query};
use render::{marked_line, matched_messages, thread_of};

const TOP_HITS: u32 = 3;
pub(crate) const PAGE: u32 = 50;
const RESIDENT: usize = 8;

#[derive(Debug, Clone)]
struct Frame {
    total: u64,
    capped: bool,
    facets: SearchFacets,
    files: u64,
    people: u64,
    names: FacetNames,
    elapsed: Duration,
    messages_searched: u64,
    corpus_complete: bool,
    contents_complete: bool,
}

impl Frame {
    fn of(results: &ConversationResults) -> Self {
        Frame {
            messages_searched: results.messages_searched,
            corpus_complete: results.corpus_complete,
            contents_complete: results.contents_complete,
            total: results.total,
            capped: results.capped,
            facets: results.facets.clone(),
            files: results.files,
            people: results.people,
            names: results.names.clone(),
            elapsed: results.elapsed,
        }
    }
}

pub(crate) struct Words<'a> {
    pub(crate) keymap: &'a Keymap,
    pub(crate) now: jiff::ZonedDateTime,
    pub(crate) folders: &'a [(MailboxId, String)],
    pub(crate) owners: &'a [(MailboxId, String)],
}

struct Span {
    title: String,
    accessible: String,
    count: u64,
    note: Option<String>,
    first: u64,
    rows: u64,
    top_hits: bool,
}

#[derive(Debug, Clone)]
struct Base {
    facets: SearchFacets,
    names: FacetNames,
}

#[derive(Debug)]
pub(crate) struct Popover {
    kind: FilterKind,
    before: String,
    base: Option<Base>,
    /// Set when the query holds the popover's own field and the results' facets would list only
    /// what it already names.
    own: Option<u64>,
    filter: String,
    words: String,
    opened_over_tallest: u64,
}

struct Offer {
    filter: Filter,
    title: String,
    detail: Option<String>,
    initials: Option<String>,
    color: Option<String>,
    count: u64,
}

#[derive(Debug, Default)]
pub(crate) struct NoResults {
    found: Option<Vec<(Relaxation, Counted)>>,
    focus: usize,
}

const RELAXATIONS_SHOWN: usize = 4;

#[derive(Debug)]
pub(crate) struct Results {
    pub(crate) query: String,
    pub(crate) parsed: ParsedQuery,
    terms: Vec<String>,
    pub(crate) tab: ResultsTab,
    pub(crate) order: ConversationOrder,
    stamp: u64,
    frame: Option<Frame>,
    top: Option<Vec<ConversationHit>>,
    pages: BTreeMap<u32, Vec<ConversationHit>>,
    asked: BTreeSet<u32>,
    pub(crate) cursor: Option<u64>,
    pub(crate) checked: Vec<(MessageId, Option<ThreadId>)>,
    /// ⇧X: every conversation the query matches is checked but `checked` (a predicate, never the
    /// rows read).
    pub(crate) all: bool,
    pub(crate) remembered: bool,
    pub(crate) popover: Option<Popover>,
    /// What the bars outside a range are drawn from, so a range can be dragged wider than the one
    /// the results were narrowed to.
    undated: Option<(String, [postio_search::facets::MonthCount; 12], bool)>,
    pub(crate) quick_look: Option<QuickLook>,
    /// Kept across queries so a chip or button names its person while the next answer is on its
    /// way.
    people: Vec<postio_model::EmailAddress>,
    held: Vec<(MessageId, String, bool)>,
    none: Option<NoResults>,
    files: Option<Vec<FileHit>>,
    files_asked: bool,
    file_cursor: Option<u64>,
    pub(crate) copy: Option<PendingCopy>,
    listed: Option<Vec<postio_search::suggest::Person>>,
    listed_asked: bool,
    person_cursor: Option<u64>,
    events: events::Events,
    pub(crate) expansion: Option<ResultExpansion>,
    default_done: bool,
    pub(crate) opening: Option<crate::walk::ThreadMatches>,
    refining: usize,
    /// Mail changed while the first page was being read: its answer may predate it, so they are
    /// read once more. A sync's burst costs two reads, not one each.
    stale: bool,
}

#[derive(Debug)]
pub(crate) struct PendingCopy {
    purpose: FilePurpose,
    stamp: u64,
    name: String,
    path: Option<std::path::PathBuf>,
}

impl Results {
    pub(crate) fn new(
        query: String,
        parsed: ParsedQuery,
        tab: ResultsTab,
        order: ConversationOrder,
        stamp: u64,
    ) -> Self {
        Results {
            terms: postio_search::highlight::terms(&parsed),
            query,
            parsed,
            tab,
            order,
            stamp,
            frame: None,
            top: None,
            pages: BTreeMap::new(),
            asked: BTreeSet::new(),
            cursor: None,
            checked: Vec::new(),
            all: false,
            remembered: false,
            popover: None,
            undated: None,
            quick_look: None,
            people: Vec::new(),
            held: Vec::new(),
            none: None,
            files: None,
            files_asked: false,
            file_cursor: None,
            copy: None,
            listed: None,
            listed_asked: false,
            person_cursor: None,
            events: events::Events::default(),
            stale: false,
            expansion: None,
            default_done: false,
            opening: None,
            refining: 0,
        }
    }

    pub(crate) fn default_order(parsed: &ParsedQuery) -> ConversationOrder {
        if parsed.text_terms().any(|term| !term.negated) {
            ConversationOrder::BestMatch
        } else {
            ConversationOrder::Newest
        }
    }

    pub(crate) fn asks(&mut self) -> Vec<Step> {
        let mut steps = Vec::new();
        if self.order == ConversationOrder::BestMatch {
            steps.push(Step::Ask(Request::ResultsPage {
                query: self.parsed.clone(),
                order: ConversationOrder::BestMatch,
                offset: 0,
                limit: TOP_HITS,
                stamp: self.stamp,
            }));
        }
        steps.extend(self.ask_page(0));
        steps.extend(self.ask_files());
        steps.extend(self.ask_people());
        steps.extend(self.ask_events());
        steps
    }

    pub(crate) fn ask_people(&mut self) -> Option<Step> {
        if self.tab != ResultsTab::People || self.listed.is_some() || self.listed_asked {
            return None;
        }
        self.listed_asked = true;
        Some(Step::Ask(Request::People {
            query: self.parsed.clone(),
            stamp: self.stamp,
        }))
    }

    pub(crate) fn people_landed(
        &mut self,
        stamp: u64,
        answer: Result<Vec<postio_search::suggest::Person>, String>,
    ) -> bool {
        if stamp != self.stamp {
            return false;
        }
        self.listed_asked = false;
        let found = match answer {
            Ok(found) => found,
            Err(error) => {
                tracing::debug!(%error, "the people could not be read");
                Vec::new()
            }
        };
        self.person_cursor = match self.person_cursor {
            Some(at) if !found.is_empty() => Some(at.min(found.len() as u64 - 1)),
            _ if !found.is_empty() => Some(0),
            _ => None,
        };
        self.listed = Some(found);
        true
    }

    fn cursor_person(&self) -> Option<&postio_search::suggest::Person> {
        self.listed.as_ref()?.get(self.person_cursor? as usize)
    }

    pub(crate) fn person_row(&self, position: u64, with: &Words<'_>) -> Option<PersonRow> {
        let person = self.listed.as_ref()?.get(usize::try_from(position).ok()?)?;
        let address = postio_model::EmailAddress::new(person.name.as_deref(), &person.address);
        let name = person
            .name
            .clone()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| person.address.clone());
        let messages = words::person_messages(person.received + person.sent);
        let last = person
            .last
            .map(|last| {
                words::hit_date(
                    last.to_zoned_datetime(jiff::tz::TimeZone::system()),
                    with.now.clone(),
                )
            })
            .unwrap_or_default();
        Some(PersonRow {
            accessible: words::person_accessible(&name, &person.address, &messages, &last),
            address: person.address.clone(),
            initials: postio_ui::row::initials(Some(&address)),
            name,
            messages,
            last,
            focused: self.person_cursor == Some(position),
        })
    }

    fn ask_files(&mut self) -> Option<Step> {
        if self.tab != ResultsTab::Files || self.files.is_some() || self.files_asked {
            return None;
        }
        self.files_asked = true;
        Some(Step::Ask(Request::Files {
            query: self.parsed.clone(),
            stamp: self.stamp,
        }))
    }

    pub(crate) fn files_landed(
        &mut self,
        stamp: u64,
        answer: Result<Vec<FileHit>, String>,
    ) -> bool {
        if stamp != self.stamp {
            return false;
        }
        self.files_asked = false;
        let found = match answer {
            Ok(found) => found,
            Err(error) => {
                tracing::debug!(%error, "the files could not be read");
                Vec::new()
            }
        };
        self.file_cursor = match self.file_cursor {
            Some(at) if !found.is_empty() => Some(at.min(found.len() as u64 - 1)),
            _ if !found.is_empty() => Some(0),
            _ => None,
        };
        self.files = Some(found);
        true
    }

    fn cursor_file(&self) -> Option<&FileHit> {
        self.files.as_ref()?.get(self.file_cursor? as usize)
    }

    pub(crate) fn file_card(&self, position: u64, with: &Words<'_>) -> Option<FileCard> {
        let hit = self.files.as_ref()?.get(usize::try_from(position).ok()?)?;
        let sender = hit
            .from
            .as_ref()
            .map(postio_ui::command_bar::said_of)
            .unwrap_or_default();
        let date = words::hit_date(
            hit.received_at
                .to_zoned_datetime(jiff::tz::TimeZone::system()),
            with.now.clone(),
        );
        let meta = words::file_meta(&sender, &date, hit.size);
        let name_terms: Vec<String> = self.terms.clone();
        let name = dropdown::marked(
            &hit.name,
            &postio_search::highlight::find(&hit.name, &name_terms),
        );
        let (line, marked) = match &hit.matched {
            Some(Match {
                source: Source::FileContent { location, .. },
                passage,
                ..
            }) => {
                let mut line = vec![Run::plain(format!("{}: ", words::location(location)))];
                if let Some(cut) = passage {
                    line.extend(dropdown::passage(cut));
                }
                (line, Some(marked_line(location)))
            }
            _ => (Vec::new(), None),
        };
        let kind = words::file_kind(&hit.name, &hit.mime_type);
        let subject = words::file_subject(hit.subject.as_deref().unwrap_or_default());
        let line_text: String = line.iter().map(|run| run.text.as_str()).collect();
        Some(FileCard {
            attachment: hit.attachment,
            message: hit.message,
            preview: words::file_preview(&hit.name, &hit.mime_type),
            marked,
            accessible: words::file_accessible(&hit.name, &kind, &meta, &line_text, &subject),
            kind,
            name,
            meta,
            line,
            subject,
            focused: self.file_cursor == Some(position),
        })
    }

    fn ask_page(&mut self, page: u32) -> Option<Step> {
        if self.pages.contains_key(&page) || !self.asked.insert(page) {
            return None;
        }
        Some(Step::Ask(Request::ResultsPage {
            query: self.parsed.clone(),
            order: ConversationOrder::Newest,
            offset: page * PAGE,
            limit: PAGE,
            stamp: self.stamp,
        }))
    }

    pub(crate) fn refined(&mut self) -> Vec<Step> {
        if self.order != ConversationOrder::BestMatch || self.top.is_none() {
            return Vec::new();
        }
        let mut pages: Vec<u32> = self.pages.keys().copied().collect();
        pages.sort_unstable();
        self.refining = 1 + pages.len();
        let mut steps = vec![Step::Ask(Request::ResultsPage {
            query: self.parsed.clone(),
            order: ConversationOrder::BestMatch,
            offset: 0,
            limit: TOP_HITS,
            stamp: self.stamp,
        })];
        for page in pages {
            self.asked.insert(page);
            steps.push(Step::Ask(Request::ResultsPage {
                query: self.parsed.clone(),
                order: ConversationOrder::Newest,
                offset: page * PAGE,
                limit: PAGE,
                stamp: self.stamp,
            }));
        }
        steps
    }

    pub(crate) fn again(&mut self, stamp: u64) -> Vec<Step> {
        self.stamp = stamp;
        self.frame = None;
        self.top = None;
        self.pages.clear();
        self.asked.clear();
        self.files = None;
        self.files_asked = false;
        self.listed = None;
        self.listed_asked = false;
        self.events.forget();
        self.default_done = false;
        self.refining = 0;
        self.stale = false;
        let mut steps = Vec::new();
        if self.expansion.take().is_some() {
            steps.push(Step::Show(Intent::ResultSplice(None)));
        }
        if self.none.take().is_some() {
            steps.push(Step::Show(Intent::Relaxations(None)));
        }
        steps.extend(self.asks());
        steps
    }

    pub(crate) fn found_nothing(&self) -> bool {
        self.none.is_some()
    }

    // Exactly the tokens `Edit::ClearFilters` takes out, so ⌘⌫ is never offered when it would
    // leave the query as it is.
    pub(crate) fn can_clear_filters(&self) -> bool {
        self.found_nothing()
            && self
                .parsed
                .tokens()
                .iter()
                .any(|token| token.field().is_some())
    }

    fn ways_out(&self) -> Vec<&(Relaxation, Counted)> {
        let Some(found) = self.none.as_ref().and_then(|none| none.found.as_ref()) else {
            return Vec::new();
        };
        let mut shown: Vec<&(Relaxation, Counted)> =
            found.iter().filter(|(_, n)| n.conversations > 0).collect();
        shown.sort_by_key(|(_, n)| std::cmp::Reverse(n.conversations));
        shown.truncate(RELAXATIONS_SHOWN);
        shown
    }

    fn loosened_token(&self) -> Option<usize> {
        let focus = self.none.as_ref()?.focus;
        let (relaxation, _) = self.ways_out().get(focus).copied()?;
        let (Loosen::Drop { token }
        | Loosen::Anywhere { token }
        | Loosen::FolderNotLabel { token }) = relaxation.loosen;
        Some(token)
    }

    pub(crate) fn way_out(&self, at: usize) -> Option<String> {
        self.ways_out()
            .get(at)
            .map(|(relaxation, _)| relaxation.query.clone())
    }

    pub(crate) fn step_way_out(&mut self, by: i64) -> bool {
        let len = self.ways_out().len();
        let Some(none) = self.none.as_mut() else {
            return false;
        };
        if len == 0 {
            return false;
        }
        let next = (none.focus as i64)
            .saturating_add(by)
            .clamp(0, len as i64 - 1) as usize;
        let moved = next != none.focus;
        none.focus = next;
        moved
    }

    pub(crate) fn ways_out_landed(
        &mut self,
        stamp: u64,
        answer: Result<Vec<(Relaxation, Counted)>, String>,
    ) -> bool {
        if stamp != self.stamp {
            return false;
        }
        let Some(none) = self.none.as_mut() else {
            return false;
        };
        none.found = Some(match answer {
            Ok(found) => found,
            Err(error) => {
                tracing::debug!(%error, "the ways out of a search could not be counted");
                Vec::new()
            }
        });
        none.focus = 0;
        true
    }

    pub(crate) fn no_results_view(
        &self,
        keymap: &Keymap,
        today: jiff::civil::Date,
        names: &QueryNames<'_>,
    ) -> Option<NoResultsView> {
        let none = self.none.as_ref()?;
        let frame = self.frame.as_ref()?;
        let name_of = |address: &str| self.name_of(address).or_else(|| (names.lookup)(address));
        let ways = self.ways_out();
        let relaxations: Vec<RelaxationView> = ways
            .iter()
            .enumerate()
            .map(|(at, (relaxation, n))| RelaxationView {
                number: at as u32 + 1,
                key: words::PICK_RELAXATION
                    .get(at)
                    .and_then(|id| postio_ui::hints::key(keymap, *id)),
                label: words::relaxation_line(relaxation, &self.parsed, &name_of, today),
                query: relaxation.query.clone(),
                count: words::relaxation_count(n.conversations, n.capped),
                focused: at == none.focus,
            })
            .collect();
        let counted = none.found.is_some();
        let filtered = self.can_clear_filters();
        Some(NoResultsView {
            title: words::no_results_title(Some(&self.parsed)),
            body: words::no_results_body(filtered, counted && relaxations.is_empty()).to_owned(),
            relaxations,
            counting: (!counted).then(|| words::COUNTING_RELAXATIONS.to_owned()),
            searched: words::searched(
                keymap,
                frame.messages_searched,
                frame.corpus_complete,
                frame.contents_complete,
            ),
        })
    }

    pub(crate) fn set_query(&mut self, query: String, parsed: ParsedQuery) {
        self.terms = postio_search::highlight::terms(&parsed);
        self.query = query;
        self.parsed = parsed;
        self.clear_checked();
        self.cursor = None;
        self.file_cursor = None;
        self.remembered = false;
    }

    fn ready(&self) -> bool {
        self.frame.is_some() && (self.order == ConversationOrder::Newest || self.top.is_some())
    }

    fn top_len(&self) -> u64 {
        if self.tab != ResultsTab::Conversations || self.order != ConversationOrder::BestMatch {
            return 0;
        }
        self.top.as_ref().map_or(0, |top| top.len() as u64)
    }

    pub(crate) fn rows(&self) -> u64 {
        match (&self.frame, self.tab) {
            (Some(frame), ResultsTab::Conversations) if self.ready() => {
                self.top_len() + frame.total
            }
            (_, ResultsTab::Files) => self.files.as_ref().map_or(0, |files| files.len() as u64),
            (_, ResultsTab::People) => self.listed.as_ref().map_or(0, |people| people.len() as u64),
            (_, ResultsTab::Events) => self.events.len(),
            _ => 0,
        }
    }

    fn spans(&self) -> Vec<Span> {
        let Some(frame) = self.frame.as_ref().filter(|_| self.ready()) else {
            return Vec::new();
        };
        if self.tab != ResultsTab::Conversations {
            return Vec::new();
        }
        let mut spans = Vec::new();
        let top = self.top_len();
        if top > 0 {
            spans.push(Span {
                accessible: words::group_line(words::TOP_HITS, top),
                title: words::TOP_HITS.to_owned(),
                count: top,
                note: Some(words::TOP_HITS_RESULTS_NOTE.to_owned()),
                first: 0,
                rows: top,
                top_hits: true,
            });
        }
        let mut first = top;
        let mut counted = 0;
        for month in frame.facets.months.iter().rev() {
            if month.conversations == 0 {
                continue;
            }
            let rows = month.conversations.min(frame.total.saturating_sub(counted));
            if rows == 0 {
                break;
            }
            let newest = spans.iter().all(|span: &Span| span.top_hits);
            spans.push(Span {
                accessible: words::month_group(month.month, month.conversations),
                title: words::month_title(month.month),
                count: month.conversations,
                note: newest.then(|| words::NEWEST_FIRST.to_owned()),
                first,
                rows,
                top_hits: false,
            });
            first += rows;
            counted += rows;
        }
        let earlier = frame.total.saturating_sub(counted);
        if earlier > 0 {
            spans.push(Span {
                accessible: words::group_line(words::EARLIER, earlier),
                title: words::EARLIER.to_owned(),
                count: earlier,
                note: None,
                first,
                rows: earlier,
                top_hits: false,
            });
        }
        spans
    }

    fn hit_at(&self, position: u64) -> Option<(&ConversationHit, u32, bool)> {
        if self.tab != ResultsTab::Conversations || position >= self.rows() {
            return None;
        }
        let group = self
            .spans()
            .iter()
            .rposition(|span| span.first <= position)
            .unwrap_or(0) as u32;
        let top = self.top_len();
        if position < top {
            let hit = self.top.as_ref()?.get(position as usize)?;
            return Some((hit, group, true));
        }
        let at = position - top;
        let page = u32::try_from(at / u64::from(PAGE)).ok()?;
        let hit = self
            .pages
            .get(&page)?
            .get((at % u64::from(PAGE)) as usize)?;
        Some((hit, group, false))
    }

    pub(crate) fn position_of(&self, message: MessageId) -> Option<u64> {
        let top = self.top_len();
        if let Some(at) = self
            .top
            .iter()
            .flatten()
            .take(top as usize)
            .position(|hit| hit.best == message)
        {
            return Some(at as u64);
        }
        self.pages.iter().find_map(|(page, hits)| {
            hits.iter()
                .position(|hit| hit.best == message)
                .map(|at| top + u64::from(*page) * u64::from(PAGE) + at as u64)
        })
    }

    pub(crate) fn lone_subject(&self, message: MessageId) -> Option<String> {
        self.top
            .iter()
            .flatten()
            .chain(self.pages.values().flatten())
            .find(|hit| hit.best == message && hit.messages <= 1)
            .map(|hit| hit.subject.clone())
            .or_else(|| {
                self.files
                    .iter()
                    .flatten()
                    .find(|file| file.message == message)
                    .map(|file| file.subject.clone())
            })
            .map(Option::unwrap_or_default)
    }

    pub(crate) fn walk(&self) -> Vec<(MessageId, Option<ThreadId>)> {
        let top = self.top_len() as usize;
        // Top hits are drawn again under their months: walked once, where
        // they come first, so "Result n of m" counts conversations.
        let mut walked = std::collections::HashSet::new();
        self.top
            .iter()
            .flatten()
            .take(top)
            .chain(self.pages.values().flatten())
            .filter(|hit| walked.insert(hit.key))
            .map(|hit| (hit.best, thread_of(hit)))
            .collect()
    }

    /// "Result n of m", each top hit once. A row under the months comes after the top hits, less
    /// those drawn again above it (the ones read so far, since the pages between may not be).
    fn walked_number(&self, position: u64) -> (u64, u64) {
        let of = match (&self.frame, self.tab) {
            (Some(frame), ResultsTab::Conversations) => frame.total,
            _ => return (position, self.rows()),
        };
        let top = self.top_len();
        if position < top {
            return (position, of);
        }
        let at = position - top;
        let tops: Vec<_> = self
            .top
            .iter()
            .flatten()
            .take(top as usize)
            .map(|hit| hit.key)
            .collect();
        if let Some((hit, _, _)) = self.hit_at(position)
            && let Some(first) = tops.iter().position(|key| *key == hit.key)
        {
            return (first as u64, of);
        }
        let again = self
            .pages
            .iter()
            .flat_map(|(page, hits)| {
                let first = u64::from(*page) * u64::from(PAGE);
                hits.iter()
                    .enumerate()
                    .map(move |(i, hit)| (first + i as u64, hit))
            })
            .filter(|(row, hit)| *row <= at && tops.contains(&hit.key))
            .count() as u64;
        let number = (top + at).saturating_sub(again);
        (number.min(of.saturating_sub(1)), of)
    }

    pub(crate) fn cursor_sender(&self) -> Option<String> {
        let (hit, _, _) = self.hit_at(self.cursor?)?;
        hit.from.as_ref().map(|from| from.address.clone())
    }

    pub(crate) fn cursor_message(&self) -> Option<(MessageId, Option<ThreadId>)> {
        let (hit, _, _) = self.hit_at(self.cursor?)?;
        Some((hit.best, thread_of(hit)))
    }

    pub(crate) fn wanted(&mut self, position: u64) -> Vec<Step> {
        if !self.ready() || position >= self.rows() {
            return Vec::new();
        }
        let top = self.top_len();
        if position < top {
            return Vec::new();
        }
        let Ok(page) = u32::try_from((position - top) / u64::from(PAGE)) else {
            return Vec::new();
        };
        self.ask_page(page).into_iter().collect()
    }

    pub(crate) fn landed(
        &mut self,
        stamp: u64,
        order: ConversationOrder,
        offset: u32,
        answer: Result<Box<ConversationResults>, String>,
    ) -> Landed {
        if stamp != self.stamp {
            return Landed::default();
        }
        let results = match answer {
            Ok(results) => *results,
            Err(error) => {
                tracing::debug!(%error, "a page of search results could not be read");
                if order == ConversationOrder::Newest {
                    self.asked.remove(&(offset / PAGE));
                }
                return Landed::default();
            }
        };
        let was_ready = self.ready();
        if self.frame.is_none() || self.refining > 0 {
            self.frame = Some(Frame::of(&results));
        }
        let refining = self.refining > 0;
        self.refining = self.refining.saturating_sub(1);
        for held in &results.names.held {
            if !self.held.iter().any(|known| known.0 == held.0) {
                self.held.push(held.clone());
            }
        }
        for (_, person) in &results.names.people {
            if person.name.is_some()
                && !self
                    .people
                    .iter()
                    .any(|known| known.address.eq_ignore_ascii_case(&person.address))
            {
                self.people.push(person.clone());
            }
        }
        if self.dates() == (None, None) {
            self.undated = Some((
                self.query.clone(),
                results.facets.months,
                results.facets.capped,
            ));
        }
        if let Some(popover) = self.popover.as_mut()
            && popover.base.is_none()
            && popover.own.is_none()
            && popover.before == self.query
        {
            popover.base = Some(Base {
                facets: results.facets.clone(),
                names: results.names.clone(),
            });
        }
        let passages = self.passages_for(&results.hits);
        let mut landed = Landed {
            passages,
            ..Landed::default()
        };
        let span;
        if order == ConversationOrder::BestMatch {
            span = (0, results.hits.len() as u64);
            let ringed = self.cursor_message().map(|(message, _)| message);
            self.top = Some(results.hits);
            let moved = ringed.and_then(|message| {
                self.top
                    .as_ref()?
                    .iter()
                    .position(|hit| hit.best == message)
            });
            if let (Some(at), true) = (moved, self.cursor.is_some_and(|at| at < span.1)) {
                self.cursor = Some(at as u64);
            }
        } else {
            let page = offset / PAGE;
            self.asked.remove(&page);
            let count = results.hits.len() as u64;
            self.pages.insert(page, results.hits);
            self.evict(page);
            span = (self.top_len() + u64::from(page) * u64::from(PAGE), count);
        }
        if !was_ready && self.ready() {
            landed.frame = true;
            if !self.remembered {
                self.remembered = true;
                landed.remember = self.frame.as_ref().map(|frame| (frame.total, frame.capped));
            }
            if self.frame.as_ref().is_some_and(|frame| frame.total == 0) {
                self.none = Some(NoResults::default());
                landed.nothing = true;
            }
            let rows = self.rows();
            self.cursor = match self.cursor {
                Some(cursor) if rows > 0 => Some(cursor.min(rows - 1)),
                _ if rows > 0 => Some(0),
                _ => None,
            };
        } else if refining {
            landed.frame = self.refining == 0;
        } else if self.ready() && span.1 > 0 {
            landed.rows = Some(span);
        }
        landed
    }

    pub(crate) fn facets_landed(
        &mut self,
        stamp: u64,
        answer: Result<Box<ConversationResults>, String>,
    ) -> bool {
        let Some(popover) = self.popover.as_mut() else {
            return false;
        };
        if popover.own != Some(stamp) || popover.base.is_some() {
            return false;
        }
        match answer {
            Ok(results) => {
                popover.base = Some(Base {
                    facets: results.facets,
                    names: results.names,
                });
                true
            }
            Err(error) => {
                tracing::debug!(%error, "a popover's facets could not be read");
                false
            }
        }
    }

    fn evict(&mut self, page: u32) {
        while self.pages.len() > RESIDENT {
            let far = self
                .pages
                .keys()
                .copied()
                .max_by_key(|held| held.abs_diff(page));
            match far {
                Some(far) => {
                    self.pages.remove(&far);
                }
                None => break,
            }
        }
    }

    fn passages_for(&self, hits: &[ConversationHit]) -> Option<Request> {
        if hits.is_empty() {
            return None;
        }
        Some(Request::ResultsPassages {
            query: self.parsed.clone(),
            hits: hits
                .iter()
                .map(|hit| {
                    (
                        hit.best,
                        hit.matches.iter().map(|each| each.source.clone()).collect(),
                    )
                })
                .collect(),
            stamp: self.stamp,
        })
    }

    pub(crate) fn passages(
        &mut self,
        stamp: u64,
        answer: Result<Vec<(MessageId, Vec<Match>)>, String>,
    ) -> Option<(u64, u64)> {
        if stamp != self.stamp {
            return None;
        }
        let found = match answer {
            Ok(found) => found,
            Err(error) => {
                tracing::debug!(%error, "search passages could not be read");
                return None;
            }
        };
        // Before the frame the rows have no positions yet, but what was read is theirs: kept on the
        // hits, and drawn when the frame lands (#2089).
        let ready = self.ready();
        let mut low = u64::MAX;
        let mut high = 0;
        for (message, matches) in found {
            let hits = self
                .top
                .iter_mut()
                .flatten()
                .chain(self.pages.values_mut().flatten())
                .filter(|hit| hit.best == message);
            for hit in hits {
                hit.matches.clone_from(&matches);
            }
            if !ready {
                continue;
            }
            if let Some(position) = self.position_of(message) {
                low = low.min(position);
                high = high.max(position);
            }
            if let Some(position) = self.page_position_of(message) {
                low = low.min(position);
                high = high.max(position);
            }
        }
        (low <= high).then(|| (low, high - low + 1))
    }

    fn page_position_of(&self, message: MessageId) -> Option<u64> {
        let top = self.top_len();
        self.pages.iter().find_map(|(page, hits)| {
            hits.iter()
                .position(|hit| hit.best == message)
                .map(|at| top + u64::from(*page) * u64::from(PAGE) + at as u64)
        })
    }

    pub(crate) fn step(&mut self, by: i64) -> Option<u64> {
        let rows = self.rows();
        if rows == 0 {
            return None;
        }
        let ring = self.ring();
        let at = ring.map_or(0, |at| at as i64);
        let next = (at + by).clamp(0, rows as i64 - 1) as u64;
        if Some(next) == *ring {
            return None;
        }
        *ring = Some(next);
        self.unfocus_child();
        Some(next)
    }

    fn ring(&mut self) -> &mut Option<u64> {
        match self.tab {
            ResultsTab::Files => &mut self.file_cursor,
            ResultsTab::People => &mut self.person_cursor,
            ResultsTab::Events => &mut self.events.cursor,
            _ => &mut self.cursor,
        }
    }

    pub(crate) fn point(&mut self, position: u64) -> Option<u64> {
        let rows = self.rows();
        let ring = self.ring();
        let moved = (position < rows && *ring != Some(position)).then(|| {
            *ring = Some(position);
            position
        });
        if moved.is_some() {
            self.unfocus_child();
        }
        moved
    }

    pub(crate) fn toggle_checked(&mut self) -> bool {
        let Some((message, thread)) = self.cursor_message() else {
            return false;
        };
        match self.checked.iter().position(|(at, _)| *at == message) {
            Some(at) => {
                self.checked.remove(at);
            }
            None => self.checked.push((message, thread)),
        }
        true
    }

    pub(crate) fn check_all(&mut self) {
        self.all = true;
        self.checked.clear();
    }

    pub(crate) fn clear_checked(&mut self) {
        self.all = false;
        self.checked.clear();
    }

    pub(crate) fn any_checked(&self) -> bool {
        self.all || !self.checked.is_empty()
    }

    fn is_checked(&self, message: MessageId) -> bool {
        self.all != self.checked.iter().any(|(at, _)| *at == message)
    }

    pub(crate) fn selected(&self) -> u64 {
        if self.all {
            let total = self.frame.as_ref().map_or(0, |frame| frame.total);
            total.saturating_sub(self.checked.len() as u64)
        } else {
            self.checked.len() as u64
        }
    }

    pub(crate) fn aim(&self) -> Option<ResultsAim> {
        if self.all {
            return Some(ResultsAim::Matching {
                query: self.parsed.clone(),
                except: self.checked.iter().map(|(message, _)| *message).collect(),
            });
        }
        let picked: Vec<(MessageId, Option<ThreadId>)> = if self.checked.is_empty() {
            self.cursor_message().into_iter().collect()
        } else {
            self.checked.clone()
        };
        if picked.is_empty() {
            return None;
        }
        let selection = postio_core::state::Selection::These(
            picked.iter().map(|(message, _)| *message).collect(),
        );
        let reach = picked
            .iter()
            .filter_map(|(message, thread)| thread.map(|thread| (*message, vec![thread])))
            .collect();
        match postio_ui::focus_target::aim_by(
            &selection,
            &reach,
            None,
            postio_core::CommandId::Archive,
        ) {
            postio_ui::focus_target::Aim::Targets(aims) if !aims.is_empty() => {
                Some(ResultsAim::Targets {
                    aims,
                    conversations: picked.len(),
                })
            }
            _ => None,
        }
    }

    fn filters(&self) -> Vec<Filter> {
        self.parsed
            .filters()
            .filter(|clause| !clause.negated)
            .map(|clause| clause.filter.clone())
            .collect()
    }

    pub(crate) fn name_of(&self, address: &str) -> Option<String> {
        self.people
            .iter()
            .find(|person| person.address.eq_ignore_ascii_case(address))
            .and_then(|person| person.name.clone())
    }

    pub(crate) fn snapshot(&self) -> crate::history::Snapshot {
        crate::history::Snapshot {
            query: self
                .popover
                .as_ref()
                .map_or_else(|| self.query.clone(), |popover| popover.before.clone()),
            tab: self.tab,
            order: self.order,
            cursor: self.cursor,
            checked: self.checked.clone(),
            all: self.all,
        }
    }
}

pub(crate) struct QueryNames<'a> {
    pub(crate) lookup: &'a dyn Fn(&str) -> Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Landed {
    pub(crate) frame: bool,
    pub(crate) rows: Option<(u64, u64)>,
    pub(crate) passages: Option<Request>,
    pub(crate) remember: Option<(u64, bool)>,
    pub(crate) nothing: bool,
}

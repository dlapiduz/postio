use postio_core::CommandId;
use postio_model::ThreadId;
use postio_search::query::{Filter, TokenKind};
use postio_search::results::{
    ConversationHit, ConversationKey, ConversationMatch, ConversationOrder, Location, RankReason,
    ResultsTab, Source,
};
use postio_ui::search_view::{self as words, FilterKind};

use super::*;
use crate::Request;
use crate::dropdown::{self, Run};

impl Results {
    pub(crate) fn query_view(&self, today: jiff::civil::Date, names: &QueryNames<'_>) -> QueryView {
        let name_of = |address: &str| self.name_of(address).or_else(|| (names.lookup)(address));
        let ringed = self.loosened_token();
        let mut chips = Vec::new();
        let mut plain = Vec::new();
        for (index, token) in self.parsed.tokens().iter().enumerate() {
            match &token.kind {
                TokenKind::Filter(clause) => {
                    let raw = token.raw.trim_start_matches('-');
                    let (operator, value) = raw.split_once(':').unwrap_or((raw, ""));
                    let value = value.trim_matches('"');
                    let person = |who: &str| {
                        name_of(who)
                            .filter(|name| !name.is_empty())
                            .unwrap_or_else(|| who.to_owned())
                    };
                    let value = match &clause.filter {
                        Filter::From(_) | Filter::To(_) => person(value),
                        Filter::AnyOf(set) => set
                            .members()
                            .iter()
                            .filter_map(|member| match member {
                                Filter::From(who) | Filter::To(who) => Some(person(who)),
                                Filter::In(name) => Some(words::folder_name(name)),
                                Filter::Subject(text)
                                | Filter::Filename(text)
                                | Filter::List(text)
                                | Filter::Account(text)
                                | Filter::Group(text)
                                | Filter::Label(text) => Some(text.clone()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                        Filter::In(_) => words::folder_name(value),
                        _ => value.to_owned(),
                    };
                    chips.push(Chip {
                        token: index as u32,
                        operator: format!("{operator}:"),
                        value,
                        excluded: clause.negated,
                        focused: ringed == Some(index),
                    });
                }
                TokenKind::Text(_) => plain.push(token.raw.clone()),
                TokenKind::Partial(_) => {}
            }
        }
        let filters = self.filters();
        let buttons = FilterKind::ALL
            .iter()
            .map(|kind| FilterButton {
                kind: *kind,
                label: words::filter_button_label(*kind, &filters, &name_of, today),
                applied: filters.iter().any(|filter| kind.holds(filter)),
                open: self
                    .popover
                    .as_ref()
                    .is_some_and(|popover| popover.kind == *kind),
                key: None,
            })
            .collect();
        QueryView {
            chips,
            words: plain.join(" "),
            hint: words::TO_EDIT.to_owned(),
            hint_key: None,
            ringed: false,
            buttons,
        }
    }

    pub(crate) fn view(&self, with: &Words<'_>) -> ResultsView {
        let frame = self.frame.as_ref().filter(|_| self.ready());
        let (total, capped) = frame.map_or((0, false), |frame| (frame.total, frame.capped));
        let tab = |tab, label: &str, count: u64, capped: bool, id| ResultsTabView {
            tab,
            label: label.to_owned(),
            count: words::tab_count(count, capped),
            selected: self.tab == tab,
            key: postio_ui::hints::key(with.keymap, id),
        };
        let files = self.files.as_ref().map_or_else(
            || frame.map_or(0, |frame| frame.files),
            |files| files.len() as u64,
        );
        let on_files = self.tab == ResultsTab::Files;
        let on_events = self.tab == ResultsTab::Events;
        let mut tabs = vec![
            tab(
                ResultsTab::Conversations,
                words::TABS[0],
                total,
                capped,
                CommandId::ResultsConversations,
            ),
            tab(
                ResultsTab::Files,
                words::TABS[1],
                files,
                capped,
                CommandId::ResultsFiles,
            ),
            tab(
                ResultsTab::People,
                words::TABS[2],
                self.listed.as_ref().map_or_else(
                    || frame.map_or(0, |frame| frame.people),
                    |people| people.len() as u64,
                ),
                capped,
                CommandId::ResultsPeople,
            ),
        ];
        if self.events.wanted {
            tabs.push(tab(
                ResultsTab::Events,
                words::EVENTS_TAB,
                self.events.len(),
                self.events.capped(),
                CommandId::ResultsEvents,
            ));
        }
        let months = self.month_bars();
        let today = with.now.date();
        let range = self.range(today, false);
        let groups = self
            .spans()
            .into_iter()
            .map(|span| ResultGroup {
                title: span.title,
                count: if span.top_hits {
                    String::new()
                } else {
                    words::tab_count(span.count, capped)
                },
                note: span.note,
                first: span.first,
                rows: span.rows,
                top_hits: span.top_hits,
                accessible: span.accessible,
            })
            .collect();
        ResultsView {
            tabs,
            order: if self.tab == ResultsTab::Files {
                ConversationOrder::Newest
            } else {
                self.order
            },
            sortable: !on_files && !on_events,
            count_line: if on_events {
                self.events.found.as_ref().map_or_else(String::new, |_| {
                    words::events_count_line(self.events.len(), self.events.capped())
                })
            } else {
                frame.map_or_else(String::new, |_| {
                    if on_files {
                        words::files_count_line(files, capped)
                    } else {
                        words::count_line(total, capped)
                    }
                })
            },
            sub_line: if on_events {
                postio_ui::calendar::ignored_hint(&self.events.ignored).unwrap_or_default()
            } else {
                frame.map_or_else(String::new, |frame| {
                    let people = self
                        .listed
                        .as_ref()
                        .map_or(frame.people, |people| people.len() as u64);
                    self.previewing(with).unwrap_or_else(|| {
                        let name_of = |address: &str| self.name_of(address);
                        words::narrowed_sub_line(
                            &self.filters(),
                            &name_of,
                            today,
                            files,
                            people,
                            frame.capped,
                        )
                    })
                })
            },
            months,
            timeline_hint: range
                .as_deref()
                .map_or_else(|| words::TIMELINE_HINT.to_owned(), words::range_selected),
            timeline_step: range
                .as_ref()
                .and_then(|_| words::timeline_step(with.keymap)),
            groups,
            rows: self.rows(),
            cursor: match self.tab {
                ResultsTab::Files => self.file_cursor,
                ResultsTab::People => self.person_cursor,
                ResultsTab::Events => self.events.cursor,
                _ => self.cursor.filter(|_| self.ready()),
            },
            hints: if on_events {
                words::events_hints(with.keymap)
            } else if self.found_nothing() {
                words::no_results_hints(
                    with.keymap,
                    self.ways_out().len(),
                    self.can_clear_filters(),
                )
            } else if self.tab == ResultsTab::Files {
                words::files_hints(with.keymap)
            } else if self.tab == ResultsTab::People {
                words::people_hints(with.keymap)
            } else {
                words::results_hints(with.keymap)
            },
            footer: frame.map_or_else(String::new, |frame| {
                if self.found_nothing() {
                    words::searched_footer(frame.messages_searched, frame.elapsed)
                } else if on_files {
                    words::files_footer(files, capped, frame.elapsed)
                } else {
                    words::results_footer(total, capped, frame.elapsed)
                }
            }),
            selected: self.selected(),
            bulk: if self.any_checked() {
                words::bulk_hints(with.keymap)
            } else {
                Vec::new()
            },
            select_all: (self.any_checked() && self.selected() < total)
                .then(|| words::select_all_hint(with.keymap, total, capped))
                .flatten(),
            files: (self.tab == ResultsTab::Files).then(|| FilesHeader {
                title: words::FILES_TITLE.to_owned(),
                note: words::files_note(
                    with.keymap,
                    frame.is_none_or(|frame| frame.contents_complete),
                ),
            }),
        }
    }

    fn previewing(&self, with: &Words<'_>) -> Option<String> {
        let popover = self.popover.as_ref()?;
        if popover.before == self.query {
            return None;
        }
        if popover.kind == FilterKind::Date {
            let today = with.now.date();
            let what = self
                .range(today, false)
                .unwrap_or_else(|| words::date_presets(today)[0].label.to_lowercase());
            return Some(words::previewing(&what));
        }
        let filters = self.filters();
        let name_of = |address: &str| self.name_of(address);
        let what = words::filter_button_label(popover.kind, &filters, &name_of, with.now.date());
        let what = what
            .split_once(": ")
            .map_or(what.as_str(), |(_, value)| value);
        Some(words::previewing(what))
    }

    fn offers(&self, today: jiff::civil::Date) -> Vec<Offer> {
        let Some(popover) = self.popover.as_ref() else {
            return Vec::new();
        };
        let Some(base) = popover.base.as_ref() else {
            return Vec::new();
        };
        let names = &base.names;
        let person = |count: &postio_search::facets::Count<postio_model::AddressId>,
                      field: &str| {
            let (_, who) = names.people.iter().find(|(id, _)| *id == count.id)?;
            let filter = clause_of(field, who.address.as_str(), false, today)?.filter;
            Some(Offer {
                filter,
                title: who
                    .name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| who.address.to_string()),
                detail: Some(who.address.to_string()),
                initials: Some(postio_ui::row::initials(Some(who))),
                color: None,
                count: count.conversations,
            })
        };
        match popover.kind {
            // You are in every message you sent, so From leaves you out as the People tab does,
            // unless the query already asks for you; To keeps you, since mail to you narrows.
            FilterKind::From => base
                .facets
                .senders
                .iter()
                .filter_map(|count| {
                    let offer = person(count, "from")?;
                    let own = names.own.contains(&count.id);
                    (!own || self.holding(&offer.filter).is_some()).then_some(offer)
                })
                .collect(),
            FilterKind::To => base
                .facets
                .recipients
                .iter()
                .filter_map(|count| person(count, "to"))
                .collect(),
            FilterKind::Anywhere => base
                .facets
                .folders
                .iter()
                .filter_map(|count| {
                    let (_, name) = names.folders.iter().find(|(id, _)| *id == count.id)?;
                    Some(Offer {
                        filter: clause_of("in", name, false, today)?.filter,
                        title: words::folder_name(name),
                        detail: None,
                        initials: None,
                        color: None,
                        count: count.conversations,
                    })
                })
                .collect(),
            FilterKind::Label => base
                .facets
                .labels
                .iter()
                .filter_map(|count| {
                    let (_, name) = names.labels.iter().find(|(id, _)| *id == count.id)?;
                    Some(Offer {
                        filter: clause_of("label", name, false, today)?.filter,
                        title: name.clone(),
                        detail: None,
                        initials: None,
                        color: names
                            .label_colors
                            .iter()
                            .find(|(id, _)| *id == count.id)
                            .map(|(_, color)| color.clone()),
                        count: count.conversations,
                    })
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn holding(&self, filter: &Filter) -> Option<(usize, bool)> {
        self.parsed
            .tokens()
            .iter()
            .enumerate()
            .find_map(|(index, token)| match &token.kind {
                TokenKind::Filter(clause)
                    if clause
                        .filter
                        .alternatives()
                        .iter()
                        .any(|held| postio_search::edit::same(held, filter)) =>
                {
                    Some((index, clause.negated))
                }
                _ => None,
            })
    }

    pub(crate) fn popover_view(&self, today: jiff::civil::Date) -> Option<PopoverView> {
        let popover = self.popover.as_ref()?;
        let offers = self.offers(today);
        let largest = offers
            .iter()
            .map(|offer| offer.count)
            .max()
            .unwrap_or(0)
            .max(1);
        let needle = popover.filter.trim().to_lowercase();
        let capped = popover.base.as_ref().is_some_and(|base| base.facets.capped);
        let rows = offers
            .into_iter()
            .enumerate()
            .filter(|(_, offer)| {
                needle.is_empty()
                    || offer.title.to_lowercase().contains(&needle)
                    || offer
                        .detail
                        .as_ref()
                        .is_some_and(|detail| detail.to_lowercase().contains(&needle))
            })
            .map(|(token, offer)| {
                let held = self.holding(&offer.filter);
                PopoverRow {
                    token: token as u64,
                    share: offer.count as f64 / largest as f64,
                    checked: held.is_some_and(|(_, negated)| !negated),
                    excluded: held.is_some_and(|(_, negated)| negated),
                    title: offer.title,
                    detail: offer.detail,
                    initials: offer.initials,
                    color: offer.color,
                    count_label: words::facet_count(offer.count, capped),
                    count: offer.count,
                }
            })
            .collect();
        let date = popover.kind == FilterKind::Date;
        let base = popover.base.as_ref();
        let (after, before) = self.dates();
        let presets = if date {
            let capped = base.is_some_and(|base| base.facets.capped);
            let mut presets: Vec<DatePresetView> = words::date_presets(today)
                .iter()
                .enumerate()
                .map(|(token, preset)| DatePresetView {
                    token: token as u64,
                    label: preset.label.to_owned(),
                    count: base
                        .map(|base| words::tab_count(base.facets.presets[preset.count_at], capped)),
                    selected: before.is_none() && after == preset.start,
                })
                .collect();
            presets.push(DatePresetView {
                token: presets.len() as u64,
                label: words::CUSTOM_DATE.to_owned(),
                count: None,
                selected: false,
            });
            presets
        } else {
            Vec::new()
        };
        let frame = self.frame.as_ref().filter(|_| self.ready());
        Some(PopoverView {
            kind: popover.kind,
            placeholder: words::popover_placeholder(popover.kind).to_owned(),
            filter: popover.filter.clone(),
            rows,
            hints: words::popover_hints(popover.kind),
            presets,
            words: popover.words.clone(),
            parsed: date
                .then(|| date_terms(&popover.words, today))
                .flatten()
                .map(|(_, _, terms)| words::date_parsed(&terms)),
            words_hint: if date {
                words::DATE_WORDS_HINT.to_owned()
            } else {
                String::new()
            },
            months: if date { self.month_bars() } else { Vec::new() },
            result: date
                .then(|| {
                    let frame = frame?;
                    let of = base?.facets.presets[4];
                    Some(words::date_result(frame.total, of, frame.capped))
                })
                .flatten(),
            range: date.then(|| self.range(today, true)).flatten(),
        })
    }

    pub(super) fn popover_toggle(
        &self,
        token: u64,
        exclude: bool,
        today: jiff::civil::Date,
    ) -> Option<postio_search::edit::Edit> {
        use postio_search::edit::Edit;
        let offer = self
            .offers(today)
            .into_iter()
            .nth(usize::try_from(token).ok()?)?;
        Some(if exclude {
            Edit::Exclude(offer.filter)
        } else {
            Edit::Toggle(offer.filter)
        })
    }

    fn months_drawn(&self) -> Option<(&[postio_search::facets::MonthCount; 12], bool)> {
        let frame = self.frame.as_ref()?;
        let undated = self
            .undated
            .as_ref()
            .filter(|(query, _, _)| *query == undated_query(&self.parsed));
        Some(undated.map_or(
            (&frame.facets.months, frame.facets.capped),
            |(_, months, capped)| (months, *capped),
        ))
    }

    pub(super) fn tallest_month(&self) -> u64 {
        self.months_drawn()
            .and_then(|(months, _)| months.iter().map(|month| month.conversations).max())
            .unwrap_or(0)
    }

    fn month_bars(&self) -> Vec<MonthBar> {
        let Some((months, capped)) = self.months_drawn() else {
            return Vec::new();
        };
        let (after, before) = self.dates();
        let tallest = self
            .tallest_month()
            .max(
                self.popover
                    .as_ref()
                    .map_or(0, |popover| popover.opened_over_tallest),
            )
            .max(1);
        months
            .iter()
            .map(|month| MonthBar {
                label: month.month.strftime("%b").to_string(),
                conversations: month.conversations,
                count: words::facet_count(month.conversations, capped),
                height: month.conversations as f64 / tallest as f64,
                selected: (after.is_some() || before.is_some())
                    && after.is_none_or(|after| {
                        month
                            .month
                            .checked_add(jiff::Span::new().months(1))
                            .is_ok_and(|end| end > after)
                    })
                    && before.is_none_or(|before| month.month < before),
            })
            .collect()
    }

    fn range(&self, today: jiff::civil::Date, year: bool) -> Option<String> {
        let (first, last) = self.range_months(today)?;
        Some(words::month_range(first, last, year))
    }

    fn range_months(
        &self,
        today: jiff::civil::Date,
    ) -> Option<(jiff::civil::Date, jiff::civil::Date)> {
        let (after, before) = self.dates();
        if after.is_none() && before.is_none() {
            return None;
        }
        let last = before
            .and_then(|before| before.yesterday().ok())
            .unwrap_or(today);
        let first = after.unwrap_or_else(|| {
            self.frame
                .as_ref()
                .map_or(last, |frame| frame.facets.months[0].month)
        });
        Some((first, last))
    }

    pub(super) fn stepped(
        &self,
        back: bool,
        today: jiff::civil::Date,
    ) -> Option<(Option<jiff::civil::Date>, Option<jiff::civil::Date>)> {
        let this = today.first_of_month();
        let next = this.checked_add(jiff::Span::new().months(1)).ok()?;
        let (after, before) = self.dates();
        if after.is_none() && before.is_none() {
            return back.then_some((Some(this), Some(next)));
        }
        let before = before.or(after.map(|_| next));
        let shift = |day: jiff::civil::Date| {
            if back {
                day.checked_sub(jiff::Span::new().months(1)).ok()
            } else {
                day.checked_add(jiff::Span::new().months(1)).ok()
            }
        };
        let after = match after {
            Some(day) => Some(shift(day)?),
            None => None,
        };
        let before = match before {
            Some(day) => Some(shift(day)?),
            None => None,
        };
        if !back && (after.is_some_and(|day| day > this) || before.is_some_and(|day| day > next)) {
            return None;
        }
        Some((after, before))
    }

    pub(super) fn dates(&self) -> (Option<jiff::civil::Date>, Option<jiff::civil::Date>) {
        dates_of(&self.parsed)
    }

    pub(crate) fn months_to_dates(
        &self,
        first: u32,
        last: u32,
    ) -> Option<(jiff::civil::Date, jiff::civil::Date)> {
        let months = &self.frame.as_ref()?.facets.months;
        let (first, last) = (first.min(last) as usize, first.max(last) as usize);
        let from = months.get(first)?.month;
        let to = months
            .get(last)?
            .month
            .checked_add(jiff::Span::new().months(1))
            .ok()?;
        Some((from, to))
    }

    pub(crate) fn row(&self, position: u64, with: &Words<'_>) -> Option<ResultRow> {
        let (hit, group, top_hit) = self.hit_at(position)?;
        let names = self.frame.as_ref().map(|frame| &frame.names);
        let sender = hit
            .from
            .as_ref()
            .map(postio_ui::command_bar::said_of)
            .unwrap_or_default();
        let from_address = hit.from.as_ref().map(|from| from.address.clone());
        let subject = hit.subject.clone().unwrap_or_default();
        let shown = words::shown_match(&hit.matches);
        let mut sources: Vec<Source> = shown.map(|each| each.source.clone()).into_iter().collect();
        sources.extend(hit.matches.iter().map(|each| each.source.clone()));
        let source_tag = words::sources_tag(&sources);
        let source_is_file = matches!(
            sources.first(),
            Some(Source::FileName { .. } | Source::FileContent { .. })
        );
        let mut passage = Vec::new();
        if let Some(each) = shown
            && let Some(cut) = &each.passage
        {
            if let Source::FileContent { location, .. } = &each.source {
                passage.push(Run::plain(format!("{}: ", words::location(location))));
            }
            passage.extend(dropdown::passage(cut));
        }
        let folder_name = names
            .and_then(|names| {
                names
                    .folders
                    .iter()
                    .find(|(id, _)| *id == hit.mailbox_id)
                    .map(|(_, name)| name.clone())
            })
            .or_else(|| {
                with.folders
                    .iter()
                    .find(|(id, _)| *id == hit.mailbox_id)
                    .map(|(_, name)| name.clone())
            });
        let held = self
            .held
            .iter()
            .find(|(message, _, _)| *message == hit.best)
            .map(|(_, rule, delivered)| (rule.as_str(), *delivered));
        let account = with
            .owners
            .iter()
            .find(|(id, _)| *id == hit.mailbox_id)
            .map(|(_, account)| account.as_str());
        let spoken_place = [
            held.map(|(rule, delivered)| postio_ui::digest::held_place(rule, delivered))
                .or_else(|| folder_name.as_deref().map(words::folder_name)),
            account.map(str::to_owned),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
        let date = words::hit_date(
            hit.newest_match
                .to_zoned_datetime(jiff::tz::TimeZone::system()),
            with.now.clone(),
        );
        let passage_text: String = passage.iter().map(|run| run.text.as_str()).collect();
        // A row that says "K of M messages match" has said its count: the
        // reason line's matches, which count the subject once too, would
        // be a second number beside it.
        let reasons: Vec<RankReason> = if matched_messages(hit).is_some() {
            hit.reasons
                .iter()
                .filter(|reason| !matches!(reason, RankReason::Matches(_)))
                .cloned()
                .collect()
        } else {
            hit.reasons.clone()
        };
        let reason = top_hit
            .then(|| words::reason_beside(&reasons, &sources))
            .filter(|line| !line.is_empty());
        Some(ResultRow {
            at: hit.newest_match,
            message: hit.best,
            thread: thread_of(hit),
            group,
            top_hit,
            from_address,
            accessible: words::accessible_row(
                &sender,
                &subject,
                &source_tag,
                &passage_text,
                &spoken_place,
                &date,
            ),
            unread: hit.unread,
            reason,
            subject: dropdown::marked(
                &subject,
                &postio_search::highlight::find(&subject, &self.terms),
            ),
            sender,
            labels: hit
                .labels
                .iter()
                .filter_map(|label| {
                    let names = names?;
                    let name = names.labels.iter().find(|(id, _)| id == label)?;
                    Some(LabelPill {
                        name: name.1.clone(),
                        color: names
                            .label_colors
                            .iter()
                            .find(|(id, _)| id == label)
                            .map(|(_, color)| color.clone()),
                    })
                })
                .collect(),
            attachments: hit.has_attachments,
            count_badge: (hit.messages > 1).then(|| hit.messages.to_string()),
            summary: match matched_messages(hit) {
                Some(matched) => Some(postio_ui::search_view::match_summary(
                    matched,
                    hit.messages as usize,
                )),
                None => single_match(hit).then(|| {
                    let who = hit
                        .from
                        .as_ref()
                        .map(postio_ui::focus_row::first_name)
                        .unwrap_or_default();
                    postio_ui::search_view::single_match_snippet(
                        hit.best_number as usize,
                        hit.messages as usize,
                        who,
                        &passage_text,
                    )
                }),
            },
            source_tag,
            source_is_file,
            passage,
            folder: words::hit_place(held, folder_name.as_deref(), account).unwrap_or_default(),
            date,
            checked: self.is_checked(hit.best),
        })
    }

    pub(super) fn look(&mut self, stamp: u64) -> Option<Request> {
        let position = self.cursor?;
        let (hit, _, _) = self.hit_at(position)?;
        let hit = hit.clone();
        let key = hit.key;
        self.quick_look = Some(QuickLook {
            position,
            hit,
            matches: None,
            current: 0,
            stepped: false,
            stamp,
        });
        Some(Request::QuickLookMatches {
            query: self.parsed.clone(),
            key,
            stamp,
        })
    }

    pub(super) fn matches_landed(
        &mut self,
        stamp: u64,
        answer: Result<Vec<ConversationMatch>, String>,
    ) -> bool {
        let Some(look) = self.quick_look.as_mut().filter(|look| look.stamp == stamp) else {
            return false;
        };
        let found = match answer {
            Ok(found) if !found.is_empty() => found,
            Ok(_) => return false,
            Err(error) => {
                tracing::debug!(%error, "a conversation's matches could not be read");
                return false;
            }
        };
        // The ring stays on the card the person moved it to, when the
        // conversation has it too: an answer landing after a ] must not
        // take the step back (#2132). Otherwise, the row's own message.
        let ringed = look
            .stepped
            .then(|| look.matches().get(look.current).cloned())
            .flatten();
        look.current = ringed
            .and_then(|ringed| {
                found.iter().position(|each| {
                    each.message == ringed.message && each.found.source == ringed.found.source
                })
            })
            .or_else(|| {
                found
                    .iter()
                    .position(|each| each.message == Some(look.hit.best))
            })
            .unwrap_or(0);
        look.matches = Some(found);
        true
    }

    pub(super) fn step_match(&mut self, by: i64) -> bool {
        let Some(look) = self.quick_look.as_mut() else {
            return false;
        };
        let cards = look.matches().len();
        if cards == 0 {
            return false;
        }
        let next = (look.current as i64 + by).clamp(0, cards as i64 - 1) as usize;
        if next == look.current {
            return false;
        }
        look.current = next;
        look.stepped = true;
        true
    }

    pub(super) fn quick_look_view(&self, with: &Words<'_>) -> Option<QuickLookView> {
        use crate::dropdown::RunStyle;
        let look = self.quick_look.as_ref()?;
        let hit = &look.hit;
        let matches = look.matches();
        let subject = hit.subject.clone().unwrap_or_default();
        let run = |text: String, style: RunStyle| Run {
            text,
            highlighted: false,
            style,
        };

        let mut sender = Vec::new();
        if let Some(from) = &hit.from {
            sender.push(run(postio_ui::command_bar::said_of(from), RunStyle::Strong));
            if from
                .name
                .as_deref()
                .is_some_and(|name| !name.trim().is_empty())
            {
                sender.push(run(" ".to_owned(), RunStyle::Plain));
                sender.push(run(from.address.clone(), RunStyle::Mono));
            }
        }
        let own = matches.iter().find(|each| each.message == Some(hit.best));
        let sent = own
            .and_then(|each| each.found.when)
            .unwrap_or(hit.newest_match);
        let tail: Vec<String> = own
            .and_then(|each| words::sent_to(&each.to))
            .into_iter()
            .chain(std::iter::once(words::sent_at(
                sent.to_zoned_datetime(jiff::tz::TimeZone::system()),
                with.now.clone(),
            )))
            .chain(words::thread_size(hit.messages))
            .collect();
        let tail = tail.join(" \u{b7} ");
        sender.push(run(
            if sender.is_empty() {
                tail
            } else {
                format!(" \u{b7} {tail}")
            },
            RunStyle::Plain,
        ));

        let cards: Vec<MatchCard> = matches
            .iter()
            .map(|each| {
                let passage = match (&each.found.passage, &each.found.source) {
                    (Some(cut), _) => dropdown::passage(cut),
                    (None, Source::Subject) => dropdown::marked(
                        &subject,
                        &postio_search::highlight::find(&subject, &self.terms),
                    ),
                    (None, _) => Vec::new(),
                };
                MatchCard {
                    place: words::match_place(&each.found.source),
                    when: words::match_when(
                        &each.found.source,
                        each.from.as_ref(),
                        each.found
                            .when
                            .map(|when| when.to_zoned_datetime(jiff::tz::TimeZone::system())),
                        with.now.clone(),
                    ),
                    passage,
                    file: matches!(
                        each.found.source,
                        Source::FileName { .. } | Source::FileContent { .. }
                    ),
                }
            })
            .collect();
        Some(QuickLookView {
            title: words::QUICK_LOOK.to_owned(),
            position: {
                let (at, of) = self.walked_number(look.position);
                words::quick_look_position(at, of)
            },
            walk: words::quick_look_walk(with.keymap),
            actions: words::quick_look_actions(with.keymap),
            subject: dropdown::marked(
                &subject,
                &postio_search::highlight::find(&subject, &self.terms),
            ),
            sender,
            matches_line: words::matches_line(words::matches_of(matches.iter().map(|each| {
                (!matches!(each.found.source, Source::Subject)).then_some(each.message)
            }))),
            matches_hint: words::matches_hint(with.keymap),
            current: (!cards.is_empty()).then(|| look.current.min(cards.len() - 1) as u32),
            cards,
        })
    }
}

pub(super) fn matched_messages(hit: &ConversationHit) -> Option<usize> {
    // The messages, not the reason line's matches, which count the subject
    // once too: the row's K is its expansion's children (#2184).
    let matched = hit.matched_messages as usize;
    (hit.messages > 1 && matched > 1).then_some(matched)
}

pub(super) fn single_match(hit: &ConversationHit) -> bool {
    matches!(hit.key, ConversationKey::Thread(_))
        && hit.messages > 1
        && matched_messages(hit).is_none()
}

pub(super) fn thread_of(hit: &ConversationHit) -> Option<ThreadId> {
    match hit.key {
        ConversationKey::Thread(thread) => Some(thread),
        ConversationKey::Lone(_) => None,
    }
}

pub(super) fn marked_line(location: &Location) -> u32 {
    const DRAWN: u32 = 6;
    match location {
        Location::Sheet { row, .. } | Location::Table { row, .. } => row.saturating_sub(1) % DRAWN,
        Location::Line(n) | Location::Paragraph(n) => n.saturating_sub(1) % DRAWN,
        Location::Page(_) | Location::Slide(_) | Location::ImageText | Location::Transcript => 3,
    }
}

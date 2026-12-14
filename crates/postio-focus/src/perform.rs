//! The one place a `Request` becomes a client call. Async and tied to no executor: GTK awaits it
//! on glib's main loop and the FFI on tokio, so both get the same mapping.

use postio_client::Client;
use postio_model::listing::{ListPage, MailStore};
use postio_model::mailbox::MailboxRole;
use postio_model::{FocusScope, ListScope, MailboxId};

use postio_core::state::{SharedState, ViewScope};
use postio_core::{Command, MessageTarget};

use crate::{Opened, PageAnswer, PlacesRead, Reply, Request};

/// Answer `request` now when it needs no await. `Err` hands the request back for [`perform()`].
/// Mail that left a folder is said to the store before the list re-reads, so the store's caches
/// let go first; spawned on an executor, the saying could run after the re-read.
// Returned unboxed: every caller hands it straight to `perform`.
#[allow(clippy::result_large_err)]
pub fn perform_now(client: &Client, request: Request) -> Result<Reply, Request> {
    match request {
        Request::NoteRemoved { mailbox, messages } => {
            client.note_removed(mailbox, messages);
            Ok(Reply::Noted)
        }
        Request::RememberPlace(place) => {
            client.keep_last_place(place);
            Ok(Reply::Noted)
        }
        // Only ever one of `file_copies`' own: a path from anywhere else is left alone.
        Request::RemoveCopy(path) => {
            crate::results::remove_copy(&path);
            Ok(Reply::Noted)
        }
        other => Err(other),
    }
}

fn refused<T>(
    answer: Result<
        Result<T, postio_model::proposal::ProposalRefusal>,
        postio_model::listing::StoreError,
    >,
) -> Result<T, postio_model::proposal::ProposalRefusal> {
    answer.unwrap_or_else(|error| {
        Err(postio_model::proposal::ProposalRefusal::Store(
            error.to_string(),
        ))
    })
}

pub async fn perform(client: &Client, request: Request) -> Reply {
    let first_line = request.first_line().unwrap_or_default();
    match request {
        Request::FocusCounts => Reply::FocusCounts(
            client
                .focus_counts()
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::OpenScope { scope, splices } => {
            // Which folders are inboxes: lets Focus's inbox ignore mail moving elsewhere rather
            // than re-read on every arrival.
            let mut folders = Vec::new();
            let mut enabled = Vec::new();
            if let Ok(accounts) = client.accounts().await {
                for account in accounts.iter().filter(|account| account.enabled) {
                    enabled.push(account.id);
                    if let Ok(mailboxes) = client.mailboxes(account.id).await {
                        folders.extend(
                            mailboxes
                                .iter()
                                .map(|mailbox| (mailbox.id, mailbox.role == MailboxRole::Inbox)),
                        );
                    }
                }
            }
            let total = client
                .list_count(scope)
                .await
                .map_err(|error| error.to_string());
            let surfaced = match splices {
                true => Some(client.surfaced().await.map_err(|error| error.to_string())),
                false => None,
            };
            Reply::Opened(Opened {
                scope,
                accounts: enabled,
                folders,
                total,
                surfaced,
            })
        }
        Request::Page {
            page,
            stamp,
            start,
            count,
            wanted,
        } => {
            let answer = match client.list_page(wanted).await {
                Ok(ListPage::Threads(answer)) => {
                    let threads = postio_ui::focus_list::label_threads(&answer.rows);
                    let labels = client.thread_labels(threads).await.unwrap_or_else(|error| {
                        tracing::warn!(page, %error, "Focus could not read a page's labels");
                        Vec::new()
                    });
                    Ok(PageAnswer::Threads {
                        total: answer.total,
                        rows: answer.rows,
                        labels,
                    })
                }
                Ok(ListPage::Messages(answer)) => Ok(PageAnswer::Messages {
                    total: answer.total,
                    rows: answer.rows,
                }),
                Err(error) => Err(error.to_string()),
            };
            Reply::Page {
                page,
                stamp,
                start,
                count,
                answer,
            }
        }
        Request::Surfaced => {
            Reply::Surfaced(client.surfaced().await.map_err(|error| error.to_string()))
        }
        Request::RememberPlace(place) => {
            client.keep_last_place(place);
            Reply::Noted
        }
        Request::NoteRemoved { mailbox, messages } => {
            client.note_removed(mailbox, messages);
            Reply::Noted
        }
        Request::Send {
            command,
            aims,
            everything,
        } => Reply::Sent(send(client, command, aims, everything).await),
        Request::Post(command) => Reply::Sent(
            client
                .send(command)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::Refresh { viewing } => Reply::Sent(refresh(client, viewing).await),
        Request::Places => Reply::Places(places(client).await),
        Request::Conversations {
            query,
            order,
            limit,
            stamp,
        } => Reply::Conversations {
            stamp,
            answer: client
                .conversations(postio_model::AccountScope::Unified, query, order, 0, limit)
                .await
                .map_err(|error| error.to_string())
                .and_then(|found| found.ok_or_else(|| "no search index here".to_owned()))
                .map(Box::new),
        },
        Request::Passages { query, hits, stamp } => Reply::Passages {
            stamp,
            answer: client
                .passages(query, hits, first_line)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ResultsPage {
            query,
            order,
            offset,
            limit,
            stamp,
        } => Reply::ResultsPage {
            stamp,
            order,
            offset,
            answer: client
                .conversations(
                    postio_model::AccountScope::Unified,
                    query,
                    order,
                    offset,
                    limit,
                )
                .await
                .map_err(|error| error.to_string())
                .and_then(|found| found.ok_or_else(|| "no search index here".to_owned()))
                .map(Box::new),
        },
        Request::ResultsPassages { query, hits, stamp } => Reply::ResultsPassages {
            stamp,
            answer: client
                .passages(query, hits, first_line)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::Files { query, stamp } => Reply::Files {
            stamp,
            answer: client
                .files(
                    postio_model::AccountScope::Unified,
                    query,
                    0,
                    crate::results::FILES_READ,
                )
                .await
                .map_err(|error| error.to_string()),
        },
        Request::People { query, stamp } => Reply::People {
            stamp,
            answer: client
                .people(
                    postio_model::AccountScope::Unified,
                    query,
                    0,
                    crate::results::PEOPLE_READ,
                )
                .await
                .map_err(|error| error.to_string()),
        },
        Request::AttachmentCopy {
            attachment,
            purpose,
            stamp,
        } => Reply::AttachmentCopy {
            stamp,
            purpose,
            answer: client
                .attachment_copy(attachment, crate::results::file_copies())
                .await
                .map_err(|error| error.to_string()),
        },
        Request::RemoveCopy(path) => {
            crate::results::remove_copy(&path);
            Reply::Noted
        }
        Request::QuickLookMatches { query, key, stamp } => Reply::QuickLookMatches {
            stamp,
            answer: client
                .conversation_matches(query, key)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::Relaxations {
            query,
            today,
            stamp,
        } => Reply::Relaxations {
            stamp,
            answer: client
                .relaxations(postio_model::AccountScope::Unified, query, today)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::Facets { query, stamp } => Reply::Facets {
            stamp,
            answer: client
                .conversations(
                    postio_model::AccountScope::Unified,
                    query,
                    postio_search::results::ConversationOrder::Newest,
                    0,
                    0,
                )
                .await
                .map_err(|error| error.to_string())
                .and_then(|found| found.ok_or_else(|| "no search index here".to_owned()))
                .map(Box::new),
        },
        Request::Suggest {
            prefix,
            field,
            stamp,
        } => Reply::Suggest {
            stamp,
            answer: client
                .suggest(postio_model::AccountScope::Unified, prefix, field)
                .await
                .map(Box::new)
                .map_err(|error| error.to_string()),
        },
        Request::LatestFrom { address, stamp } => {
            let query = postio_search::parse(
                &postio_search::query::spell(&postio_search::query::Clause {
                    negated: false,
                    filter: postio_search::query::Filter::From(address.clone()),
                }),
                (postio_ui::clock::now()).clone().date(),
            );
            Reply::LatestFrom {
                stamp,
                address,
                answer: client
                    .conversations(
                        postio_model::AccountScope::Unified,
                        query,
                        postio_search::results::ConversationOrder::Newest,
                        0,
                        crate::dropdown::LATEST,
                    )
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|found| found.ok_or_else(|| "no search index here".to_owned()))
                    .map(Box::new),
            }
        }
        Request::ReadThread(thread) => Reply::ThreadRead {
            thread,
            view: client
                .thread(thread)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::SetForwardForm { draft, form } => Reply::Forwarded {
            form,
            answer: client
                .set_forward_form(*draft, form)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ForwardThread { thread, form } => Reply::Forwarded {
            form,
            answer: client
                .forward_thread(thread, form)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ReplyToLatest { draft } => Reply::RepliedToLatest(
            client
                .reply_to_latest(*draft)
                .await
                .map(Box::new)
                .map_err(|error| error.to_string()),
        ),
        Request::RecentSearches => Reply::RecentSearches(
            client
                .recent_searches()
                .await
                .map_err(|error| error.to_string()),
        ),
        // Answered with the recents as they now are, as a forget is: a
        // dropdown opened while this was being kept read them before it
        // was, and this answer is what draws it again (#2191).
        Request::RememberSearch {
            query,
            hits,
            capped,
        } => {
            if let Err(error) = client.remember_search(query, hits, capped).await {
                tracing::warn!(%error, "Focus could not keep a recent search");
            }
            Reply::RecentSearches(
                client
                    .recent_searches()
                    .await
                    .map_err(|error| error.to_string()),
            )
        }
        Request::ForgetSearch { query } => {
            if let Err(error) = client.forget_search(query).await {
                tracing::warn!(%error, "Focus could not forget a recent search");
            }
            Reply::RecentSearches(
                client
                    .recent_searches()
                    .await
                    .map_err(|error| error.to_string()),
            )
        }
        Request::MarkSeen { key } => {
            if let Err(error) = client.mark_seen(key).await {
                tracing::warn!(%error, "Focus could not mark a saved search seen");
            }
            Reply::Noted
        }
        Request::SavedCounts { searches, today } => Reply::SavedCounts(
            client
                .saved_counts(postio_model::AccountScope::Unified, today, searches)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::RoleFolder(role) => Reply::RoleFolder(role_folder(client, role).await),
        Request::LastPlace => Reply::LastPlace(client.last_place().await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Focus could not read where it was left");
            None
        })),
        Request::Labels {
            message,
            account,
            threads,
            stamp,
        } => Reply::Labels {
            stamp,
            answer: labels(client, message, account, threads).await,
        },
        Request::CreateLabel {
            account,
            name,
            stamp,
        } => Reply::LabelCreated {
            stamp,
            answer: match client.create_label(account, name).await {
                Ok(Some(label)) => Ok(label),
                Ok(None) => Err("the label was not made".to_owned()),
                Err(error) => Err(error.to_string()),
            },
        },
        Request::CreateFolder {
            message,
            account,
            name,
            stamp,
        } => Reply::FolderAsked {
            stamp,
            answer: create_folder(client, message, account, name).await,
        },
        Request::FolderNamed {
            account,
            path,
            stamp,
        } => Reply::FolderCreated {
            stamp,
            answer: client
                .mailboxes(account)
                .await
                .map_err(|error| error.to_string())
                .and_then(|folders| {
                    folders
                        .into_iter()
                        .find(|folder| folder.path == path)
                        .ok_or_else(|| "the new folder is not in the store".to_owned())
                }),
        },
        Request::Folders { stamp } => Reply::Folders {
            stamp,
            answer: folders(client).await,
        },
        Request::NoteMove(mailbox) => {
            if let Err(error) = client.note_move(mailbox).await {
                tracing::warn!(%error, "Focus could not keep a recent move");
            }
            Reply::Noted
        }
        Request::Accounts => Reply::Accounts(accounts(client).await),
        Request::FilteredTabs => Reply::FilteredTabs(
            client
                .filtered_tabs()
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::Filtered {
            reason,
            offset,
            stamp,
        } => Reply::Filtered {
            stamp,
            offset,
            answer: client
                .filtered(reason, offset, postio_ui::filtered::PAGE)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::SweepPreview => Reply::SweepPreview(
            client
                .sweep_preview()
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::DigestRead {
            delivery,
            summary,
            stamp,
        } => {
            let rows = client
                .delivery_messages(delivery)
                .await
                .map_err(|error| error.to_string());
            // A summary is read only when the person brought a model; one that cannot be read is no
            // summary.
            let summary = match summary {
                true => client.digest_summary(delivery).await.ok().flatten(),
                false => None,
            };
            Reply::DigestRead {
                stamp,
                rows,
                summary,
            }
        }
        Request::ThreadSummary { message, stamp } => Reply::ThreadSummary {
            stamp,
            answer: client
                .thread_summary(message)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::CatchUp { stamp, away } => Reply::CaughtUp {
            stamp,
            answer: client
                .catch_up(away)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::SuggestQuery {
            words,
            saved,
            stamp,
        } => Reply::SuggestedQuery {
            stamp,
            query: client
                .suggest_query(words, saved, stamp)
                .await
                .ok()
                .flatten(),
        },
        Request::AskMail {
            question,
            query,
            stamp,
        } => Reply::AskedMail {
            stamp,
            answer: client
                .ask_mail(question, query)
                .await
                .unwrap_or(postio_client::protocol::AskedMail::Nothing),
        },
        Request::ModelInput { stamp } => Reply::ModelInput {
            stamp,
            text: client.model_input().await.ok().flatten(),
        },
        Request::Unsubscribe(message) => Reply::Unsubscribed(
            client
                .unsubscribe(message)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::DigestPreview {
            queries,
            since,
            stamp,
        } => Reply::DigestPreview {
            stamp,
            answer: client
                .digest_preview(queries, since)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::Proposals => {
            Reply::Proposals(client.proposals().await.map_err(|error| error.to_string()))
        }
        Request::ReviewProposal(id) => Reply::ProposalReview {
            id,
            answer: refused(client.review_proposal(id).await).map(Box::new),
        },
        Request::AcceptProposal { id, expect } => Reply::ProposalAccepted {
            id,
            answer: refused(client.accept_proposal(id, expect).await).map(|_| ()),
        },
        Request::DismissProposal(id) => Reply::ProposalDismissed {
            id,
            answer: refused(client.dismiss_proposal(id).await),
        },
        Request::DigestWaiting { names, stamp } => Reply::DigestWaiting {
            stamp,
            answer: client
                .digest_waiting(names)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::DeleteDigestRule { name, stamp } => Reply::DigestRuleDeleted {
            stamp,
            answer: client
                .delete_digest_rule(name.clone())
                .await
                .map_err(|error| error.to_string()),
            name,
        },
        Request::EventFromProse { message, stamp } => Reply::EventOffer {
            stamp,
            answer: client
                .event_from_prose(message)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ContactFromSignature { message, stamp } => Reply::ContactOffer {
            stamp,
            answer: client
                .contact_from_signature(message)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::TranslateReply {
            answering,
            draft,
            stamp,
        } => Reply::ReplyTranslated {
            stamp,
            answer: client
                .translate_reply(answering, draft)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::Rewrite {
            style,
            text,
            selection: _,
            stamp,
        } => Reply::Rewritten {
            stamp,
            answer: client
                .rewrite(style, text)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::SuggestReply {
            message,
            draft,
            stamp,
        } => Reply::ReplySuggested {
            stamp,
            answer: client
                .suggest_reply(message, draft)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::DigestLikeThis { message, stamp } => Reply::LikeThis {
            stamp,
            answer: client
                .digest_like_this(message)
                .await
                .map(|rule| rule.map(|rule| rule.queries))
                .map_err(|error| error.to_string()),
        },
        Request::SaveDigestRule {
            replacing,
            draft,
            stamp,
        } => Reply::RuleSaved {
            stamp,
            answer: client
                .save_digest_rule(replacing, draft)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::Vault { subject, stamp } => Reply::Vault {
            stamp,
            answer: client
                .vault(&subject)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::CaptureTask {
            project,
            task,
            stamp,
        } => Reply::Captured {
            stamp,
            answer: client
                .capture_task(project, task)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string()),
        },
        Request::CaptureNote { note, entry, stamp } => Reply::Captured {
            stamp,
            answer: client
                .capture_note(note, entry)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string()),
        },
        Request::Invitees { names, stamp } => {
            let today = postio_ui::clock::now().date();
            let mut found = Vec::new();
            for typed in names {
                let asked = client
                    .people(
                        postio_model::AccountScope::Unified,
                        postio_search::parse(&typed, today),
                        0,
                        1,
                    )
                    .await;
                if let Ok(people) = asked
                    && let Some(person) = people.into_iter().next()
                {
                    found.push(postio_ui::calendar::quick_add::Invited {
                        typed,
                        name: person.name.unwrap_or_else(|| person.address.clone()),
                        address: person.address,
                    });
                }
            }
            Reply::Invitees {
                stamp,
                answer: Ok(found),
            }
        }
        Request::Calendars { stamp } => Reply::Calendars {
            stamp,
            answer: match (client.calendars().await, client.accounts().await) {
                (Ok(calendars), Ok(accounts)) => Ok((calendars, accounts)),
                (Err(error), _) | (_, Err(error)) => Err(error.to_string()),
            },
        },
        Request::WorkHours => {
            Reply::WorkHours(client.work_hours().await.map_err(|error| error.to_string()))
        }
        Request::SetWorkHours { from, to } => Reply::WorkHours(
            client
                .set_work_hours(from, to)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::CalendarSync { stamp } => Reply::CalendarSync {
            stamp,
            answer: client
                .calendar_sync()
                .await
                .map_err(|error| error.to_string()),
        },
        Request::SnoozeReminder { event, starts, due } => Reply::Sent(
            client
                .snooze_reminder(event, starts, due)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::SyncCalendarsNow { stamp } => Reply::CalendarSync {
            stamp,
            answer: client
                .sync_calendars_now()
                .await
                .map_err(|error| error.to_string()),
        },
        Request::SetCalendarReminder { calendar, minutes } => Reply::Calendars {
            stamp: 0,
            answer: match (
                client.set_calendar_reminder(calendar, minutes).await,
                client.accounts().await,
            ) {
                (Ok(calendars), Ok(accounts)) => Ok((calendars, accounts)),
                (Err(error), _) | (_, Err(error)) => Err(error.to_string()),
            },
        },
        Request::CalendarOffers => Reply::CalendarOffers(
            client
                .calendar_offers()
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::TurnOffCalendars(account) => Reply::TurnedOff(
            client
                .turn_off_calendars(account)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::TurnOnCalendars(asked) => Reply::TurnedOn(
            client
                .turn_on_calendars(asked)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::SetCalendarShown { calendar, shown } => Reply::Calendars {
            stamp: 0,
            answer: match (
                client.set_calendar_shown(calendar, shown).await,
                client.accounts().await,
            ) {
                (Ok(calendars), Ok(accounts)) => Ok((calendars, accounts)),
                (Err(error), _) | (_, Err(error)) => Err(error.to_string()),
            },
        },
        Request::SetCalendarDefault {
            calendar,
            default_for,
        } => Reply::Calendars {
            stamp: 0,
            answer: match (
                client.set_calendar_default(calendar, default_for).await,
                client.accounts().await,
            ) {
                (Ok(calendars), Ok(accounts)) => Ok((calendars, accounts)),
                (Err(error), _) | (_, Err(error)) => Err(error.to_string()),
            },
        },
        Request::EventConflict(event) => Reply::EventConflict(
            client
                .event_conflict(event)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::ResolveConflict { event, resolution } => Reply::ConflictResolved(
            client
                .resolve_conflict(event, resolution)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::ComposeCheck {
            composition,
            token,
            account,
            text,
            answering,
            attached,
        } => Reply::ComposeCheck {
            composition,
            token,
            note: client
                .compose_check(account, text, answering, attached)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ComposeSubject {
            composition,
            account,
            text,
        } => Reply::ComposeSubject {
            composition,
            subject: client
                .compose_subject(account, text)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::CalendarRange { from, to, stamp } => Reply::CalendarRange {
            stamp,
            answer: client
                .occurrences_in(from, to)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::TodayWhy { stamp, messages } => Reply::TodayWhy {
            stamp,
            lines: client
                .today_why(messages)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ComingUp { now, stamp } => Reply::Coming {
            stamp,
            answer: client
                .coming_up(now)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::TodayOrder { stamp, messages } => Reply::TodayOrder {
            stamp,
            order: client
                .today_order(messages)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::OrderReading { stamp, orders } => Reply::OrderReading {
            stamp,
            lines: client
                .order_reading(orders)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::Today { now, stamp } => {
            let day_start = now
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .start_of_day()
                .map_or(now, |start| start.timestamp());
            let mut needs = std::pin::pin!(client.needs_you(now));
            let mut events = std::pin::pin!(client.agenda_page(
                postio_model::calendar::AgendaAnchor::From(day_start),
                crate::today::EVENTS_READ,
            ));
            let mut orders = std::pin::pin!(client.on_the_way(now));
            let mut bills = std::pin::pin!(client.bills_due());
            let mut follow_ups = std::pin::pin!(client.follow_ups_waiting());
            let (mut r_needs, mut r_events, mut r_orders, mut r_bills, mut r_follow_ups) =
                (None, None, None, None, None);
            // Poll all five independent reads concurrently without tying perform() to an executor.
            let (needs, events, orders, bills, follow_ups) = std::future::poll_fn(|cx| {
                use std::future::Future;
                use std::task::Poll;
                if r_needs.is_none()
                    && let Poll::Ready(value) = needs.as_mut().poll(cx)
                {
                    r_needs = Some(value);
                }
                if r_events.is_none()
                    && let Poll::Ready(value) = events.as_mut().poll(cx)
                {
                    r_events = Some(value);
                }
                if r_orders.is_none()
                    && let Poll::Ready(value) = orders.as_mut().poll(cx)
                {
                    r_orders = Some(value);
                }
                if r_bills.is_none()
                    && let Poll::Ready(value) = bills.as_mut().poll(cx)
                {
                    r_bills = Some(value);
                }
                if r_follow_ups.is_none()
                    && let Poll::Ready(value) = follow_ups.as_mut().poll(cx)
                {
                    r_follow_ups = Some(value);
                }
                if r_needs.is_some()
                    && r_events.is_some()
                    && r_orders.is_some()
                    && r_bills.is_some()
                    && r_follow_ups.is_some()
                {
                    Poll::Ready((
                        r_needs.take().expect("checked"),
                        r_events.take().expect("checked"),
                        r_orders.take().expect("checked"),
                        r_bills.take().expect("checked"),
                        r_follow_ups.take().expect("checked"),
                    ))
                } else {
                    Poll::Pending
                }
            })
            .await;
            Reply::Today {
                stamp,
                needs: needs.map_err(|error| error.to_string()),
                events: events.map_err(|error| error.to_string()),
                orders: orders.map_err(|error| error.to_string()),
                bills: bills.map_err(|error| error.to_string()),
                follow_ups: follow_ups.map_err(|error| error.to_string()),
            }
        }
        Request::AgendaPage {
            anchor,
            limit,
            stamp,
            placement,
        } => Reply::AgendaPage {
            stamp,
            placement,
            answer: client
                .agenda_page(anchor, limit)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::BarEvents { text, stamp } => Reply::BarEvents {
            stamp,
            answer: client
                .event_search(&text, crate::bar::EVENTS_COUNTED)
                .await
                .map(|(found, _)| found.len() as u64)
                .map_err(|error| error.to_string()),
        },
        Request::EventSearch { text, limit, stamp } => Reply::EventSearch {
            stamp,
            answer: client
                .event_search(&text, limit)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::EventDetail { cursor, stamp } => Reply::EventDetail {
            stamp,
            answer: client
                .event_detail(cursor)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ContactsOverview => Reply::ContactsOverview(
            client
                .contacts_overview()
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::ContactsPage {
            tab,
            after,
            skip,
            limit,
            stamp,
            page,
        } => Reply::ContactsPage {
            stamp,
            page,
            answer: client
                .contacts_page(tab, after, skip, limit)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ContactsFiltered {
            tab,
            text,
            cap,
            stamp,
        } => Reply::ContactsFiltered {
            stamp,
            answer: client
                .contacts_filtered(tab, &text, cap)
                .await
                .map_err(|error| error.to_string()),
        },
        Request::ContactPosition { person, tab } => Reply::ContactPosition {
            person,
            at: client.contact_position(person, tab).await.ok().flatten(),
        },
        Request::ContactReview { first } => {
            Reply::ContactReview(client.contact_review(first).await.unwrap_or_default())
        }
        Request::ContactMergeOf(ids) => Reply::ContactMergeOf(
            client
                .contact_merge_of(ids)
                .await
                .ok()
                .flatten()
                .map(Box::new),
        ),
        Request::ContactSuggestions => Reply::ContactSuggestions(
            client
                .contact_suggestions()
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::ContactSuggestionSet { which, on } => Reply::ContactSuggestions(
            client
                .set_contact_suggestion(which, on)
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::ContactSeen(person) => {
            Reply::ContactSeen(client.contact_seen(person).await.unwrap_or_default())
        }
        Request::ContactGroups => Reply::ContactGroups(
            client
                .contact_groups()
                .await
                .map_err(|error| error.to_string()),
        ),
        Request::ContactCard { person, stamp } => Reply::ContactCard {
            stamp,
            answer: client
                .contact_card(person)
                .await
                .map(|card| card.map(Box::new))
                .map_err(|error| error.to_string()),
        },
        Request::ContactGlance { address, stamp } => Reply::ContactGlance {
            stamp,
            glance: client
                .contact_glance(&address)
                .await
                .map(|glance| glance.map(Box::new))
                .map_err(|error| error.to_string()),
        },
        Request::FindMessage(message) => Reply::FoundMessage {
            message,
            row: client
                .message_rows(vec![message])
                .await
                .ok()
                .and_then(|rows| rows.into_iter().find(|row| row.id == message)),
        },
        Request::ThreadOf(message) => Reply::ThreadOf {
            message,
            thread: client
                .message_rows(vec![message])
                .await
                .ok()
                .and_then(|rows| rows.into_iter().find(|row| row.id == message))
                .and_then(|row| row.thread),
        },
        // A message that is no draft, or one the store cannot say, is
        // answered alike: there is nothing to settle.
        Request::DraftBehind { message, command } => Reply::DraftBehind {
            message,
            command,
            draft: client
                .draft_behind(message)
                .await
                .ok()
                .flatten()
                .map(|draft| draft.id),
        },
    }
}

async fn accounts(client: &Client) -> Result<crate::AccountsRead, String> {
    let accounts = client.accounts().await.map_err(|error| error.to_string())?;
    let mut read = crate::AccountsRead::default();
    for account in accounts.iter().filter(|account| account.enabled) {
        read.facts.push(postio_ui::focus_state::AccountFacts {
            id: account.id,
            server: account.incoming.host.clone(),
            address: account.address.address.clone(),
            name: if account.display_name.is_empty() {
                account.address.address.clone()
            } else {
                account.display_name.clone()
            },
        });
        if let Ok(mailboxes) = client.mailboxes(account.id).await {
            read.last_synced = read.last_synced.max(
                mailboxes
                    .iter()
                    .filter_map(|mailbox| mailbox.last_synced_at)
                    .max(),
            );
        }
    }
    Ok(read)
}

/// Every place there is to go, in one round, counted. Snoozed and Flagged span every account.
async fn places(client: &Client) -> Result<PlacesRead, String> {
    use postio_ui::places as rules;
    let accounts = client.accounts().await.map_err(|error| error.to_string())?;
    let enabled: Vec<_> = accounts.iter().filter(|account| account.enabled).collect();
    let mut folders = Vec::with_capacity(enabled.len());
    for account in &enabled {
        folders.push(client.mailboxes(account.id).await.unwrap_or_default());
    }
    let views = [
        (MailboxRole::Snoozed, FocusScope::Snoozed),
        (MailboxRole::Flagged, FocusScope::Flagged),
    ];
    let scopes = enabled
        .iter()
        .zip(&folders)
        .flat_map(|(account, mailboxes)| {
            mailboxes
                .iter()
                .map(|mailbox| match mailbox.role {
                    MailboxRole::Inbox => ListScope::Focus(FocusScope::Inbox),
                    _ => ListScope::Mailbox(mailbox.id),
                })
                .chain([ListScope::Outbox(account.id)])
        })
        .chain(views.map(|(_, scope)| ListScope::Focus(scope)))
        .collect();
    let mut counts = client
        .list_counts(scopes)
        .await
        .unwrap_or_default()
        .into_iter();
    let mut read = PlacesRead::default();
    let mut owners = Vec::new();
    for (account, mailboxes) in enabled.iter().zip(folders) {
        for mailbox in mailboxes {
            read.messages += searched(&mailbox);
            owners.push((mailbox.id, account.address.address.clone()));
            read.folders.push((mailbox.id, rules::place_name(&mailbox)));
            read.places.push(rules::mailbox_place(&mailbox));
            let mut entry = rules::mailbox_entry(&mailbox);
            if let Some(conversations) = counts.next().flatten() {
                entry.count = Some(conversations.to_string());
            }
            read.entries.push(entry);
        }
        let waiting = counts.next().flatten().unwrap_or(0);
        if waiting > 0 {
            read.entries.push(rules::outbox_entry(account.id, waiting));
        }
        let counted = client.label_counts(account.id).await.unwrap_or_default();
        for label in client.labels(account.id).await.unwrap_or_default() {
            let held = counted
                .iter()
                .find(|(id, _)| *id == label.id)
                .map_or(0, |(_, held)| *held);
            read.entries.push(rules::label_entry(&label, Some(held)));
            read.places.push(rules::label_place(&label));
        }
        read.contacts
            .extend(client.correspondents(account.id).await.unwrap_or_default());
    }
    for (role, _) in views {
        let view = rules::view_entry(role, counts.next().flatten());
        read.entries.retain(|entry| entry.go != view.go);
        read.entries.push(view);
    }
    if enabled.len() > 1 {
        read.owners = owners;
    }
    Ok(read)
}

/// A maintained total (ADR 0040), for every folder but drafts, junk and trash, which the search's
/// All mail leaves out (#1523).
fn searched(mailbox: &postio_model::Mailbox) -> u64 {
    match mailbox.role {
        MailboxRole::Drafts | MailboxRole::Junk | MailboxRole::Trash => 0,
        _ => u64::from(mailbox.counts.total),
    }
}

/// A message can carry only its own account's labels.
async fn labels(
    client: &Client,
    message: Option<postio_model::MessageId>,
    account: Option<postio_model::AccountId>,
    threads: Vec<postio_model::ThreadId>,
) -> Result<crate::LabelsRead, String> {
    let owner = match message {
        Some(message) => client.account_of(message).await.ok().flatten(),
        None => None,
    };
    let account = match owner.or(account) {
        Some(account) => account,
        None => client
            .accounts()
            .await
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|account| account.enabled)
            .map(|account| account.id)
            .ok_or_else(|| "there is no account to label in".to_owned())?,
    };
    let labels = client
        .labels(account)
        .await
        .map_err(|error| error.to_string())?;
    let counts = client.label_counts(account).await.unwrap_or_default();
    let carried = if threads.is_empty() {
        Vec::new()
    } else {
        client.thread_labels(threads).await.unwrap_or_default()
    };
    Ok(crate::LabelsRead {
        account,
        labels,
        counts,
        carried,
    })
}

async fn create_folder(
    client: &Client,
    message: Option<postio_model::MessageId>,
    account: Option<postio_model::AccountId>,
    name: String,
) -> Result<(postio_core::InvocationId, postio_model::AccountId, String), String> {
    let owner = match message {
        Some(message) => client.account_of(message).await.ok().flatten(),
        None => None,
    };
    let account = match owner.or(account) {
        Some(account) => account,
        None => client
            .accounts()
            .await
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|account| account.enabled)
            .map(|account| account.id)
            .ok_or_else(|| "there is no account to make a folder in".to_owned())?,
    };
    let path = name.trim().to_owned();
    let invocation = client
        .send_tracked(Command::CreateFolder {
            account: Some(account),
            parent: None,
            name: Some(path.clone()),
        })
        .await
        .map_err(|error| error.to_string())?;
    Ok((invocation, account, path))
}

async fn folders(client: &Client) -> Result<crate::FoldersRead, String> {
    let accounts = client.accounts().await.map_err(|error| error.to_string())?;
    let mut folders = Vec::new();
    for account in accounts.iter().filter(|account| account.enabled) {
        folders.extend(client.mailboxes(account.id).await.unwrap_or_default());
    }
    let destinations = || {
        folders
            .iter()
            .filter(|folder| postio_ui::pickers::is_destination(folder))
    };
    let scopes = destinations()
        .map(|folder| ListScope::Mailbox(folder.id))
        .collect();
    let counts = client.list_counts(scopes).await.unwrap_or_default();
    let conversations = destinations()
        .zip(counts)
        .filter_map(|(folder, count)| count.map(|n| (folder.id, n)))
        .collect();
    let recent = client.move_recent().await.unwrap_or_default();
    Ok(crate::FoldersRead {
        folders,
        conversations,
        recent,
    })
}

/// A role, not a name: what a provider calls its sent mail does not matter.
async fn role_folder(client: &Client, role: MailboxRole) -> Option<(MailboxId, String)> {
    let accounts = client.accounts().await.ok()?;
    for account in accounts.iter().filter(|account| account.enabled) {
        let Ok(folders) = client.mailboxes(account.id).await else {
            continue;
        };
        if let Some(folder) = folders.iter().find(|folder| folder.role == role) {
            return Some((folder.id, postio_ui::places::place_name(folder)));
        }
    }
    None
}

/// For a whole-view selection, once at the selection the host is told about with it.
async fn send(
    client: &Client,
    command: Command,
    aims: Vec<MessageTarget>,
    everything: Option<crate::Everything>,
) -> Result<(), String> {
    if let Some(crate::Everything {
        query: Some(query),
        except,
        ..
    }) = everything
    {
        return client
            .send_matching(command, postio_model::AccountScope::Unified, query, except)
            .await
            .map_err(|error| error.to_string());
    }
    if let Some(everything) = everything {
        let state = SharedState::default();
        let (sink, _) = postio_core::bridge::event_channel();
        state.update(&sink, |app| {
            let mut events = app.open_view(ViewScope::Focus {
                accounts: everything.accounts.clone(),
            });
            events.extend(app.select_all());
            for message in &everything.except {
                events.extend(app.toggle_selection(*message));
            }
            events
        });
        return client
            .clone()
            .with_state(state)
            .send(command.with_target(MessageTarget::Selection))
            .await
            .map_err(|error| error.to_string());
    }
    for aim in aims {
        client
            .send(command.clone().with_target(aim))
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// `Refresh`, aimed at the place on screen: the host reads which mailboxes
/// to sync from the view it is sent with, and this client's own state is
/// never told what Focus shows.
async fn refresh(client: &Client, viewing: Option<ViewScope>) -> Result<(), String> {
    let state = SharedState::default();
    if let Some(viewing) = viewing {
        let (sink, _) = postio_core::bridge::event_channel();
        state.update(&sink, |app| app.open_view(viewing));
    }
    client
        .clone()
        .with_state(state)
        .send(Command::Refresh)
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    use postio_client::Transport;
    use postio_client::api::Call;
    use postio_client::protocol::{FocusCounts, Req, Resp};
    use postio_core::EventEnvelope;

    use super::*;

    struct Scripted {
        asked: Mutex<Vec<Req>>,
        answers: Mutex<Vec<Resp>>,
        events: async_channel::Receiver<EventEnvelope>,
    }

    impl Transport for Scripted {
        fn call(&self, request: Req) -> Call<'static> {
            self.asked.lock().unwrap().push(request);
            let answer = self.answers.lock().unwrap().remove(0);
            Box::pin(async move { Ok(answer) })
        }
        fn post(&self, request: Req) {
            self.asked.lock().unwrap().push(request);
        }
        fn events(&self) -> async_channel::Receiver<EventEnvelope> {
            self.events.clone()
        }
    }

    fn client(answers: Vec<Resp>) -> (Client, Arc<Scripted>) {
        let (_tx, events) = async_channel::unbounded();
        let transport = Arc::new(Scripted {
            asked: Mutex::new(Vec::new()),
            answers: Mutex::new(answers),
            events,
        });
        (Client::new(transport.clone()), transport)
    }

    fn now<F: Future>(future: F) -> F::Output {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("a scripted answer is ready on the first poll"),
        }
    }

    #[test]
    fn the_index_holds_what_all_mail_searches_by_the_folders_totals() {
        let held = |role: MailboxRole| {
            let mut mailbox =
                postio_model::Mailbox::new(postio_model::AccountId::new(1), "Folder", None);
            mailbox.role = role;
            mailbox.counts.total = 40;
            super::searched(&mailbox)
        };
        assert_eq!(held(MailboxRole::Inbox), 40);
        assert_eq!(held(MailboxRole::Sent), 40);
        assert_eq!(held(MailboxRole::Regular), 40);
        for left_out in [MailboxRole::Drafts, MailboxRole::Junk, MailboxRole::Trash] {
            assert_eq!(held(left_out), 0, "{left_out:?} is not searched (#1523)");
        }
    }

    #[test]
    fn places_are_kept_now_in_the_order_they_were_left() {
        use postio_model::{FocusScope, LastPlace, ListScope};
        let (client, transport) = client(Vec::new());
        let inbox = LastPlace::Scope(ListScope::Focus(FocusScope::Inbox));
        let flagged = LastPlace::Scope(ListScope::Focus(FocusScope::Flagged));
        for place in [&inbox, &flagged] {
            assert!(
                matches!(
                    perform_now(&client, Request::RememberPlace(place.clone())),
                    Ok(Reply::Noted)
                ),
                "spawned, two places race and the earlier can land last"
            );
        }
        assert_eq!(
            *transport.asked.lock().unwrap(),
            vec![Req::SetLastPlace(inbox), Req::SetLastPlace(flagged)]
        );
    }

    #[test]
    fn counts_are_one_focus_counts_request() {
        let counts = FocusCounts {
            conversations: 312,
            unread: 41,
            has_action: 7,
            filtered_today: 186,
            ..Default::default()
        };
        let (client, transport) = client(vec![Resp::FocusCounts(counts)]);
        assert_eq!(
            now(perform(&client, Request::FocusCounts)),
            Reply::FocusCounts(Ok(counts)),
        );
        assert_eq!(*transport.asked.lock().unwrap(), vec![Req::FocusCounts]);
    }

    #[test]
    fn a_digest_read_asks_for_its_summary_only_when_told_to() {
        let delivery = postio_model::DeliveryId::new(40);
        let (listing, transport) = client(vec![Resp::Rows(Vec::new())]);
        assert_eq!(
            now(perform(
                &listing,
                Request::DigestRead {
                    delivery,
                    summary: false,
                    stamp: 3,
                }
            )),
            Reply::DigestRead {
                stamp: 3,
                rows: Ok(Vec::new()),
                summary: None,
            },
        );
        assert_eq!(
            *transport.asked.lock().unwrap(),
            vec![Req::DeliveryMessages(delivery)],
            "C6: no model, no summary read"
        );
        let (summarised, transport) =
            client(vec![Resp::Rows(Vec::new()), Resp::DigestSummary(None)]);
        let _ = now(perform(
            &summarised,
            Request::DigestRead {
                delivery,
                summary: true,
                stamp: 4,
            },
        ));
        assert_eq!(
            *transport.asked.lock().unwrap(),
            vec![
                Req::DeliveryMessages(delivery),
                Req::DigestSummary(delivery)
            ],
        );
    }

    #[test]
    fn a_link_is_looked_up_by_its_row() {
        let (client, transport) = client(vec![Resp::Rows(Vec::new())]);
        let message = postio_model::MessageId::new(42);
        assert_eq!(
            now(perform(&client, Request::FindMessage(message))),
            Reply::FoundMessage { message, row: None },
        );
        assert_eq!(
            *transport.asked.lock().unwrap(),
            vec![Req::Rows(vec![message])]
        );
    }

    /// The host works out which mailboxes to sync from the view a refresh
    /// is sent with; one sent with this client's own state said "Nothing is
    /// open to refresh" in Focus's inbox.
    #[test]
    fn a_refresh_is_sent_with_the_place_on_screen() {
        let viewing = ViewScope::Focus {
            accounts: vec![postio_model::AccountId::new(1)],
        };
        let (client, transport) = client(vec![Resp::Done]);
        assert_eq!(
            now(perform(
                &client,
                Request::Refresh {
                    viewing: Some(viewing.clone())
                }
            )),
            Reply::Sent(Ok(())),
        );
        let asked = transport.asked.lock().unwrap();
        let [Req::Send(Command::Refresh, aim)] = asked.as_slice() else {
            panic!("one refresh, sent: {asked:?}");
        };
        let mut aimed = postio_core::state::AppState::new();
        aimed.adopt(aim.clone());
        assert_eq!(aimed.viewing(), Some(&viewing));
    }

    fn accounts_and_folders(many: i64) -> Vec<Resp> {
        use postio_model::{Account, AccountId, EmailAddress, Mailbox};
        let accounts = (1..=3)
            .map(|id| {
                let mut account = Account::new(
                    "",
                    EmailAddress::new(None::<&str>, format!("ada{id}@example.com")),
                );
                account.id = AccountId::new(id);
                account.enabled = id != 3;
                account
            })
            .collect();
        let folders = |id| {
            Resp::Mailboxes(
                (0..=many)
                    .map(|n| {
                        let mut folder = Mailbox::new(AccountId::new(id), format!("F{n}"), None);
                        folder.id = MailboxId::new(id * 1000 + n);
                        folder.counts.total = 7;
                        if n == 0 {
                            folder.role = MailboxRole::Inbox;
                        }
                        folder
                    })
                    .collect(),
            )
        };
        vec![Resp::Accounts(accounts), folders(1), folders(2)]
    }

    #[test]
    fn the_move_picker_counts_only_destinations_in_one_request() {
        let mut answers = accounts_and_folders(200);
        let mut counts = vec![Some(1); 400];
        counts[199] = None;
        answers.extend([Resp::Counted(counts), Resp::MoveRecent(Vec::new())]);
        let (client, transport) = client(answers);
        let read = now(folders(&client)).unwrap();
        let requests = transport.asked.lock().unwrap();
        let destinations = (1001..=1200).chain(2001..=2200).map(MailboxId::new);
        assert_eq!(
            requests[3],
            Req::Counts(destinations.clone().map(ListScope::Mailbox).collect())
        );
        assert_eq!(
            read.conversations,
            destinations
                .filter(|id| id.get() != 1200)
                .map(|id| (id, 1))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_bar_preserves_the_order_and_fallback_of_a_failed_count() {
        use postio_model::AccountId;
        let mut answers = accounts_and_folders(2);
        answers.push(Resp::Counted(vec![
            Some(5),
            Some(41),
            None,
            Some(2),
            Some(5),
            Some(9),
            Some(8),
            Some(0),
            Some(3),
            None,
        ]));
        for _ in 0..2 {
            answers.extend([
                Resp::LabelCounts(Vec::new()),
                Resp::Labels(Vec::new()),
                Resp::Correspondents(Vec::new()),
            ]);
        }
        let (client, transport) = client(answers);
        let read = now(places(&client)).unwrap();
        let folder = |id| ListScope::Mailbox(MailboxId::new(id));
        let inbox = ListScope::Focus(FocusScope::Inbox);
        assert_eq!(
            transport.asked.lock().unwrap()[3],
            Req::Counts(vec![
                inbox,
                folder(1001),
                folder(1002),
                ListScope::Outbox(AccountId::new(1)),
                inbox,
                folder(2001),
                folder(2002),
                ListScope::Outbox(AccountId::new(2)),
                ListScope::Focus(FocusScope::Snoozed),
                ListScope::Focus(FocusScope::Flagged),
            ])
        );
        assert_eq!(read.owners.len(), 6);
        let counts = read
            .entries
            .iter()
            .map(|entry| entry.count.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(
            counts,
            [
                Some("5"),
                Some("41"),
                Some("7"),
                Some("2"),
                Some("5"),
                Some("9"),
                Some("8"),
                Some("3"),
                None
            ]
        );
    }
}

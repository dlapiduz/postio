//! What a windowed list asks for and does when the mail moves, with no toolkit or store: the one
//! policy for every frontend's list. A list reacts only to events that can change its membership or
//! order; everything else reloads. `Flagged`/`Snoozed` reload on `MessagesChanged` (the flag is the
//! membership predicate) and gate on account, since they span folders.

use std::collections::HashMap;

use postio_core::Event;
use postio_model::ids::{AccountId, MailboxId, MessageId};
use postio_model::{Arrival, ListScope, Reaction};

use crate::list::PAGE_SIZE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    /// Carried with every page: the count and rows must come from one read, or the list can be told
    /// of a total no page will fill.
    pub total: u32,
    pub rows: Vec<T>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRequest {
    pub scope: ListScope,
    pub page: u32,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    Scope(PageRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan<'a> {
    Ignore,
    InsertAtTop(u32),
    Refetch(&'a [MessageId]),
    Reload,
    Repaint,
}

/// Bounded so the repair is not a spin; three covers a read that collided with a write.
const FAILED_PAGE_ATTEMPTS: u8 = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paging {
    scope: Option<ListScope>,
    /// Cleared whenever the scope changes: page 2 of the folder just left is not page 2 of this
    /// one.
    failed: HashMap<u32, u8>,
    /// What `ListScope::Unified` needs to answer an arrival: it is the inboxes (#1692). A folder
    /// missing here is treated as if it might be an inbox.
    inboxes: HashMap<MailboxId, bool>,
}

impl Paging {
    pub fn set_folders(&mut self, folders: impl IntoIterator<Item = (MailboxId, bool)>) {
        self.inboxes = folders.into_iter().collect();
    }

    pub fn is_inbox(&self, mailbox: MailboxId) -> bool {
        self.inboxes.get(&mailbox).copied().unwrap_or(false)
    }

    pub fn open(&mut self, scope: ListScope) {
        self.scope = Some(scope);
        self.failed.clear();
    }

    pub fn scope(&self) -> Option<ListScope> {
        self.scope
    }

    /// `None` in a smart folder too: a role-scoped query is not a mailbox an action can be aimed
    /// at.
    pub fn mailbox(&self) -> Option<MailboxId> {
        self.scope.and_then(ListScope::mailbox)
    }

    pub fn fetch_for(&self, page: u32) -> Option<Fetch> {
        let scope = self.scope?;
        Some(Fetch::Scope(PageRequest {
            scope,
            page,
            offset: page * PAGE_SIZE,
            limit: PAGE_SIZE,
        }))
    }

    /// Everything unrecognised is `Plan::Ignore`: the event stream carries the whole application.
    pub fn plan<'a>(&self, event: &'a Event) -> Plan<'a> {
        let (reaction, messages): (Reaction, &[MessageId]) = match event {
            Event::ContactsChanged { names_changed } => {
                let showing = self.scope.is_some();
                return if *names_changed && showing {
                    Plan::Repaint
                } else {
                    Plan::Ignore
                };
            }
            Event::NewMail {
                account,
                mailbox,
                messages,
                ..
            } => (
                self.reaction(Arrival::NewMail, *account, Some(*mailbox)),
                messages,
            ),
            Event::MessagesChanged { account, messages } => (
                self.reaction(Arrival::MessagesChanged, *account, None),
                messages,
            ),
            Event::MessagesRemoved {
                account, mailbox, ..
            } => (
                self.reaction(Arrival::MessagesRemoved, *account, Some(*mailbox)),
                &[],
            ),
            Event::MessageListChanged { account, mailbox } => (
                self.reaction(Arrival::MessageListChanged, *account, Some(*mailbox)),
                &[],
            ),
            _ => return Plan::Ignore,
        };
        match reaction {
            Reaction::Ignore => Plan::Ignore,
            Reaction::InsertAtTop => Plan::InsertAtTop(messages.len() as u32),
            Reaction::Refetch => Plan::Refetch(messages),
            Reaction::Reload => Plan::Reload,
        }
    }

    /// `true` while within `FAILED_PAGE_ATTEMPTS`: the caller abandons the page and asks once more,
    /// quietly.
    /// `false` when out of attempts, which is when the failure is said, once.
    pub fn retry(&mut self, page: u32) -> bool {
        let attempts = self.failed.entry(page).or_insert(0);
        *attempts += 1;
        *attempts <= FAILED_PAGE_ATTEMPTS
    }

    fn reaction(
        &self,
        arrival: Arrival,
        account: AccountId,
        mailbox: Option<MailboxId>,
    ) -> Reaction {
        let inbox = mailbox.and_then(|mailbox| self.inboxes.get(&mailbox).copied());
        self.scope
            .map(|scope| scope.reaction(arrival, account, mailbox, inbox))
            .unwrap_or(Reaction::Ignore)
    }
}

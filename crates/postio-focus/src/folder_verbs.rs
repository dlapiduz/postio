//! Renaming and deleting a folder: the place's row in the popover, or from the list the folder in
//! view (ADR 0050). The session holds the rules; a folder with mail is refused here too.

use postio_core::{Command, CommandId, Event};
use postio_model::{ListScope, MailboxId};
use postio_ui::places::{self as rules, Entry};

use crate::feed::Step;
use crate::{FocusController, Intent, Request, ToastKind};

#[derive(Debug, Default)]
pub(crate) struct FolderVerbs {
    waiting_for_places: Option<CommandId>,
    deleting_in_view: Option<MailboxId>,
}

impl FocusController {
    pub(crate) fn place_verb(&mut self, token: u64, verb: CommandId) -> Vec<Step> {
        let Some(entry) = self.place(token) else {
            return Vec::new();
        };
        let Some(mailbox) = rules::folder_of(&entry) else {
            return say(rules::only_folders(verb));
        };
        match verb {
            CommandId::RenameFolder => vec![Step::Show(Intent::RenameFolder {
                token,
                name: entry.name,
            })],
            CommandId::DeleteFolder if rules::holds_mail(&entry) => say(rules::NOT_EMPTY),
            CommandId::DeleteFolder => {
                if self.in_view() == Some(mailbox) {
                    self.folder_verbs.deleting_in_view = Some(mailbox);
                }
                vec![Step::Ask(Request::Post(Command::DeleteFolder {
                    mailbox: Some(mailbox),
                }))]
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn folder_verb_in_view(&mut self, verb: CommandId) -> Vec<Step> {
        let Some(mailbox) = self.in_view() else {
            return say(rules::only_folders(verb));
        };
        if !self.bar.has_places() {
            self.folder_verbs.waiting_for_places = Some(verb);
            return self.bar.places_wanted().into_iter().collect();
        }
        let Some(token) = self
            .listed_places("")
            .into_iter()
            .find(|(_, entry)| rules::folder_of(entry) == Some(mailbox))
            .map(|(token, _)| token)
        else {
            return say(rules::only_folders(verb));
        };
        let mut steps = Vec::new();
        if verb == CommandId::RenameFolder {
            steps.push(Step::Show(Intent::OpenPlaces));
        }
        steps.extend(self.place_verb(token, verb));
        steps
    }

    pub(crate) fn rename_folder_to(&mut self, token: u64, name: &str) -> Vec<Step> {
        let Some(entry) = self.place(token) else {
            return Vec::new();
        };
        let name = name.trim();
        match rules::folder_of(&entry) {
            Some(mailbox) if !name.is_empty() && name != entry.name => {
                vec![Step::Ask(Request::Post(Command::RenameFolder {
                    mailbox: Some(mailbox),
                    name: Some(name.to_owned()),
                }))]
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn folder_places_landed(&mut self) -> Vec<Step> {
        let mut steps = Vec::new();
        if let Some(verb) = self.folder_verbs.waiting_for_places.take() {
            steps.extend(self.folder_verb_in_view(verb));
        }
        let renamed = self.in_view().and_then(|mailbox| {
            self.listed_places("")
                .into_iter()
                .find(|(_, entry)| rules::folder_of(entry) == Some(mailbox))
        });
        if let Some((_, entry)) = renamed
            && entry.name != self.place_shown()
        {
            steps.push(Step::Show(Intent::Place { name: entry.name }));
        }
        steps
    }

    pub(crate) fn folder_heard(&mut self, event: &Event) -> Vec<Step> {
        match event {
            Event::ActionCompleted { .. } => match self.folder_verbs.deleting_in_view.take() {
                Some(mailbox) if self.in_view() == Some(mailbox) => self.go_inbox(),
                _ => Vec::new(),
            },
            Event::CommandRejected { .. } => {
                self.folder_verbs.deleting_in_view = None;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn place(&self, token: u64) -> Option<Entry> {
        self.listed_places("")
            .into_iter()
            .find(|(each, _)| *each == token)
            .map(|(_, entry)| entry)
    }

    fn in_view(&self) -> Option<MailboxId> {
        match self.feed.scope()? {
            ListScope::Mailbox(mailbox) => Some(mailbox),
            _ => None,
        }
    }
}

fn say(text: &str) -> Vec<Step> {
    vec![Step::Show(Intent::Toast {
        text: text.to_owned(),
        kind: ToastKind::Notice,
    })]
}

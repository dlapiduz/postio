//! Where the list was at quit, so a start opens there (#2424).

use postio_model::{FocusScope, LastPlace, ListScope, Resumed};
use postio_ui::finder::Destination;

use crate::bar::BarMode;
use crate::feed::Step;
use crate::{Effect, FocusController, Request, Rows};

impl FocusController {
    /// A window's first list: no list is opened until the last place is read, so a start in a
    /// folder never draws the inbox first.
    pub fn resume(&mut self) -> Vec<Effect> {
        vec![Effect::Ask(self.ticket(), Request::LastPlace)]
    }

    /// The start's own opening saves nothing: what it opens is what is kept, or the inbox.
    pub(crate) fn resumed(&mut self, place: Option<Resumed>, rows: &dyn Rows) -> Vec<Step> {
        let inbox = LastPlace::Scope(ListScope::Focus(FocusScope::Inbox));
        let (steps, kept) = match place {
            Some(Resumed::Scope { scope, name }) => {
                (self.go_to_scope(scope, &name), LastPlace::Scope(scope))
            }
            Some(Resumed::Label { id, name }) => {
                let mut steps = self.go_inbox();
                steps.extend(self.go_to(Destination::Label(id), &name, rows));
                (steps, LastPlace::Label(id))
            }
            Some(Resumed::SavedSearch(key)) => {
                let mut steps = self.go_inbox();
                match self.bar.saved_query(&key) {
                    Some(query) => {
                        steps.extend(self.open_bar(BarMode::Search, &query, rows));
                        (steps, LastPlace::SavedSearch(key))
                    }
                    None => (steps, inbox),
                }
            }
            None => (self.go_inbox(), inbox),
        };
        self.last_place = Some(kept);
        steps
            .into_iter()
            .filter(|step| !matches!(step, Step::Ask(Request::RememberPlace(_))))
            .collect()
    }

    /// Asked only when the place changed, so walking back and forth writes once per change.
    pub(crate) fn remember(&mut self, place: LastPlace) -> Option<Step> {
        if self.last_place.as_ref() == Some(&place) {
            return None;
        }
        self.last_place = Some(place.clone());
        Some(Step::Ask(Request::RememberPlace(place)))
    }

    /// Back on the list from a search: the list's own place is where the window is now.
    pub(crate) fn remember_list(&mut self) -> Option<Step> {
        let scope = self.feed.scope()?;
        remembers(scope).then(|| self.remember(LastPlace::Scope(scope)))?
    }
}

/// A thread or a filter of the inbox is not somewhere a person goes; only what a place opens is.
pub(crate) fn remembers(scope: ListScope) -> bool {
    matches!(
        scope,
        ListScope::Mailbox(_)
            | ListScope::Outbox(_)
            | ListScope::Focus(FocusScope::Inbox | FocusScope::Flagged | FocusScope::Snoozed)
    )
}

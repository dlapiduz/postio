//! Status strip, banner, sync label, and visible list viewport math.

use super::*;

impl App {
    pub fn strip(&self) -> Strip {
        let focus = matches!(
            self.scope,
            Some(ListScope::Focus(
                postio_model::FocusScope::Inbox | postio_model::FocusScope::HasAction
            ))
        );
        let counts = match (self.scope, self.counts) {
            (Some(ListScope::Focus(_)), Some(counts)) => {
                postio_ui::focus_row::strip_counts(counts.conversations, counts.unread)
            }
            (Some(ListScope::Mailbox(id)), _) => {
                let unread = self
                    .places
                    .folders
                    .iter()
                    .find(|folder| folder.id == id)
                    .map_or(0, |folder| folder.counts.unread);
                postio_ui::focus_row::strip_counts(self.list.total(), unread)
            }
            _ => postio_ui::focus_row::strip_counts(self.list.total(), 0),
        };
        let has_action = self.counts.map(|counts| counts.has_action);
        let toggle = focus.then(|| Toggle {
            label: postio_ui::focus_row::has_action_label(has_action),
            on: self.has_action(),
        });
        let showing = match (self.has_action(), self.counts) {
            (true, Some(counts)) => Some(postio_ui::focus_row::showing(
                counts.has_action,
                counts.conversations,
                self.hint(postio_core::CommandId::ToggleHasAction)
                    .as_deref(),
            )),
            _ => None,
        };
        let filtered = self
            .counts
            .filter(|_| focus && self.features.filtering)
            .map(|counts| counts.filtered_today)
            .filter(|count| *count > 0)
            .map(postio_ui::filtered::today);
        let rules = (focus && self.features.digest_rules > 0)
            .then(|| postio_ui::focus_row::digest_rules(self.features.digest_rules));
        Strip {
            place: self.place_name(),
            counts,
            toggle,
            showing,
            filtered,
            rules,
            proposals: self.surfaces.proposals_waiting.clone(),
        }
    }

    pub fn calendars_settings(&self) -> Option<&postio_ui::calendar::settings::CalendarsSettings> {
        self.calendars_settings.as_ref()
    }

    pub fn calendar_trouble(&self) -> Option<&str> {
        self.calendar_trouble.as_deref()
    }

    pub fn sync_label(&self) -> postio_ui::focus_state::SyncLabel {
        let folders: Vec<(postio_model::MailboxId, String)> = self
            .folders
            .iter()
            .map(|folder| (folder.id, postio_ui::places::place_name(folder)))
            .collect();
        postio_ui::focus_state::sync_label_here(
            &self.trackers.statuses(&self.tracked),
            self.last_synced,
            &folders,
        )
    }

    pub fn banner(&self) -> Option<postio_ui::focus_state::Banner> {
        let facts: Vec<postio_ui::focus_state::AccountFacts> = self
            .accounts
            .iter()
            .filter(|account| account.enabled)
            .map(|account| postio_ui::focus_state::AccountFacts {
                id: account.id,
                server: account.incoming.host.clone(),
                address: account.address.address.clone(),
                name: if account.display_name.is_empty() {
                    account.address.address.clone()
                } else {
                    account.display_name.clone()
                },
            })
            .collect();
        postio_ui::focus_state::banner(
            &self.trackers.statuses(&self.tracked),
            &facts,
            postio_ui::clock::now().timestamp(),
        )
    }

    pub fn empty_inbox(
        &self,
        now: jiff::ZonedDateTime,
    ) -> Option<postio_ui::focus_state::EmptyInbox> {
        if self.scope != Some(ListScope::Focus(postio_model::FocusScope::Inbox))
            || self.list.total() > 0
        {
            return None;
        }
        let filtered = self.counts.map_or(0, |counts| counts.filtered_today);
        let saying = postio_ui::focus_state::inbox_saying(
            &self.trackers.statuses(&self.tracked),
            self.last_synced,
        );
        Some(
            postio_ui::focus_state::empty_inbox(
                &self.features.focus(),
                filtered,
                self.keys.keymap(),
                &now,
            )
            .saying(&saying, self.keys.keymap(), &jiff::tz::TimeZone::system()),
        )
    }

    pub fn place_name(&self) -> postio_ui::terminal::SafeText {
        match self.scope {
            Some(scope) => crate::places::name_of(&self.places, scope),
            None => postio_ui::terminal::SafeText::new(""),
        }
    }

    pub fn fits(&self) -> bool {
        crate::layout::fits(self.size.0, self.size.1)
    }

    pub fn window(&self) -> crate::layout::Window {
        crate::layout::window(
            ratatui::layout::Rect::new(0, 0, self.size.0, self.size.1),
            self.banner().is_some(),
        )
    }

    pub fn cursor(&self) -> u32 {
        self.cursor
    }

    pub fn total(&self) -> u32 {
        self.list.total()
    }

    pub(super) fn list_lines(&self) -> u16 {
        self.window().list.height
    }

    pub fn row_at(&self, position: u32) -> Option<&Row> {
        self.list.resident_at(position).map(|held| &held.row)
    }

    pub(super) fn heading_at(&self, position: u32, top: u32) -> Option<Heading> {
        let row = self.row_at(position)?;
        if self.has_action() {
            return (position == 0).then(|| {
                Heading::Text(postio_ui::focus_row::has_action_label(
                    self.counts.map(|counts| counts.has_action),
                ))
            });
        }
        let day = row.day();
        let starts = position == top
            || position
                .checked_sub(1)
                .and_then(|before| self.row_at(before))
                .is_some_and(|before| before.day() != day);
        starts.then_some(Heading::Day(day))
    }

    pub(super) fn lines_at(&self, position: u32, top: u32) -> u16 {
        crate::view::list::lines_of(self.row_at(position))
            + u16::from(self.heading_at(position, top).is_some())
    }

    pub(super) fn fit_from(&self, top: u32) -> u32 {
        let room = self.list_lines();
        let mut used = 0u16;
        let mut shown = 0u32;
        for position in top..self.list.total() {
            let lines = self.lines_at(position, top);
            if used.saturating_add(lines) > room {
                break;
            }
            used += lines;
            shown += 1;
        }
        shown.max(1)
    }

    pub(super) fn top_for_bottom(&self, cursor: u32) -> u32 {
        let room = self.list_lines();
        let day = |position: u32| u16::from(position > 0 && self.heading_at(position, 0).is_some());
        let mut top = cursor;
        let mut used = crate::view::list::lines_of(self.row_at(cursor)) + day(cursor);
        while top > 0 {
            let before = top - 1;
            let lines = crate::view::list::lines_of(self.row_at(before));
            if used.saturating_add(lines + 1) > room {
                break;
            }
            used += lines + day(before);
            top = before;
        }
        top
    }

    pub fn visible(&self) -> Vec<Visible<'_>> {
        let end = (self.top + self.fit_from(self.top)).min(self.list.total());
        (self.top..end)
            .map(|position| {
                let row = self.row_at(position);
                Visible {
                    row,
                    cursor: position == self.cursor,
                    selected: row.is_some_and(|row| self.selection.contains(row.id)),
                    heading: self.heading_at(position, self.top),
                }
            })
            .collect()
    }

    pub(super) fn move_to(&mut self, position: u32) {
        let last = self.list.total().saturating_sub(1);
        self.cursor = position.min(last);
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + self.fit_from(self.top) {
            self.top = self.top_for_bottom(self.cursor);
        }
        self.reveal();
    }

    pub(super) fn reveal(&mut self) {
        let last = self.list.total().saturating_sub(1);
        self.cursor = self.cursor.min(last);
        if self.cursor < self.top {
            self.top = self.cursor;
            return;
        }
        while self.top < self.cursor && self.cursor >= self.top + self.fit_from(self.top) {
            self.top += 1;
        }
    }

    pub(super) fn cursor_message(&self) -> Option<postio_model::MessageId> {
        self.list.peek(self.cursor)
    }
}

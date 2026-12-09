//! What Focus says about its own state: the banner, the toolbar's sync label and the empty-list
//! page, worded by `postio_ui::focus_state` and crossing as events only when they change.

ffi_record! {
    pub struct BannerFfi from (banner: postio_focus::BannerView) {
        /// The heading, in bold: "You're offline", "Can't sign in to …".
        pub heading: String,
        pub sentence: String,
        pub button: Option<BannerButtonFfi> => opt,
        pub progress: Option<BannerProgressFfi> = banner
            .progress
            .map(|(done, total)| BannerProgressFfi { done, total }),
        /// Drawn as an error (`systemRed` at a low opacity): a refused
        /// password, or an account that cannot sync.
        pub error: bool,
        /// The account a refused password is for: whose credential "Update
        /// password…" asks for.
        pub account: Option<i64> => opt_id,
    }
}

ffi_record! {
    pub struct BannerButtonFfi from postio_focus::BannerButton {
        /// "Update password…", "Retry now".
        pub label: String,
        /// The registry command a click runs: `update_credential`, `refresh`.
        pub command: String => string,
        pub key: Option<String>,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct BannerProgressFfi {
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncMarkFfi {
    /// Mail synced: "Synced 09:30".
    Synced,
    /// On its way: "Syncing 1,200 of 8,400", "Connecting", "Not synced yet".
    Syncing,
    Offline,
    Failed,
}

ffi_record! {
    pub struct EmptyPageFfi from (page: postio_ui::focus_state::EmptyInbox) {
        /// The bold line: "Inbox is empty", "Syncing your inbox…", "Nothing
        /// snoozed".
        pub heading: String,
        pub detail: Option<String>,
        /// "Next digest: Weekly · Newsletters, Saturday 16:00", when a digest
        /// rule names a time.
        pub next_digest: Option<String>,
        /// The shortcuts, only to what exists.
        pub shortcuts: Vec<EmptyShortcutFfi> = page
            .shortcuts
            .into_iter()
            .map(|(key, words, command)| EmptyShortcutFfi {
                key,
                words,
                command: command.to_string(),
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EmptyShortcutFfi {
    pub key: Option<String>,
    /// "compose", "archive", "186 filtered today".
    pub words: String,
    pub command: String,
}

impl SyncMarkFfi {
    /// The mark for a label `postio_ui::focus_state::sync_label` made, by the icon it chose.
    pub(crate) fn of(label: &postio_ui::focus_state::SyncLabel) -> Self {
        match label.icon {
            "emblem-ok-symbolic" => SyncMarkFfi::Synced,
            "network-offline-symbolic" => SyncMarkFfi::Offline,
            "dialog-warning-symbolic" => SyncMarkFfi::Failed,
            _ => SyncMarkFfi::Syncing,
        }
    }
}

#[cfg(test)]
mod tests {
    use postio_core::{ConnectionState, FailureReason};
    use postio_model::AccountId;
    use postio_ui::focus_state::sync_label_here;
    use postio_ui::status::SyncStatus;

    use super::*;

    fn standing(state: ConnectionState, progress: Option<(u32, u32)>) -> SyncMarkFfi {
        let status = SyncStatus {
            state,
            progress,
            ..SyncStatus::default()
        };
        SyncMarkFfi::of(&sync_label_here(&[(AccountId::new(1), status)], None, &[]))
    }

    #[test]
    fn every_label_has_its_own_mark() {
        assert_eq!(
            standing(
                ConnectionState::Failing {
                    reason: FailureReason::Auth
                },
                None
            ),
            SyncMarkFfi::Failed
        );
        assert_eq!(
            standing(ConnectionState::Offline, None),
            SyncMarkFfi::Offline
        );
        assert_eq!(
            standing(ConnectionState::Online, Some((1, 4))),
            SyncMarkFfi::Syncing
        );
        assert_eq!(
            standing(ConnectionState::Connecting, None),
            SyncMarkFfi::Syncing
        );
        let synced = sync_label_here(
            &[(
                AccountId::new(1),
                SyncStatus {
                    state: ConnectionState::Online,
                    ..SyncStatus::default()
                },
            )],
            Some(jiff::Timestamp::now()),
            &[],
        );
        assert_eq!(SyncMarkFfi::of(&synced), SyncMarkFfi::Synced);
        // A folder that can't sync wears the failed mark on the Mac too
        // (#1731).
        let folder = sync_label_here(
            &[(
                AccountId::new(1),
                SyncStatus {
                    state: ConnectionState::Online,
                    failing: vec![(postio_model::MailboxId::new(2), "No.".to_owned())],
                    ..SyncStatus::default()
                },
            )],
            Some(jiff::Timestamp::now()),
            &[],
        );
        assert_eq!(SyncMarkFfi::of(&folder), SyncMarkFfi::Failed);
    }
}

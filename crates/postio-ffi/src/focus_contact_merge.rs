//! The merge sheet: its words and keys are Rust's. The frontend draws `MergeSheetViewFfi`, reports
//! a click on a card, and presses Return, `n` and Escape as commands.

use postio_ui::contact_merge::MergeSheetView;

use crate::Session;
use crate::focus_contact_edit::EditButtonFfi;
use crate::focus_contacts::AvatarFfi;

ffi_record! {
    pub struct MergeCardFfi from postio_ui::contact_merge::MergeCard {
        pub avatar: AvatarFfi => into,
        pub name: String,
        /// "saved" or "not saved".
        pub source: String,
        pub address: String,
        /// "412 messages, last today".
        pub stats: String,
        /// "Keep this name and photo" or "Address kept".
        pub keep: String,
        /// Whether it is the kept record: the accent ring.
        pub kept: bool,
    }
}

ffi_record! {
    pub struct MergeResultFfi from postio_ui::contact_merge::MergeResult {
        pub avatar: AvatarFfi => into,
        pub name: String,
        pub role: String,
        /// The addresses, the primary starred.
        pub addresses: String,
        /// "Result, 431 messages, ...".
        pub line: String,
    }
}

ffi_record! {
    pub struct MergeSheetViewFfi from MergeSheetView {
        /// "These 3 look like the same person".
        pub title: String,
        pub subtitle: String,
        /// "2 sets left", none for records chosen by hand.
        pub position: Option<String>,
        pub cards: Vec<MergeCardFfi> => vec,
        /// "Why we think so".
        pub why_title: String,
        pub evidence: Vec<String>,
        pub result: MergeResultFfi => into,
        /// "Undo with Cmd-Z. ..."
        pub foot: String,
        pub not_same: EditButtonFfi => into,
        pub later: EditButtonFfi => into,
        pub merge: EditButtonFfi => into,
    }
}

#[uniffi::export]
impl Session {
    /// A click on the merge sheet's card at `index`: its name and photo are kept.
    pub fn focus_contact_merge_keep(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::ContactMergeKeep(index));
    }

    /// "Split" on the card's address: it becomes a person of its own.
    pub fn focus_contact_split(&self, address: String) {
        self.focus_driver()
            .input(postio_focus::Input::ContactSplit(address));
    }
}

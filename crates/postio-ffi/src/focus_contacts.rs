//! The known-sender popover and the Contacts view. The Mac draws `FocusContactPopover` whole and
//! reports what is not a key (a click on a sender's name or an arrival segment); the keys are
//! commands `key` resolves and `invoke` runs.

use crate::session::Session;

ffi_enum! {
    pub enum ContactArrivalFfi <-> postio_model::ContactArrival {
        Inbox,
        Digest,
        Filtered,
        Blocked,
    }
}

ffi_record! {
    pub struct AvatarFfi from postio_ui::contact_popover::Avatar {
        /// Up to two letters, or the kind's glyph.
        pub text: String,
        /// The fill, `0xRRGGBB`.
        pub rgb: u32,
        /// A circle; otherwise a rounded square.
        pub round: bool,
    }
}

ffi_record! {
    pub struct PopoverTileFfi from postio_ui::contact_popover::Tile {
        /// "431", "today", "—".
        pub value: String,
        pub caption: String,
    }
}

ffi_record! {
    pub struct OpenLineFfi from postio_ui::contact_popover::OpenLine {
        /// "Waiting on you", "Waiting on Ada".
        pub label: String,
        pub text: String,
        /// Whether the move is the user's: the label is drawn in the accent.
        pub yours: bool,
        pub message: i64 => id,
    }
}

ffi_record! {
    pub struct ArrivalOptionFfi from postio_ui::contact_popover::ArrivalOption {
        /// "Inbox", "Digest", "Filtered out".
        pub label: String,
        pub arrival: ContactArrivalFfi => into,
        pub on: bool,
    }
}

ffi_record! {
    pub struct PopoverActionFfi from postio_ui::contact_popover::Action {
        /// "All mail", "Write", "Open card".
        pub label: String,
        /// The command a click runs, by its stable id, through `invoke`.
        pub command: String => string,
        /// Its key as the keymap in force spells it.
        pub key: Option<String>,
        /// Drawn filled: the ↩ action.
        pub primary: bool,
        pub enabled: bool,
    }
}

ffi_record! {
    pub struct PopoverIntroFfi from postio_ui::contact_popover::IntroView {
        /// "Sent 1 message, today 13:47".
        pub sent: String,
        /// "Not saved yet. First email today; Ben Adeyemi is on copy."
        pub status: String,
        /// "From their signature"; none when the signature said nothing.
        pub signature_title: Option<String>,
        pub signature_lines: Vec<String>,
        /// "Read on this Mac. Added only if you save."
        pub signature_foot: Option<String>,
    }
}

ffi_record! {
    pub struct ContactPopoverViewFfi from postio_ui::contact_popover::PopoverView {
        pub address: String,
        pub avatar: AvatarFfi => into,
        pub name: String,
        pub subline: String,
        /// "Finance lead, Northwind Partners".
        pub role: String,
        pub tiles: Vec<PopoverTileFfi> => vec,
        pub open: Vec<OpenLineFfi> => vec,
        /// "Mail from Ada arrives in".
        pub arrival_title: String,
        pub arrival: Vec<ArrivalOptionFfi> => vec,
        /// All mail, Write, Open card; or Add contact, Not now, Ignore sender.
        pub actions: Vec<PopoverActionFfi> => vec,
        /// For a sender not yet saved: in place of the tiles and open lines.
        pub intro: Option<PopoverIntroFfi> => opt,
        /// The arrival control's own keys: "Left/Right" choose, "0" default
        /// rules.
        pub hints: Vec<crate::focus_surfaces::FocusHintFfi> => vec,
    }
}

#[uniffi::export]
impl Session {
    /// A click on a sender's name: the popover for this address, arriving as `FocusContactPopover`;
    /// none for an address nobody owns.
    pub fn focus_contact_popover_at(&self, address: String) {
        self.focus_driver()
            .input(postio_focus::Input::ContactPopoverAt(address));
    }

    /// A click on a segment of the arrival control: where their mail
    /// arrives from now, applied at once, with the engine's undo toast.
    pub fn focus_contact_arrival(&self, arrival: ContactArrivalFfi) {
        self.focus_driver()
            .input(postio_focus::Input::ContactArrival(arrival.into()));
    }
}

ffi_enum! {
    pub enum ContactTabFfi <-> postio_model::ContactTab {
        All,
        People,
        Companies,
        Lists,
        Automated,
    }
}

ffi_record! {
    pub struct ContactTabViewFfi from postio_ui::contacts_view::TabView {
        /// Which; what a click says to `focus_contacts_tab`.
        pub tab: ContactTabFfi => into,
        /// "People".
        pub title: String,
        /// "612"; `None` for All.
        pub count: Option<String>,
        pub on: bool,
    }
}

ffi_record! {
    pub struct ContactReviewLineFfi from postio_ui::contacts_view::ReviewLine {
        pub lead: String,
        pub text: String,
        pub button: String,
        pub key: Option<String>,
        pub enabled: bool,
    }
}

ffi_record! {
    pub struct ContactsStripFfi from postio_ui::contacts_view::StripView {
        pub title: String,
        /// `g c`.
        pub key: Option<String>,
        /// "1,533".
        pub total: String,
        pub tabs: Vec<ContactTabViewFfi> => vec,
        /// "Filter contacts".
        pub filter_placeholder: String,
        pub filter_key: Option<String>,
        /// "New contact".
        pub new_label: String,
        pub new_key: Option<String>,
        pub new_enabled: bool,
        /// The review line; hidden when `None`.
        pub review: Option<ContactReviewLineFfi> => opt,
    }
}

ffi_record! {
    pub struct ContactsFooterFfi from postio_ui::contacts_view::FooterView {
        pub hints: Vec<crate::focus_surfaces::FocusHintFfi> => vec,
        pub status: String,
    }
}

ffi_record! {
    pub struct ContactsViewFfi from postio_focus::ContactsView {
        pub strip: ContactsStripFfi => into,
        pub footer: ContactsFooterFfi => into,
        pub total: u32,
        pub filter: String,
        pub loaded: bool,
    }
}

ffi_record! {
    pub struct ContactRowViewFfi from (row: postio_ui::contacts_view::RowView) {
        pub id: i64 => id,
        pub avatar: AvatarFfi => into,
        pub name: String,
        pub tag: Option<String>,
        /// The address, with `+2`.
        pub address: String,
        pub when: String,
        pub count_line: String,
        pub letter: Option<String> = row.letter.map(|letter| letter.to_string()),
        pub marked: bool,
    }
}

ffi_record! {
    pub struct CardButtonFfi from postio_ui::contacts_view::CardButton {
        /// "Write".
        pub label: String,
        pub command: String => string,
        pub key: Option<String>,
        pub primary: bool,
        pub enabled: bool,
    }
}

ffi_record! {
    pub struct CardAddressFfi from postio_ui::contacts_view::AddressLine {
        pub address: String,
        pub primary: bool,
        pub note: String,
        /// "bounced 2 Sep".
        pub bounced: Option<String>,
        /// Whether it can be split off into a person of its own.
        pub can_split: bool,
    }
}

ffi_record! {
    pub struct CardSwitchFfi from (line: postio_ui::contacts_view::SwitchLine) {
        pub title: String,
        pub note: String,
        pub on: bool,
        pub can_toggle: bool = line.switch.is_some(),
    }
}

ffi_record! {
    pub struct CardMonthsFfi from (months: postio_ui::contacts_view::MonthStrip) {
        /// Twelve heights, oldest first, in thousandths of the tallest month
        /// (0 to 1000).
        pub bars: Vec<u16> = months
            .bars
            .into_iter()
            .map(|bar| (bar.clamp(0.0, 1.0) * 1000.0).round() as u16)
            .collect(),
        /// "Oct 2025".
        pub from: String,
        /// "messages per month".
        pub caption: String,
        /// "Sep 2026".
        pub to: String,
    }
}

ffi_record! {
    /// A line of "Open between you" or "Recent issues".
    pub struct CardLineFfi from postio_ui::contacts_view::CardLine {
        pub label: String,
        pub text: String,
        /// "opened".
        pub state: String,
        pub yours: bool,
    }
}

ffi_record! {
    pub struct CardFileFfi from postio_ui::contacts_view::FileChipView {
        /// `XLSX`.
        pub kind: String,
        pub name: String,
    }
}

ffi_record! {
    pub struct ContactCardViewFfi from postio_ui::contacts_view::CardView {
        pub id: i64 => id,
        pub avatar: AvatarFfi => into,
        pub name: String,
        pub role: String,
        pub buttons: Vec<CardButtonFfi> => vec,
        pub addresses_title: String,
        pub addresses: Vec<CardAddressFfi> => vec,
        /// "Also seen as ...".
        pub also_seen: Option<String>,
        /// "How mail from Ada arrives".
        pub arrival_title: String,
        pub arrival: Vec<ArrivalOptionFfi> => vec,
        pub switches: Vec<CardSwitchFfi> => vec,
        pub notes_title: String,
        pub notes: Option<String>,
        pub notes_foot: String,
        pub stats_title: String,
        pub tiles: Vec<PopoverTileFfi> => vec,
        pub months: CardMonthsFfi => into,
        pub lines_title: String,
        pub lines: Vec<CardLineFfi> => vec,
        pub files_title: Option<String>,
        pub files: Vec<CardFileFfi> => vec,
        pub keys_title: Option<String>,
        pub keys: Vec<CardKeyFfi> => vec,
    }
}

ffi_record! {
    pub struct CardKeyFfi from postio_ui::contacts_view::KeyLine {
        pub fingerprint: String,
        pub text: String,
    }
}

#[uniffi::export]
impl Session {
    /// The Contacts list's row at `index`, or `None` while its page is on its way: a miss asks for
    /// the page, and `FocusContactsRows` says when to draw it. Synchronous.
    pub fn focus_contacts_row(&self, index: u32) -> Option<ContactRowViewFfi> {
        self.focus_driver().contacts_row(index).map(Into::into)
    }

    pub fn focus_contacts_total(&self) -> u32 {
        self.focus_driver().contacts_total()
    }

    pub fn focus_contacts_cursor(&self) -> Option<u32> {
        self.focus_driver().contacts_cursor()
    }

    /// The card beside the list, once it has been read.
    pub fn focus_contacts_card(&self) -> Option<ContactCardViewFfi> {
        self.focus_driver().contacts_card().map(Into::into)
    }

    pub fn focus_contacts_tab(&self, tab: ContactTabFfi) {
        self.focus_driver()
            .input(postio_focus::Input::ContactsTab(tab.into()));
    }

    pub fn focus_contacts_filter(&self, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::ContactsFilterTyped(text));
    }

    pub fn focus_contacts_point(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::ContactsPoint(index));
    }
}

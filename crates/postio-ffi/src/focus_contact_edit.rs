//! The Edit and New contact form: its content, rules and Esc ladder are Rust's. The frontend draws
//! `ContactEditViewFfi`, reports each `EditChangeFfi`, and presses Cmd-S and Escape as commands.

use postio_focus::EditChange;
use postio_model::{AddressLabel, ShowAs};
use postio_ui::contact_edit::{EditView, FormField};

use crate::ContactKindFfi;
use crate::Session;
use crate::focus_contacts::AvatarFfi;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ShowAsFfi {
    Full,
    First,
    /// "Last, first".
    LastFirst,
}

impl From<ShowAsFfi> for ShowAs {
    fn from(style: ShowAsFfi) -> Self {
        match style {
            ShowAsFfi::Full => Self::Full,
            ShowAsFfi::First => Self::First,
            ShowAsFfi::LastFirst => Self::LastFirst,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AddressLabelFfi {
    Work,
    Personal,
    Old,
}

impl From<AddressLabelFfi> for AddressLabel {
    fn from(label: AddressLabelFfi) -> Self {
        match label {
            AddressLabelFfi::Work => Self::Work,
            AddressLabelFfi::Personal => Self::Personal,
            AddressLabelFfi::Old => Self::Old,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum EditChangeFfi {
    Kind {
        kind: ContactKindFfi,
    },
    Given {
        text: String,
    },
    Family {
        text: String,
    },
    ShowAs {
        style: ShowAsFfi,
    },
    Title {
        text: String,
    },
    Company {
        text: String,
    },
    Address {
        index: u32,
        text: String,
    },
    Label {
        index: u32,
        /// The type, or none.
        label: Option<AddressLabelFfi>,
    },
    Primary {
        index: u32,
    },
    AddAddress,
    RemoveAddress {
        index: u32,
    },
    AddGroup {
        name: String,
    },
    GroupQuery {
        /// What is typed; none puts it away.
        query: Option<String>,
    },
    GroupPick {
        index: u32,
    },
    Seen {
        index: u32,
        /// Whether it is Ignore rather than the main action.
        secondary: bool,
    },
    RemoveGroup {
        index: u32,
    },
}

impl From<EditChangeFfi> for EditChange {
    fn from(change: EditChangeFfi) -> Self {
        match change {
            EditChangeFfi::Kind { kind } => Self::Kind(kind.into()),
            EditChangeFfi::Given { text } => Self::Given(text),
            EditChangeFfi::Family { text } => Self::Family(text),
            EditChangeFfi::ShowAs { style } => Self::ShowAs(style.into()),
            EditChangeFfi::Title { text } => Self::Title(text),
            EditChangeFfi::Company { text } => Self::Company(text),
            EditChangeFfi::Address { index, text } => Self::Address { index, text },
            EditChangeFfi::Label { index, label } => Self::Label {
                index,
                label: label.map(Into::into),
            },
            EditChangeFfi::Primary { index } => Self::Primary(index),
            EditChangeFfi::AddAddress => Self::AddAddress,
            EditChangeFfi::RemoveAddress { index } => Self::RemoveAddress(index),
            EditChangeFfi::AddGroup { name } => Self::AddGroup(name),
            EditChangeFfi::RemoveGroup { index } => Self::RemoveGroup(index),
            EditChangeFfi::GroupQuery { query } => Self::GroupQuery(query),
            EditChangeFfi::GroupPick { index } => Self::GroupPick(index),
            EditChangeFfi::Seen { index, secondary } => Self::Seen { index, secondary },
        }
    }
}

ffi_record! {
    pub struct EditSegmentFfi from postio_ui::contact_edit::Segment {
        pub label: String,
        pub on: bool,
    }
}

ffi_record! {
    pub struct EditAddressFfi from postio_ui::contact_edit::AddressRowView {
        pub text: String,
        pub label: String,
        pub primary: bool,
        /// Whether a bounce named it.
        pub bounced: bool,
    }
}

ffi_record! {
    pub struct EditSeenFfi from postio_ui::contact_edit::SeenRow {
        pub what: String,
        pub from: String,
        /// "Add phone", "Add website" or "Remove".
        pub action: String,
        /// "Ignore", for one only offered.
        pub secondary: Option<String>,
    }
}

ffi_record! {
    pub struct EditButtonFfi from postio_ui::contact_edit::EditButton {
        pub label: String,
        /// Its key, as the registry spells it.
        pub key: Option<String>,
    }
}

ffi_record! {
    pub struct EditHintFfi from postio_ui::hints::Hint {
        pub key: String,
        pub label: String,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FormFieldFfi {
    Given,
    Address { index: u32 },
    Group,
}

impl From<FormField> for FormFieldFfi {
    fn from(field: FormField) -> Self {
        match field {
            FormField::Given => Self::Given,
            FormField::Address(index) => Self::Address {
                index: index as u32,
            },
            FormField::Group => Self::Group,
        }
    }
}

ffi_record! {
    pub struct GroupOptionFfi from postio_ui::contact_edit::GroupOption {
        pub label: String,
        pub is_new: bool,
    }
}

ffi_record! {
    pub struct GroupPickerFfi from postio_ui::contact_edit::GroupPicker {
        pub query: String,
        pub options: Vec<GroupOptionFfi> => vec,
    }
}

ffi_record! {
    pub struct ContactEditViewFfi from EditView {
        /// "Editing Ada Moreno".
        pub title: String,
        /// "saved in Postio".
        pub note: String,
        pub cancel: EditButtonFfi => into,
        pub save: EditButtonFfi => into,
        pub avatar: AvatarFfi => into,
        pub photo_note: String,
        pub kinds: Vec<EditSegmentFfi> => vec,
        pub kind_note: String,
        pub given: String,
        pub family: String,
        pub show_as: Vec<EditSegmentFfi> => vec,
        pub show_note: String,
        pub work_title: String,
        pub work_company: String,
        pub addresses: Vec<EditAddressFfi> => vec,
        pub add_address: String,
        pub address_note: String,
        pub seen: Vec<EditSeenFfi> => vec,
        pub groups: Vec<String>,
        pub add_group: String,
        pub group_picker: Option<GroupPickerFfi> => opt,
        pub group_note: String,
        pub problem: Option<String>,
        pub armed: Option<String>,
        pub hints: Vec<EditHintFfi> => vec,
        pub focus: FormFieldFfi => into,
    }
}

#[uniffi::export]
impl Session {
    pub fn focus_contact_edit(&self) -> Option<ContactEditViewFfi> {
        self.focus_driver().contact_edit().map(Into::into)
    }

    pub fn focus_contact_edit_change(&self, change: EditChangeFfi) {
        self.focus_driver()
            .input(postio_focus::Input::ContactEditChange(change.into()));
    }

    pub fn focus_contact_card_switch(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::ContactCardSwitch(index));
    }
}

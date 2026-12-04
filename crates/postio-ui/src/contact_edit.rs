//! The Edit and New contact form in words, with no toolkit. Content and rules are
//! `postio_model::ContactForm`'s; its state is `postio-focus`'s.

use postio_core::{CommandId, Keymap};
use postio_model::{ContactForm, ContactKind, ShowAs};

use crate::contact_popover::{Avatar, avatar};
use crate::hints::{Hint, fixed, hint};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub label: String,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressRowView {
    pub text: String,
    pub label: String,
    pub primary: bool,
    pub bounced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenRow {
    pub what: String,
    pub from: String,
    pub action: String,
    pub secondary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditButton {
    pub label: String,
    pub key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormField {
    #[default]
    Given,
    Address(usize),
    Group,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupOption {
    pub label: String,
    pub name: String,
    pub is_new: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupPicker {
    pub query: String,
    pub options: Vec<GroupOption>,
}

/// Existing groups not already on the form that contain `query`, then `New group <query>` unless
/// that name exists.
pub fn group_options(known: &[String], chosen: &[String], query: &str) -> Vec<GroupOption> {
    let query = query.trim();
    let wanted = query.to_lowercase();
    let mut options: Vec<GroupOption> = known
        .iter()
        .filter(|name| !chosen.iter().any(|c| c.eq_ignore_ascii_case(name)))
        .filter(|name| name.to_lowercase().contains(&wanted))
        .map(|name| GroupOption {
            label: name.clone(),
            name: name.clone(),
            is_new: false,
        })
        .collect();
    let exists = known
        .iter()
        .chain(chosen.iter())
        .any(|name| name.eq_ignore_ascii_case(query));
    if !query.is_empty() && !exists {
        options.push(GroupOption {
            label: format!("New group {query}"),
            name: query.to_owned(),
            is_new: true,
        });
    }
    options
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditView {
    pub title: String,
    pub note: String,
    pub cancel: EditButton,
    pub save: EditButton,
    pub avatar: Avatar,
    pub photo_note: String,
    pub kinds: Vec<Segment>,
    pub kind_note: String,
    pub given: String,
    pub family: String,
    pub show_as: Vec<Segment>,
    pub show_note: String,
    pub work_title: String,
    pub work_company: String,
    pub addresses: Vec<AddressRowView>,
    pub add_address: String,
    pub address_note: String,
    pub seen: Vec<SeenRow>,
    pub groups: Vec<String>,
    pub add_group: String,
    pub group_picker: Option<GroupPicker>,
    pub group_note: String,
    pub problem: Option<String>,
    pub armed: Option<String>,
    pub hints: Vec<Hint>,
    pub focus: FormField,
}

#[derive(Debug, Clone, Copy)]
pub struct EditContext<'a> {
    pub form: &'a ContactForm,
    pub is_new: bool,
    pub kind_detected: bool,
    pub id: i64,
    pub armed: bool,
    pub show_problem: bool,
    pub focus: FormField,
    pub known_groups: &'a [String],
    pub seen: &'a [postio_model::SeenItem],
    pub group_query: Option<&'a str>,
    pub synced_with: Option<&'a str>,
}

pub fn kind_title(kind: ContactKind) -> &'static str {
    match kind {
        ContactKind::Person => "Person",
        ContactKind::Company => "Company",
        ContactKind::List => "List",
        ContactKind::Newsletter => "Newsletter",
        ContactKind::Automated => "Automated",
    }
}

fn seen_row(item: &postio_model::SeenItem) -> SeenRow {
    use postio_model::DetailKind;
    let (noun, add) = match item.kind {
        DetailKind::Phone => ("phone number", "Add phone"),
        DetailKind::Url => ("website", "Add website"),
    };
    if item.kept {
        SeenRow {
            what: item.value.clone(),
            from: format!("{noun}, kept"),
            action: "Remove".to_owned(),
            secondary: None,
        }
    } else {
        SeenRow {
            what: item.value.clone(),
            from: format!("{noun} in their signature"),
            action: add.to_owned(),
            secondary: Some("Ignore".to_owned()),
        }
    }
}

fn escape_key(keymap: &Keymap) -> String {
    if keymap.platform() == Some(postio_config::paths::Platform::Apple) {
        "Esc".to_owned()
    } else {
        keymap
            .binding(CommandId::Back)
            .map_or_else(|| "Esc".to_owned(), str::to_owned)
    }
}

pub fn view(ctx: &EditContext<'_>, keymap: &Keymap) -> EditView {
    let form = ctx.form;
    let name = form.full_name();
    let named = if name.is_empty() && !form.company.trim().is_empty() {
        form.company.trim().to_owned()
    } else {
        name.clone()
    };
    let they = "their";
    let title = if ctx.is_new {
        "New contact".to_owned()
    } else {
        format!(
            "Editing {}",
            if named.is_empty() { "contact" } else { &named }
        )
    };
    let button = |label: &str, command| EditButton {
        label: label.to_owned(),
        key: keymap.binding(command).map(str::to_owned),
    };
    let kinds = ContactKind::ALL
        .iter()
        .map(|kind| Segment {
            label: kind_title(*kind).to_owned(),
            on: *kind == form.kind,
        })
        .collect();
    let kind_note = if ctx.kind_detected {
        format!("Detected from {they} mail. Only people and companies sync to Contacts.")
    } else {
        "Set by you. Only people and companies sync to Contacts.".to_owned()
    };
    let show_as = [ShowAs::Full, ShowAs::First, ShowAs::LastFirst]
        .iter()
        .map(|style| Segment {
            label: {
                let text = form.shown_as(*style);
                if text.is_empty() {
                    match style {
                        ShowAs::Full => "Full name".to_owned(),
                        ShowAs::First => "First name".to_owned(),
                        _ => "Last, first".to_owned(),
                    }
                } else {
                    text
                }
            },
            on: *style == form.show_as,
        })
        .collect();
    let addresses = form
        .addresses
        .iter()
        .enumerate()
        .map(|(index, row)| crate::contact_edit::AddressRowView {
            text: row.address.clone(),
            label: row.label_text(),
            primary: index == form.primary,
            bounced: row.bounced,
        })
        .collect();
    let problem = ctx
        .show_problem
        .then(|| form.problem().map(|problem| problem.text()))
        .flatten();
    let hints = [
        Some(fixed(
            "Tab",
            "next field",
            "moving between a form's fields is the toolkit's",
        )),
        hint(keymap, CommandId::ContactSave, "save"),
        hint(keymap, CommandId::Back, "cancel"),
    ]
    .into_iter()
    .flatten()
    .collect();
    EditView {
        title,
        note: crate::contacts_sync::synced_bar_note(ctx.synced_with),
        cancel: button("Cancel", CommandId::Back),
        save: button("Save", CommandId::ContactSave),
        avatar: avatar(
            postio_model::ContactId::new(ctx.id),
            if named.is_empty() { "?" } else { &named },
            form.kind,
        ),
        photo_note: "Initials until you add one.".to_owned(),
        kinds,
        kind_note,
        given: form.given.clone(),
        family: form.family.clone(),
        show_as,
        show_note: "What the inbox shows for their mail, whatever name their mail client sends."
            .to_owned(),
        work_title: form.title.clone(),
        work_company: form.company.clone(),
        addresses,
        add_address: "+ Add address".to_owned(),
        address_note: {
            let who = if form.given.trim().is_empty() {
                "this contact"
            } else {
                form.given.trim()
            };
            format!(
                "The filled circle is where replies and new mail go. Mail from any of them counts as {who}{}",
                if who.ends_with('.') { "" } else { "." }
            )
        },
        seen: ctx.seen.iter().map(seen_row).collect(),
        groups: form.groups.clone(),
        add_group: "+ Add to group".to_owned(),
        group_picker: ctx.group_query.map(|query| GroupPicker {
            query: query.to_owned(),
            options: group_options(ctx.known_groups, &form.groups, query),
        }),
        group_note:
            "Groups work as recipients (to:Atlas core) and as search filters (from:@Finance)."
                .to_owned(),
        problem,
        armed: ctx.armed.then(|| {
            format!(
                "Press {} again to discard your changes.",
                escape_key(keymap)
            )
        }),
        hints,
        focus: ctx.focus,
    }
}

//! Add account opened from Calendar (spec 017 screen 08): each mail account with its calendars'
//! state, the selected one's sign-in, and a way to add a mail account first (O4).

use postio_model::calendar::{CalendarOffer, OfferKind, TurnOnRefusal};
use postio_model::ids::AccountId;

pub const TITLE: &str = "Add an account";
pub const LEDE: &str = "Calendars sync with one of your mail accounts. Everything still works \
                        offline.";
pub const ADD_MAIL: &str = "Add a mail account";
pub const KEYRING: &str = "Passwords are kept in the system keyring, never in Postio's files.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferField {
    Address,
    Username,
    Password,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Typed {
    pub address: String,
    pub username: Option<String>,
    pub password: String,
}

impl Typed {
    pub fn set(&mut self, field: OfferField, text: String) {
        match field {
            OfferField::Address => self.address = text,
            OfferField::Username => self.username = Some(text),
            OfferField::Password => self.password = text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    Manage,
    AddMailAccount,
}

impl RowAction {
    pub fn label(self) -> &'static str {
        match self {
            RowAction::Manage => "Manage",
            RowAction::AddMailAccount => "Add",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferRow {
    pub account: Option<AccountId>,
    pub badge: String,
    pub title: String,
    pub detail: String,
    pub said: String,
    pub action: Option<RowAction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldView {
    pub field: OfferField,
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub help: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddAccountView {
    pub title: String,
    pub lede: String,
    pub rows: Vec<OfferRow>,
    pub selected: usize,
    pub fields: Vec<FieldView>,
    pub syncs: Option<String>,
    pub error: Option<String>,
    pub connect: Option<String>,
    pub connect_key: Option<String>,
    pub cancel_key: Option<String>,
    pub busy: bool,
    pub footer: String,
}

fn row(offer: &CalendarOffer) -> OfferRow {
    let provider = offer.provider.clone();
    let (badge, name) = match offer.kind {
        OfferKind::Google => ("G".to_owned(), "Google".to_owned()),
        OfferKind::KnownServer => (
            provider
                .as_deref()
                .and_then(|name| name.chars().next())
                .map_or_else(|| "@".to_owned(), |first| first.to_lowercase().collect()),
            provider.unwrap_or_else(|| "CalDAV".to_owned()),
        ),
        OfferKind::Discovered => ("@".to_owned(), "Other CalDAV".to_owned()),
    };
    let (detail, said, action) = match (offer.kind, offer.on) {
        (OfferKind::Google, _) => (
            "Mail connected \u{b7} Google's calendars sync in a later version".to_owned(),
            String::new(),
            Some(RowAction::Manage),
        ),
        (_, true) => (
            "Calendars on, synced with this account".to_owned(),
            "on".to_owned(),
            Some(RowAction::Manage),
        ),
        (OfferKind::KnownServer, false) if offer.password_help.is_some() => (
            "Signs in with an app-specific password".to_owned(),
            String::new(),
            None,
        ),
        (OfferKind::KnownServer, false) => (
            "Signs in with this account's password".to_owned(),
            String::new(),
            None,
        ),
        (OfferKind::Discovered, false) => (
            "Fastmail, Nextcloud, a work server: any address that speaks CalDAV".to_owned(),
            String::new(),
            None,
        ),
    };
    OfferRow {
        account: Some(offer.account),
        badge,
        title: format!("{name} \u{b7} {}", offer.address),
        detail,
        said,
        action,
    }
}

fn fields(offer: &CalendarOffer, typed: &Typed) -> Vec<FieldView> {
    let mut fields = Vec::new();
    if offer.kind == OfferKind::Discovered {
        let domain = offer
            .address
            .rsplit_once('@')
            .map_or("", |(_, domain)| domain);
        fields.push(FieldView {
            field: OfferField::Address,
            label: "Calendar address".to_owned(),
            value: typed.address.clone(),
            placeholder: format!("Found from {domain} when left empty"),
            help: Some("The server's https:// address, as its settings page gives it.".to_owned()),
        });
    }
    fields.push(FieldView {
        field: OfferField::Username,
        label: "Username".to_owned(),
        value: typed
            .username
            .clone()
            .unwrap_or_else(|| offer.username.clone()),
        placeholder: offer.address.clone(),
        help: None,
    });
    let app = offer.password_help.is_some();
    let made = offer
        .password_help
        .as_deref()
        .map(|url| format!("Make one at {}. ", url.trim_start_matches("https://")))
        .unwrap_or_default();
    let reuse = if offer.mail_password_serves {
        "Leave it empty to use the one your mail signs in with. "
    } else {
        ""
    };
    fields.push(FieldView {
        field: OfferField::Password,
        label: if app { "App password" } else { "Password" }.to_owned(),
        value: typed.password.clone(),
        placeholder: if offer.mail_password_serves {
            "The same as your mail's".to_owned()
        } else {
            String::new()
        },
        help: Some(format!("{made}{reuse}It's kept in the system keyring.")),
    });
    fields
}

pub fn refusal(refused: &TurnOnRefusal, address: &str) -> String {
    let domain = address
        .rsplit_once('@')
        .map_or(address, |(_, domain)| domain);
    match refused {
        TurnOnRefusal::NoServer => {
            format!("Postio found no calendar server for {domain}. Enter its address.")
        }
        TurnOnRefusal::NotHttps => {
            "A calendar address starts with https://, so the password never travels in the clear."
                .to_owned()
        }
        TurnOnRefusal::NeedsPassword => {
            "Enter the password for this account's calendars.".to_owned()
        }
        TurnOnRefusal::Password => {
            "The server refused that password. An app password must be copied whole.".to_owned()
        }
        TurnOnRefusal::Unreachable => {
            "Postio couldn't reach the server. Check the address, or try again when online."
                .to_owned()
        }
        TurnOnRefusal::Refused => "The server refused Postio's requests.".to_owned(),
        TurnOnRefusal::Google => "Google's calendars sync in a later version.".to_owned(),
        TurnOnRefusal::Store(why) => why.clone(),
    }
}

/// `selected` past the offers is the Add a mail account row.
pub fn add_account(
    offers: &[CalendarOffer],
    selected: usize,
    typed: &Typed,
    error: Option<String>,
    busy: bool,
    keymap: &postio_core::Keymap,
) -> AddAccountView {
    let mut rows: Vec<OfferRow> = offers.iter().map(row).collect();
    rows.push(OfferRow {
        account: None,
        badge: "+".to_owned(),
        title: ADD_MAIL.to_owned(),
        detail: "Calendars come with a mail account: add one, then turn its calendars on."
            .to_owned(),
        said: String::new(),
        action: Some(RowAction::AddMailAccount),
    });
    let selected = selected.min(rows.len() - 1);
    let chosen = offers
        .get(selected)
        .filter(|offer| !offer.on && offer.kind != OfferKind::Google);
    let connect = match offers.get(selected) {
        Some(offer) if chosen.is_some() => Some(match (offer.kind, &offer.provider) {
            (OfferKind::KnownServer, Some(provider)) => format!("Connect {provider}"),
            _ => "Connect".to_owned(),
        }),
        Some(_) => None,
        None => Some(ADD_MAIL.to_owned()),
    };
    AddAccountView {
        title: TITLE.to_owned(),
        lede: LEDE.to_owned(),
        selected,
        fields: chosen.map(|offer| fields(offer, typed)).unwrap_or_default(),
        syncs: chosen.map(|_| "Calendars, both ways. Mail is unchanged.".to_owned()),
        error,
        connect,
        connect_key: crate::hints::key(keymap, postio_core::CommandId::OpenMessage),
        cancel_key: crate::hints::key(keymap, postio_core::CommandId::Back),
        busy,
        footer: KEYRING.to_owned(),
        rows,
    }
}

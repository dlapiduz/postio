use postio_model::ids::AccountId;
use postio_ui::calendar::accounts::{AddAccountView, FieldView, OfferField, OfferRow, RowAction};

use crate::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OfferFieldFfi {
    Address,
    Username,
    Password,
}

impl From<OfferField> for OfferFieldFfi {
    fn from(field: OfferField) -> Self {
        match field {
            OfferField::Address => Self::Address,
            OfferField::Username => Self::Username,
            OfferField::Password => Self::Password,
        }
    }
}

impl From<OfferFieldFfi> for OfferField {
    fn from(field: OfferFieldFfi) -> Self {
        match field {
            OfferFieldFfi::Address => Self::Address,
            OfferFieldFfi::Username => Self::Username,
            OfferFieldFfi::Password => Self::Password,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OfferActionFfi {
    Manage,
    AddMailAccount,
}

impl From<RowAction> for OfferActionFfi {
    fn from(action: RowAction) -> Self {
        match action {
            RowAction::Manage => Self::Manage,
            RowAction::AddMailAccount => Self::AddMailAccount,
        }
    }
}

impl From<OfferActionFfi> for RowAction {
    fn from(action: OfferActionFfi) -> Self {
        match action {
            OfferActionFfi::Manage => Self::Manage,
            OfferActionFfi::AddMailAccount => Self::AddMailAccount,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfferRowFfi {
    pub account: Option<i64>,
    pub badge: String,
    pub title: String,
    pub detail: String,
    pub said: String,
    pub action: Option<OfferActionFfi>,
    pub action_label: Option<String>,
}

impl From<OfferRow> for OfferRowFfi {
    fn from(row: OfferRow) -> Self {
        OfferRowFfi {
            account: row.account.map(AccountId::get),
            badge: row.badge,
            title: row.title,
            detail: row.detail,
            said: row.said,
            action: row.action.map(Into::into),
            action_label: row.action.map(|action| action.label().to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfferFieldViewFfi {
    pub field: OfferFieldFfi,
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub help: Option<String>,
}

impl From<FieldView> for OfferFieldViewFfi {
    fn from(view: FieldView) -> Self {
        OfferFieldViewFfi {
            field: view.field.into(),
            label: view.label,
            value: view.value,
            placeholder: view.placeholder,
            help: view.help,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AddCalendarAccountFfi {
    pub title: String,
    pub lede: String,
    pub rows: Vec<OfferRowFfi>,
    pub selected: u32,
    pub fields: Vec<OfferFieldViewFfi>,
    pub syncs: Option<String>,
    pub error: Option<String>,
    pub connect: Option<String>,
    pub connect_key: Option<String>,
    pub cancel_key: Option<String>,
    pub busy: bool,
    pub footer: String,
}

impl From<AddAccountView> for AddCalendarAccountFfi {
    fn from(view: AddAccountView) -> Self {
        AddCalendarAccountFfi {
            title: view.title,
            lede: view.lede,
            rows: view.rows.into_iter().map(Into::into).collect(),
            selected: u32::try_from(view.selected).unwrap_or(u32::MAX),
            fields: view.fields.into_iter().map(Into::into).collect(),
            syncs: view.syncs,
            error: view.error,
            connect: view.connect,
            connect_key: view.connect_key,
            cancel_key: view.cancel_key,
            busy: view.busy,
            footer: view.footer,
        }
    }
}

#[uniffi::export]
impl Session {
    pub fn focus_calendar_accounts_opened(&self, account: Option<i64>) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarAccountsOpened(
                account.map(AccountId::new),
            ));
    }

    pub fn focus_calendar_account_picked(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarAccountPicked(index as usize));
    }

    pub fn focus_calendar_account_typed(&self, field: OfferFieldFfi, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarAccountTyped {
                field: field.into(),
                text,
            });
    }

    pub fn focus_calendar_account_connect(&self) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarAccountConnect);
    }

    pub fn focus_calendar_account_action(&self, action: OfferActionFfi) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarAccountAction(action.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postio_model::calendar::{CalendarOffer, OfferKind};

    #[test]
    fn add_account_crosses_with_its_rows_fields_and_which_is_picked() {
        let offers = [CalendarOffer {
            account: AccountId::new(2),
            address: "ada@example.org".to_owned(),
            username: "ada@example.org".to_owned(),
            provider: None,
            kind: OfferKind::Discovered,
            password_help: None,
            mail_password_serves: true,
            on: false,
        }];
        let view = postio_ui::calendar::accounts::add_account(
            &offers,
            0,
            &postio_ui::calendar::accounts::Typed::default(),
            None,
            false,
            &postio_core::Keymap::resolve_on(
                &postio_config::KeyBindings::default(),
                postio_config::paths::Platform::Apple,
            ),
        );
        let crossed = AddCalendarAccountFfi::from(view);
        assert_eq!(crossed.selected, 0);
        assert!(
            crossed.rows.iter().any(|row| row.account == Some(2)),
            "{:?}",
            crossed.rows
        );
        assert!(
            crossed
                .rows
                .iter()
                .any(|row| row.action == Some(OfferActionFfi::AddMailAccount)),
            "Add a mail account is a row"
        );
    }
}

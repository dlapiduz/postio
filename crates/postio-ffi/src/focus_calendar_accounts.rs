use postio_model::ids::AccountId;
use postio_ui::calendar::accounts::{AddAccountView, FieldView, OfferField, OfferRow, RowAction};

use crate::Session;

ffi_enum! {
    pub enum OfferFieldFfi <-> OfferField {
        Address,
        Username,
        Password,
    }
}

ffi_enum! {
    pub enum OfferActionFfi <-> RowAction {
        Manage,
        AddMailAccount,
    }
}

ffi_record! {
    pub struct OfferRowFfi from (row: OfferRow) {
        pub account: Option<i64> => opt_id,
        pub badge: String,
        pub title: String,
        pub detail: String,
        pub said: String,
        pub action: Option<OfferActionFfi> => opt,
        pub action_label: Option<String> = row.action.map(|action| action.label().to_owned()),
    }
}

ffi_record! {
    pub struct OfferFieldViewFfi from FieldView {
        pub field: OfferFieldFfi => into,
        pub label: String,
        pub value: String,
        pub placeholder: String,
        pub help: Option<String>,
    }
}

ffi_record! {
    pub struct AddCalendarAccountFfi from (view: AddAccountView) {
        pub title: String,
        pub lede: String,
        pub rows: Vec<OfferRowFfi> => vec,
        pub selected: u32 = u32::try_from(view.selected).unwrap_or(u32::MAX),
        pub fields: Vec<OfferFieldViewFfi> => vec,
        pub syncs: Option<String>,
        pub error: Option<String>,
        pub connect: Option<String>,
        pub connect_key: Option<String>,
        pub cancel_key: Option<String>,
        pub busy: bool,
        pub footer: String,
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

    /// The sheet was left without connecting: a click outside it, or its Cancel.
    pub fn focus_calendar_accounts_closed(&self) {
        self.focus_driver()
            .input(postio_focus::Input::CalendarAccountsClosed);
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

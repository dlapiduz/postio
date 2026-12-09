//! Syncing with Contacts, as a dry run only: the Mac hands over a snapshot of its side, Rust
//! decides and says it.
//! Nothing writes to an address book, and the Mac asks for access only when the person turns sync
//! on.

use postio_contact_sync::{ExternalRecord, Fields, Scope};
use postio_ui::contacts_sync::{ScopeChoice, SyncSheetView};

use crate::Session;
use crate::focus_contact_edit::EditButtonFfi;

ffi_enum! {
    pub enum SyncScopeFfi <-> ScopeChoice {
        People,
        PeopleAndCompanies,
        Everything,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ExternalRecordFfi {
    /// The other side's identifier.
    pub id: String,
    pub given: String,
    pub family: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub organization: String,
    pub title: String,
}

impl From<ExternalRecordFfi> for ExternalRecord {
    fn from(record: ExternalRecordFfi) -> Self {
        let label = format!("{} {}", record.given.trim(), record.family.trim())
            .trim()
            .to_owned();
        ExternalRecord {
            id: record.id,
            label: if !label.is_empty() {
                label
            } else if !record.organization.trim().is_empty() {
                record.organization.trim().to_owned()
            } else {
                record.emails.first().cloned().unwrap_or_default()
            },
            fields: Fields {
                given: record.given,
                family: record.family,
                emails: record
                    .emails
                    .into_iter()
                    .map(|e| e.to_lowercase())
                    .collect(),
                phones: record.phones,
                organization: record.organization,
                title: record.title,
            },
        }
    }
}

ffi_record! {
    pub struct SyncScopeOptionFfi from postio_ui::contacts_sync::ScopeOption {
        pub label: String,
        pub scope: SyncScopeFfi => into,
        pub on: bool,
    }
}

ffi_record! {
    pub struct SyncAccountFfi from postio_ui::contacts_sync::AccountRow {
        pub title: String,
        pub mode: String,
        pub note: String,
    }
}

ffi_record! {
    pub struct SyncPlanFfi from postio_ui::contacts_sync::PlanView {
        pub summary: String,
        pub lines: Vec<String>,
        /// "Read only until writes are reviewed. ..."
        pub foot: String,
        /// The button that brings Contacts-only people into Postio, when the plan
        /// has any to bring.
        pub bring_in: Option<BringInFfi> => opt,
    }
}

ffi_record! {
    /// "Bring 12 into Postio", bound to the plan it was drawn under.
    pub struct BringInFfi from postio_ui::contacts_sync::BringIn {
        pub label: String,
        /// The plan's fingerprint, handed back with the click.
        pub fingerprint: u64,
    }
}

impl From<BringInFfi> for postio_ui::contacts_sync::BringIn {
    fn from(bring: BringInFfi) -> Self {
        Self {
            label: bring.label,
            fingerprint: bring.fingerprint,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BringInResultFfi {
    /// What was done, in words: counts only.
    pub note: Option<String>,
    pub error: Option<String>,
}

ffi_record! {
    pub struct SyncSheetFfi from SyncSheetView {
        pub title: String,
        pub lines: Vec<String>,
        pub account: Option<SyncAccountFfi> => opt,
        pub scopes: Vec<SyncScopeOptionFfi> => vec,
        pub scope_note: Option<String>,
        pub plan: Option<SyncPlanFfi> => opt,
        pub primary: EditButtonFfi => into,
        pub secondary: Option<EditButtonFfi> => opt,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncResultFfi {
    pub sheet: Option<SyncSheetFfi>,
    pub error: Option<String>,
}

#[uniffi::export]
impl Session {
    pub fn contacts_sync_intro(&self, scope: SyncScopeFfi) -> SyncSheetFfi {
        postio_ui::contacts_sync::intro(scope.into(), &self.keymap()).into()
    }

    pub fn contacts_sync_denied(&self) -> SyncSheetFfi {
        postio_ui::contacts_sync::denied(&self.keymap()).into()
    }

    /// What a sync would do, from a snapshot of the Mac's side the person allowed it to read. A dry
    /// run: nothing is written, and nothing reaches a log.
    pub fn contacts_sync_plan(
        &self,
        records: Vec<ExternalRecordFfi>,
        scope: SyncScopeFfi,
        mode: crate::focus_contacts_settings::SyncModeFfi,
    ) -> SyncResultFfi {
        let Some(client) = self.client() else {
            return SyncResultFfi {
                sheet: None,
                error: Some("Postio is still starting".to_owned()),
            };
        };
        let records: Vec<ExternalRecord> = records.into_iter().map(Into::into).collect();
        let scope: ScopeChoice = scope.into();
        match crate::session::blocking(client.contacts_sync_plan(
            records,
            Scope::from(scope),
            mode.into(),
        )) {
            Ok(plan) => SyncResultFfi {
                sheet: Some(postio_ui::contacts_sync::plan_sheet(&plan, &self.keymap()).into()),
                error: None,
            },
            Err(error) => SyncResultFfi {
                sheet: None,
                error: Some(error.to_string()),
            },
        }
    }

    /// Applies the Postio side of the plan shown, under its `fingerprint`: saved contacts for the
    /// records only Contacts has, and the fields Contacts changed. Writes Postio's database and
    /// nothing else.
    pub fn contacts_sync_bring_in(
        &self,
        records: Vec<ExternalRecordFfi>,
        scope: SyncScopeFfi,
        mode: crate::focus_contacts_settings::SyncModeFfi,
        fingerprint: u64,
    ) -> BringInResultFfi {
        let Some(client) = self.client() else {
            return BringInResultFfi {
                note: None,
                error: Some("Postio is still starting".to_owned()),
            };
        };
        let records: Vec<ExternalRecord> = records.into_iter().map(Into::into).collect();
        let scope: ScopeChoice = scope.into();
        match crate::session::blocking(client.contacts_sync_bring_in(
            records,
            Scope::from(scope),
            mode.into(),
            fingerprint,
        )) {
            Ok(done) => {
                let ids = |ids: &[i64]| -> Vec<postio_model::ContactId> {
                    ids.iter()
                        .copied()
                        .map(postio_model::ContactId::new)
                        .collect()
                };
                let made = ids(&done.made);
                let mut touched = made.clone();
                touched.extend(ids(&done.touched));
                // The cursor goes to the first new person.
                self.focus_driver()
                    .input(postio_focus::Input::ContactsImported { made, touched });
                BringInResultFfi {
                    note: Some(postio_ui::contacts_sync::brought_in_note(
                        done.people,
                        done.fields,
                        done.skipped,
                    )),
                    error: None,
                }
            }
            Err(error) => BringInResultFfi {
                note: None,
                error: Some(error.to_string()),
            },
        }
    }
}

use postio_ui::source::{self, RawSegment, SourceView, Tab};

use crate::session::{Session, SessionError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SourceTabFfi {
    Verification,
    Headers,
    Raw,
}

impl From<Tab> for SourceTabFfi {
    fn from(tab: Tab) -> Self {
        match tab {
            Tab::Verification => SourceTabFfi::Verification,
            Tab::Headers => SourceTabFfi::Headers,
            Tab::Raw => SourceTabFfi::Raw,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SourceOverFfi {
    List,
    Message,
}

impl From<postio_focus::Over> for SourceOverFfi {
    fn from(over: postio_focus::Over) -> Self {
        match over {
            postio_focus::Over::List => SourceOverFfi::List,
            postio_focus::Over::Message => SourceOverFfi::Message,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SourceVerbFfi {
    Tab { tab: SourceTabFfi },
    Copy,
    Save,
    Unfold,
    Find,
    Import,
}

impl SourceVerbFfi {
    pub(crate) fn of(verb: postio_focus::SourceVerb) -> Option<Self> {
        use postio_focus::SourceVerb as Verb;
        Some(match verb {
            Verb::Tab(tab) => SourceVerbFfi::Tab { tab: tab.into() },
            Verb::Copy => SourceVerbFfi::Copy,
            Verb::Save => SourceVerbFfi::Save,
            Verb::Unfold => SourceVerbFfi::Unfold,
            Verb::Find => SourceVerbFfi::Find,
            Verb::Import => SourceVerbFfi::Import,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceButtonFfi {
    pub command: String,
    pub title: String,
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceTabWordsFfi {
    pub tab: SourceTabFfi,
    pub button: SourceButtonFfi,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceLineFfi {
    pub text: String,
    pub mono: Option<String>,
    pub action: Option<SourceButtonFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceSectionFfi {
    pub title: String,
    pub intro: Option<String>,
    pub mono: Option<String>,
    pub quiet: bool,
    pub lines: Vec<SourceLineFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceHeaderRowFfi {
    pub boundary: Option<String>,
    pub name: String,
    pub value: String,
    pub as_written: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceHeadersFfi {
    pub note: Option<String>,
    pub hops_title: String,
    pub hops: Vec<String>,
    pub rows: Vec<SourceHeaderRowFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceSegmentFfi {
    pub text: String,
    pub fold: Option<SourceFoldFfi>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SourceFoldFfi {
    pub start: u64,
    pub end: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceRawFfi {
    pub state_line: Option<String>,
    pub segments: Vec<SourceSegmentFfi>,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceViewFfi {
    pub message: i64,
    pub title: String,
    pub save_name: String,
    pub tabs: Vec<SourceTabWordsFfi>,
    pub close: SourceButtonFfi,
    pub copy: SourceButtonFfi,
    pub save: SourceButtonFfi,
    pub find_placeholder: String,
    pub import_key: SourceButtonFfi,
    pub import_title: String,
    pub verification: Vec<SourceSectionFfi>,
    pub headers: SourceHeadersFfi,
    pub raw: SourceRawFfi,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceImportedFfi {
    pub line: String,
    pub needs_file: bool,
}

fn button(
    keymap: &postio_core::Keymap,
    id: postio_core::CommandId,
    title: &str,
) -> SourceButtonFfi {
    SourceButtonFfi {
        command: id.to_string(),
        title: title.to_owned(),
        key: postio_ui::hints::key(keymap, id),
    }
}

pub(crate) fn words(message: i64, view: SourceView, keymap: &postio_core::Keymap) -> SourceViewFfi {
    use postio_core::CommandId;
    const TABS: [(Tab, CommandId); 3] = [
        (Tab::Verification, CommandId::SourceTabVerification),
        (Tab::Headers, CommandId::SourceTabHeaders),
        (Tab::Raw, CommandId::SourceTabRaw),
    ];
    let bytes = &view.raw.bytes;
    SourceViewFfi {
        message,
        save_name: source::eml_name(view.subject()),
        tabs: TABS
            .into_iter()
            .map(|(tab, id)| SourceTabWordsFfi {
                tab: tab.into(),
                button: button(keymap, id, tab.title()),
            })
            .collect(),
        close: button(keymap, CommandId::Back, source::CLOSE),
        copy: button(keymap, CommandId::CopySource, source::COPY_ALL),
        save: button(keymap, CommandId::SaveSource, source::SAVE_AS),
        find_placeholder: source::FIND_PLACEHOLDER.to_owned(),
        import_key: button(
            keymap,
            CommandId::ImportKey,
            postio_core::registry::get(CommandId::ImportKey).title,
        ),
        import_title: postio_core::registry::get(CommandId::ImportKey)
            .title
            .trim_end_matches('…')
            .to_owned(),
        verification: view
            .verification
            .sections
            .iter()
            .map(|section| SourceSectionFfi {
                title: section.title.clone(),
                intro: section.intro.clone(),
                mono: section.mono.clone(),
                quiet: section.quiet,
                lines: section
                    .lines
                    .iter()
                    .map(|line| SourceLineFfi {
                        text: line.text.clone(),
                        mono: line.mono.clone(),
                        action: line
                            .action
                            .as_ref()
                            .map(|(id, title)| button(keymap, *id, title)),
                    })
                    .collect(),
            })
            .collect(),
        headers: SourceHeadersFfi {
            note: view.headers.note.clone(),
            hops_title: source::HOPS_TITLE.to_owned(),
            hops: view.headers.hops.iter().map(source::hop_line).collect(),
            rows: view
                .headers
                .rows
                .iter()
                .map(|row| SourceHeaderRowFfi {
                    boundary: row.boundary_above.as_deref().map(source::boundary_line),
                    name: row.name.clone(),
                    value: row.value.clone(),
                    as_written: row.raw.as_deref().map(source::as_written_line),
                })
                .collect(),
        },
        raw: SourceRawFfi {
            state_line: view.raw.state_line.clone(),
            segments: view
                .raw
                .segments
                .iter()
                .map(|segment| match segment {
                    RawSegment::Text(text) => SourceSegmentFfi {
                        text: text.clone(),
                        fold: None,
                    },
                    RawSegment::Fold { label, range } => SourceSegmentFfi {
                        text: source::fold_line(label),
                        fold: Some(SourceFoldFfi {
                            start: range.start.min(bytes.len()) as u64,
                            end: range.end.min(bytes.len()) as u64,
                        }),
                    },
                })
                .collect(),
            bytes: bytes.clone(),
        },
        title: view.title,
    }
}

fn unavailable(message: impl ToString) -> SessionError {
    SessionError::StoreUnavailable {
        message: message.to_string(),
    }
}

#[uniffi::export]
impl Session {
    pub fn focus_source_view(&self, message: i64) -> Result<SourceViewFfi, SessionError> {
        let client = self
            .client()
            .ok_or_else(|| unavailable("The store is closed."))?;
        let view = crate::session::blocking(client.source_view(message.into(), false))
            .map_err(unavailable)?;
        Ok(words(message, view, &self.focus_driver().keymap()))
    }

    pub fn focus_source_save(&self, message: i64, path: String) -> Result<String, SessionError> {
        let client = self
            .client()
            .ok_or_else(|| unavailable("The store is closed."))?;
        let saved = crate::session::blocking(
            client.export_messages(vec![(message.into(), std::path::PathBuf::from(path))]),
        )
        .map_err(unavailable)?;
        let name = saved
            .first()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(postio_ui::reader::parts::saved(&name))
    }

    pub fn focus_source_import_attached(
        &self,
        message: i64,
    ) -> Result<SourceImportedFfi, SessionError> {
        use postio_client::protocol::ImportFrom;
        let client = self
            .client()
            .ok_or_else(|| unavailable("The store is closed."))?;
        let imported =
            crate::session::blocking(client.import_keys(ImportFrom::Message(message.into())))
                .map_err(unavailable)?;
        Ok(SourceImportedFfi {
            line: source::imported_line(&imported),
            needs_file: imported.keys == 0,
        })
    }

    pub fn focus_source_import_file(&self, path: String) -> Result<String, SessionError> {
        use postio_client::protocol::ImportFrom;
        let client = self
            .client()
            .ok_or_else(|| unavailable("The store is closed."))?;
        let imported = crate::session::blocking(
            client.import_keys(ImportFrom::File(std::path::PathBuf::from(path))),
        )
        .map_err(unavailable)?;
        Ok(source::imported_line(&imported))
    }
}

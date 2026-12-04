//! Saved searches in `[saved_searches]` and the four verbs a sidebar offers: save, rename, move,
//! remove (#1574).
//! The file is read fresh on every verb and only that table is spliced, so a stale read cannot
//! erase hand edits (#885).
//! A file that does not parse is refused, not defaulted: the default's empty table would be written
//! over the user's searches.

use std::path::Path;

use postio_config::{Config, ConfigError};

pub use postio_config::filters::Reorder;

/// Unpacked from `FilterConfig`, whose name is a map key, so frontends get a flat row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSearch {
    /// The stable identity a rename, reorder or delete acts on (#292); never shown.
    pub key: String,
    pub name: String,
    pub query: String,
    pub notify: bool,
}

/// One verb type so reading, patching and writing back is written once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb<'a> {
    /// `Verb::save` is the plain form a sidebar's Save makes. Blank does nothing: pinning an empty
    /// query pins "everything".
    Save {
        /// As it stands in the search field, not as last run.
        query: &'a str,
        name: Option<&'a str>,
        pin: bool,
        notify: bool,
        dates: Dates,
    },
    Rename {
        key: &'a str,
        /// The new label. Blank, or the key repeated, means "not renamed".
        name: &'a str,
    },
    Move {
        key: &'a str,
        direction: Reorder,
    },
    Delete {
        key: &'a str,
    },
}

/// Both are one query language, so only the string says which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dates {
    AsTyped,
    Rolling { today: jiff::civil::Date },
    Fixed { today: jiff::civil::Date },
}

impl<'a> Verb<'a> {
    pub fn save(query: &'a str) -> Self {
        Verb::Save {
            query,
            name: None,
            pin: true,
            notify: false,
            dates: Dates::AsTyped,
        }
    }
}

/// Always returned, even for a no-op (`changed: None`, the list as it stood), so the caller draws
/// the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub text: String,
    pub searches: Vec<SavedSearch>,
    /// `None` when nothing changed: blank query, unknown key, or a row already at the end.
    /// Callers keep the keyboard on the row that moved.
    pub changed: Option<String>,
}

/// Shared wording, so a destructive confirmation reads the same on every platform (ADR 0019).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prompt {
    pub title: &'static str,
    pub body: Option<&'static str>,
    pub confirm: &'static str,
    pub cancel: &'static str,
}

/// A config edit has no undo stack, so deleting is confirmed (#292).
pub const DELETE_PROMPT: Prompt = Prompt {
    title: "Delete this saved search?",
    body: Some("It can be saved again from the same query, but the query itself is gone."),
    confirm: "Delete",
    cancel: "Keep",
};

/// No body; cancel says "Cancel" since nothing is taken away.
pub const RENAME_PROMPT: Prompt = Prompt {
    title: "Rename this saved search?",
    body: None,
    confirm: "Rename",
    cancel: "Cancel",
};

/// In `ordered_filter_keys` order (explicit `order`, then by key), so frontends do not re-sort and
/// disagree (#292).
pub fn pinned(config: &Config) -> Vec<SavedSearch> {
    config
        .ordered_filter_keys()
        .into_iter()
        .filter_map(|key| {
            let filter = config.filters.get(&key)?;
            Some(SavedSearch {
                name: filter.name.clone().unwrap_or_else(|| key.clone()),
                query: filter.query.clone(),
                notify: filter.notify,
                key,
            })
        })
        .collect()
}

/// Best effort: a missing or unparseable file shows the built-in defaults. The errors that matter
/// come from `apply`.
pub fn load(path: &Path) -> Vec<SavedSearch> {
    Config::load_from_path(path)
        .map(|config| pinned(&config))
        .unwrap_or_default()
}

/// The whole rule with the I/O lifted out; `apply` adds the read and write.
pub fn edit(text: &str, verb: Verb<'_>) -> postio_config::Result<Edit> {
    let mut config = Config::from_toml_str(text)?;
    let before = config.filters.clone();

    // Each arm says whether it named something real; the comparison below decides whether anything
    // changed, so a byte-identical rewrite never happens.
    let named = match verb {
        Verb::Save {
            query,
            name,
            pin,
            notify,
            dates,
        } => {
            let query = match dates {
                Dates::AsTyped => query.trim().to_owned(),
                Dates::Rolling { today } | Dates::Fixed { today } => postio_search::edit::apply(
                    query,
                    postio_search::edit::Edit::Dates {
                        rolling: matches!(dates, Dates::Rolling { .. }),
                    },
                    today,
                ),
            };
            let name = name.map(str::trim).filter(|name| !name.is_empty());
            (!query.is_empty()).then(|| config.save_filter_as(&query, name, pin, notify))
        }
        Verb::Rename { key, name } => config.rename_filter(key, name).then(|| key.to_owned()),
        Verb::Move { key, direction } => config.move_filter(key, direction).then(|| key.to_owned()),
        Verb::Delete { key } => config.delete_filter(key).then(|| key.to_owned()),
    };

    let searches = pinned(&config);
    let Some(changed) = named.filter(|_| config.filters != before) else {
        return Ok(Edit {
            text: text.to_owned(),
            searches,
            changed: None,
        });
    };

    Ok(Edit {
        text: postio_config::filters::patch_filters(text, &config.filters)?,
        searches,
        changed: Some(changed),
    })
}

/// A missing file is empty: the first saved search creates `config.toml`.
pub fn apply(path: &Path, verb: Verb<'_>) -> postio_config::Result<Edit> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => String::new(),
        // A file that exists but cannot be read is not an empty one: writing would clobber it.
        Err(source) => {
            return Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    let edit = edit(&text, verb)?;
    if edit.changed.is_some() {
        // Atomic: the watcher sees a rename like any editor save, and a failed in-place write would
        // truncate a hand-edited file.
        postio_config::save::write_atomically(path, &edit.text).map_err(|source| {
            ConfigError::Write {
                path: path.to_path_buf(),
                source,
            }
        })?;
    }
    Ok(edit)
}

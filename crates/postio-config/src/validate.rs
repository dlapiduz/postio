use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::time::{Duration, Instant};

use postio_model::MailboxRole;
use toml::{Table, Value};

use crate::source::SourceMap;
use crate::{Config, keys, secrets};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Syntax,
    Schema,
    Semantic,
    Io,
}

impl ErrorKind {
    pub fn is_blocking(self) -> bool {
        !matches!(self, ErrorKind::Semantic)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub kind: ErrorKind,
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Validation {
    errors: Vec<ValidationError>,
    elapsed: Duration,
}

impl Validation {
    pub fn errors(&self) -> &[ValidationError] {
        &self.errors
    }

    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn first_error(&self) -> Option<&ValidationError> {
        self.errors.first()
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    pub fn status(&self) -> String {
        match self.first_error() {
            None => "valid".to_string(),
            Some(err) => err.to_string(),
        }
    }

    pub fn status_line(&self) -> String {
        format!("{} · parsed in {}", self.status(), self.timing())
    }

    pub fn timing(&self) -> String {
        let millis = self.elapsed.as_millis();
        if millis == 0 {
            "<1 ms".to_string()
        } else {
            format!("{millis} ms")
        }
    }
}

/// `config` is `None` when the file could not be loaded at all; the caller keeps its previous
/// configuration.
#[derive(Debug, Clone)]
pub struct Checked {
    pub config: Option<Config>,
    pub validation: Validation,
}

pub fn check_str(text: &str) -> Checked {
    let started = Instant::now();
    let mut errors = Vec::new();
    let config = check_text(text, &mut errors);
    finish(config, errors, started)
}

/// A missing file yields valid defaults.
pub fn check_path(path: &Path) -> Checked {
    let started = Instant::now();
    match std::fs::read_to_string(path) {
        Ok(text) => check_str(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            finish(Some(Config::default()), Vec::new(), started)
        }
        Err(err) => finish(
            None,
            vec![ValidationError {
                kind: ErrorKind::Io,
                path: String::new(),
                line: 1,
                column: 1,
                message: format!("cannot read {}: {err}", path.display()),
            }],
            started,
        ),
    }
}

fn finish(config: Option<Config>, mut errors: Vec<ValidationError>, started: Instant) -> Checked {
    errors.sort_by_key(|err| (!err.kind.is_blocking(), err.line, err.column));
    Checked {
        config: if errors.iter().any(|e| e.kind.is_blocking()) {
            None
        } else {
            config
        },
        validation: Validation {
            errors,
            elapsed: started.elapsed(),
        },
    }
}

/// Returns the configuration if it loaded, even when semantic errors were found.
fn check_text(text: &str, errors: &mut Vec<ValidationError>) -> Option<Config> {
    let map = match SourceMap::parse(text) {
        Ok(map) => map,
        Err(err) => {
            errors.push(syntax_error(text, &err));
            return None;
        }
    };

    check_secrets(&map, errors);
    check_retired_accounts(&map, errors);

    let config = match Config::parse_raw(text) {
        Ok(config) => Some(config),
        Err(err) => {
            errors.push(schema_error(&map, &err));
            recover(text, &map, errors)
        }
    };

    if let Some(config) = &config {
        check_keys(config, &map, errors);
        check_sync(config, &map, errors);
        check_filters(config, &map, errors);
        check_mailboxes(config, &map, errors);
        check_never(config, &map, errors);
        check_stop_markers(config, &map, errors);
        check_digests(config, &map, errors);
        check_model(config, &map, errors);
        check_vault(config, &map, errors);
    }
    config
}

/// Re-parse with the offending keys removed, so one bad value does not hide every other problem in
/// the file.
fn recover(text: &str, map: &SourceMap, errors: &mut Vec<ValidationError>) -> Option<Config> {
    let mut table: Table = toml::from_str(text).ok()?;
    secrets::strip_secrets(&mut table);
    for _ in 0..16 {
        match Config::from_table(table.clone()) {
            Ok(config) => return Some(config),
            Err(err) => {
                let path = key_path(&err)?;
                if !remove_path(&mut table, &path) {
                    return None;
                }
                errors.push(schema_error(map, &err));
            }
        }
    }
    None
}

fn syntax_error(text: &str, err: &toml::de::Error) -> ValidationError {
    let lines = crate::source::LineIndex::new(text);
    let (line, column) = err.span().map_or((1, 1), |span| lines.at(text, span.start));
    ValidationError {
        kind: ErrorKind::Syntax,
        path: String::new(),
        line,
        column,
        message: one_line(err.message()),
    }
}

fn schema_error(map: &SourceMap, err: &toml::de::Error) -> ValidationError {
    let path = key_path(err).unwrap_or_default();
    let (line, column) = match err.span() {
        Some(span) => map.at(span.start),
        None if !path.is_empty() => map.locate_value(&path),
        None => (1, 1),
    };
    ValidationError {
        kind: ErrorKind::Schema,
        path,
        line,
        column,
        message: one_line(err.message()),
    }
}

/// `toml` renders it as a trailing ``in `a.b.c` `` line when the error carries no source snippet.
fn key_path(err: &toml::de::Error) -> Option<String> {
    err.to_string()
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("in `")?.strip_suffix('`'))
        .map(str::to_string)
}

fn remove_path(table: &mut Table, path: &str) -> bool {
    let mut segments: Vec<&str> = path.split('.').collect();
    let Some(last) = segments.pop() else {
        return false;
    };
    let mut current = table;
    for segment in segments {
        match current.get_mut(segment) {
            Some(Value::Table(nested)) => current = nested,
            _ => return false,
        }
    }
    current.remove(last).is_some()
}

fn one_line(message: &str) -> String {
    secrets::redact_secret_lines(message)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

fn push(
    errors: &mut Vec<ValidationError>,
    map: &SourceMap,
    path: String,
    at_value: bool,
    message: String,
) {
    let (line, column) = if at_value {
        map.locate_value(&path)
    } else {
        map.locate_key(&path)
    };
    errors.push(ValidationError {
        kind: ErrorKind::Semantic,
        path,
        line,
        column,
        message,
    });
}

/// `[accounts.<id>]` parses and is read by nothing (#470): a schema that round-trips and does
/// nothing looks editable. `Semantic`, so the file still loads, and the section is preserved on
/// round-trip.
fn check_retired_accounts(map: &SourceMap, errors: &mut Vec<ValidationError>) {
    let mut seen: Vec<&str> = Vec::new();
    for path in map.paths() {
        let Some(rest) = path.strip_prefix("accounts.") else {
            continue;
        };
        let id = rest.split('.').next().unwrap_or(rest);
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let table = format!("accounts.{id}");
        let (line, column) = map.locate_key(&table);
        errors.push(ValidationError {
            kind: ErrorKind::Semantic,
            path: table.clone(),
            line,
            column,
            message: format!("`[{table}]` is ignored — accounts are managed in the list above"),
        });
    }
}

/// A secret in the file is a problem to fix, never a value to echo back.
fn check_secrets(map: &SourceMap, errors: &mut Vec<ValidationError>) {
    for path in map.paths() {
        let leaf = path.rsplit('.').next().unwrap_or(path);
        if !secrets::is_secret_key(leaf) {
            continue;
        }
        let (line, column) = map.locate_key(path);
        errors.push(ValidationError {
            kind: ErrorKind::Semantic,
            path: path.to_string(),
            line,
            column,
            message: format!(
                "`{leaf}` cannot be stored in config.toml; move it into the Secret Service keyring and reference it with `keyring_entry`"
            ),
        });
    }
}

fn check_keys(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    for (command, binding) in config
        .keys
        .entries()
        .flat_map(|(command, bindings)| bindings.iter().map(move |binding| (command, binding)))
    {
        if let Some(problem) = keys::binding_problem(binding) {
            push(
                errors,
                map,
                format!("keys.{command}"),
                false,
                format!("the binding for `{command}` is not usable: {problem}"),
            );
        }
    }

    // Two `[keys]` entries on one key: no principled winner. An override landing on a registry
    // default is not an error here: `Keymap::resolve_on` gives the key to the override and reports
    // the loser; an error here would reject the whole file.
    let mut by_binding: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (command, bindings) in config.keys.entries() {
        for binding in bindings {
            let holders = by_binding.entry(binding.trim()).or_default();
            if !holders.contains(&command) {
                holders.push(command);
            }
        }
    }
    for (binding, commands) in by_binding {
        if commands.len() < 2 {
            continue;
        }
        let path = commands
            .iter()
            .map(|command| format!("keys.{command}"))
            .filter(|path| map.key_offset(path).is_some())
            .max_by_key(|path| map.key_offset(path).unwrap_or(0))
            .unwrap_or_else(|| format!("keys.{}", commands[0]));
        push(
            errors,
            map,
            path,
            false,
            format!(
                "`{binding}` is bound to {} {}",
                if commands.len() == 2 {
                    "both"
                } else {
                    "all of"
                },
                and_list(&commands)
            ),
        );
    }
}

fn check_sync(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    if config.sync.poll_interval_secs == 0 {
        push(
            errors,
            map,
            "sync.poll_interval_secs".to_string(),
            true,
            "`poll_interval_secs` cannot be 0; give it a number of seconds".to_string(),
        );
    }
    if config.sync.max_connections == 0 {
        push(
            errors,
            map,
            "sync.max_connections".to_string(),
            true,
            "`max_connections` cannot be 0; Postio needs at least one connection".to_string(),
        );
    }
    if config.sync.initial_sync_messages == 0 {
        push(
            errors,
            map,
            "sync.initial_sync_messages".to_string(),
            true,
            "`initial_sync_messages` cannot be 0; the first sync would fetch nothing".to_string(),
        );
    }
}

fn check_mailboxes(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    for (key, path) in &config.mailboxes {
        let Some(role) = MailboxRole::from_name(key) else {
            push(
                errors,
                map,
                format!("mailboxes.{key}"),
                false,
                format!(
                    "`{key}` is not a mailbox role. Expected one of {}.",
                    and_list(&["archive", "sent", "drafts", "trash", "junk", "flagged"])
                ),
            );
            continue;
        };
        if !crate::overridable(role) {
            push(
                errors,
                map,
                format!("mailboxes.{key}"),
                false,
                format!(
                    "`{key}` cannot be pointed at another folder. IMAP names \
                     the inbox itself, and an ordinary folder is what a folder \
                     is without a role."
                ),
            );
            continue;
        }
        if path.trim().is_empty() {
            push(
                errors,
                map,
                format!("mailboxes.{key}"),
                false,
                format!("`{key}` names no folder"),
            );
        }
    }
}

fn check_filters(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    for (name, filter) in &config.filters {
        if filter.query.trim().is_empty() {
            push(
                errors,
                map,
                format!("saved_searches.{name}.query"),
                false,
                format!("filter `{name}` has an empty query"),
            );
        }
    }
}

/// By place, never by what it says: it is somebody's address, or meant to be.
fn check_never(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    for (place, entry) in config.focus.filter.never.iter().enumerate() {
        if crate::focus::never_entry(entry).is_none() {
            push(
                errors,
                map,
                format!("focus.filter.never[{place}]"),
                true,
                format!(
                    "entry {} of `[focus.filter] never` is neither an address nor a whole \
                     domain such as `@example.org`, so it pins nobody",
                    place + 1
                ),
            );
        }
    }
}

/// By place, never by what it says.
fn check_stop_markers(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    for (place, stop) in config.focus.filter.stop_markers.iter().enumerate() {
        if !stop.is_well_formed() {
            push(
                errors,
                map,
                format!("focus.filter.stop_markers[{place}]"),
                true,
                format!(
                    "entry {} of `[focus.filter] stop_markers` needs a sender's address and a \
                     kind, `question` or `todo`, so it stops nothing",
                    place + 1
                ),
            );
        }
    }
}

/// Semantic: a rule that fails is not applied, and the others still are (ADR 0008 Q6). Whether a
/// query reads in full is `postio_ui::digest`'s, since this crate keeps queries as text.
fn check_digests(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    let mut named: Vec<&str> = Vec::new();
    for (index, rule) in config.focus.digests.iter().enumerate() {
        let at = format!("focus.digests[{index}]");
        let name = rule.name.trim();
        let called = if name.is_empty() {
            format!("digest rule {}", index + 1)
        } else {
            format!("digest rule `{name}`")
        };
        if name.is_empty() {
            push(
                errors,
                map,
                at.clone(),
                false,
                format!("{called} has no `name`"),
            );
        } else if named.contains(&name) {
            push(
                errors,
                map,
                format!("{at}.name"),
                true,
                format!("two digest rules are called `{name}`; only the first applies"),
            );
        } else {
            named.push(name);
        }
        if rule.queries.is_empty() {
            push(
                errors,
                map,
                at.clone(),
                false,
                format!("{called} matches nothing; give it a query under `match`"),
            );
        }
        for (place, query) in rule.queries.iter().enumerate() {
            if query.trim().is_empty() {
                push(
                    errors,
                    map,
                    format!("{at}.match[{place}]"),
                    true,
                    format!("query {} of {called} is empty", place + 1),
                );
            }
        }
        if let Err(problem) = rule.due() {
            let key = match problem {
                crate::DueError::UnknownCadence(_) => "cadence",
                crate::DueError::NotATime => "at",
                _ => "day",
            };
            push(
                errors,
                map,
                format!("{at}.{key}"),
                true,
                format!("{called}: {problem}"),
            );
        }
    }
}

/// Semantic: the section is used by no feature, and the rest of the file applies.
fn check_model(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    let Some(model) = &config.focus.model else {
        return;
    };
    let (path, at_value, message) = match model.usable() {
        Ok(_) => return,
        Err(crate::ModelProblem::NoEndpoint) => (
            "focus.model".to_owned(),
            false,
            "`[focus.model]` names no `endpoint`, so no model is used; give the address the \
             runtime listens on, such as `http://127.0.0.1:11434/v1`, or `system` for the \
             model the operating system provides"
                .to_owned(),
        ),
        Err(crate::ModelProblem::NoModel) => (
            "focus.model".to_owned(),
            false,
            "`[focus.model]` names no `model`, so no model is used; give the name the \
             runtime serves it by"
                .to_owned(),
        ),
        Err(crate::ModelProblem::Refused(refused)) => (
            "focus.model.endpoint".to_owned(),
            true,
            format!("`[focus.model]`: {refused}, so no model is used"),
        ),
    };
    push(errors, map, path, at_value, message);
}

/// Semantic: nothing is captured until it reads. By key, never by the path, which is the person's.
fn check_vault(config: &Config, map: &SourceMap, errors: &mut Vec<ValidationError>) {
    let Some(vault) = &config.focus.vault else {
        return;
    };
    if vault.path.trim().is_empty() {
        push(
            errors,
            map,
            "focus.vault".to_owned(),
            false,
            "`[focus.vault]` names no `path`, so nothing is captured; give the vault's folder"
                .to_owned(),
        );
    } else if vault.root().is_none() {
        push(
            errors,
            map,
            "focus.vault.path".to_owned(),
            true,
            "`[focus.vault] path` must be a folder on this computer, written from `/` or `~/`"
                .to_owned(),
        );
    }
    for (key, value) in [
        ("tasks_note", vault.tasks_note.as_deref()),
        ("projects", vault.projects.as_deref()),
    ] {
        if let Some(value) = value
            && !crate::focus::stays_inside(std::path::Path::new(value.trim()))
        {
            push(
                errors,
                map,
                format!("focus.vault.{key}"),
                true,
                format!("`[focus.vault] {key}` must be inside the vault, written relative to it"),
            );
        }
    }
}

fn and_list(items: &[&str]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("`{item}`")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, head)) => format!("{} and {last}", head.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_read_like_prose() {
        assert_eq!(and_list(&["a"]), "`a`");
        assert_eq!(and_list(&["a", "b"]), "`a` and `b`");
        assert_eq!(and_list(&["a", "b", "c"]), "`a`, `b` and `c`");
    }

    #[test]
    fn a_typed_error_names_the_key_it_happened_under() {
        let err = Config::parse_raw("[ui]\ndensity = \"enormous\"\n").unwrap_err();
        assert_eq!(key_path(&err).as_deref(), Some("ui.density"));
    }

    #[test]
    fn removing_a_dotted_path_reaches_into_tables() {
        let mut table: Table = toml::from_str("[ui]\ndensity = \"x\"\n").unwrap();
        assert!(remove_path(&mut table, "ui.density"));
        assert!(!remove_path(&mut table, "ui.density"));
        assert!(!remove_path(&mut table, "nope.nothing"));
    }

    #[test]
    fn messages_are_collapsed_to_one_redacted_line() {
        let out = one_line("first line\n\npassword = \"hunter2\"");
        assert!(!out.contains('\n'), "{out}");
        assert!(!out.contains("hunter2"), "{out}");
    }
}

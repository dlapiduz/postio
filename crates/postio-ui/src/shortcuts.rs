//! Settings' Shortcuts page: its rows, recording, and the rules for what a change writes to
//! `[keys]`. Frontends draw and forward keys; every decision here is tested once (ADR 0049).

use std::collections::BTreeMap;

use postio_config::KeyBindings;
use postio_config::keys::{binding_problem, expand_mod};
use postio_config::paths::Platform;
use postio_core::config::Keymap;
use postio_core::registry::{self, CommandSpec};
use postio_core::{CommandId, Context, Frontend};

use crate::keymap::{Binding, Chord, Key, Modifiers};
use crate::keymap_sheet::{self, Group};

pub const TITLE: &str = "Shortcuts";
pub const SEARCH_PLACEHOLDER: &str = "Search commands or keys";
pub const NO_MATCHES: &str = "No command or key matches";
pub const RECORDING: &str = "Press a key…";
pub const RECORD_HINT: &str = "Press a shortcut. Esc cancels.";
pub const NO_KEY: &str = "No key";
pub const MOVE: &str = "Move";
pub const CANCEL: &str = "Cancel";
pub const RESET: &str = "Reset";
pub const RESET_ALL: &str = "Reset all";
pub const OTHER_GROUP: &str = "Everything else";

pub fn second_key_hint(first: &str) -> String {
    format!("{first} then… Press a second key for a sequence, or Return to keep {first}.")
}

pub fn rebind_label(title: &str, keys: &[String]) -> String {
    match keys.first() {
        Some(key) => format!("Change the shortcut for {title}, now {key}"),
        None => format!("Set a shortcut for {title}, now none"),
    }
}

pub fn reset_label(title: &str) -> String {
    format!("Reset {title} to its default")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub command: CommandId,
    pub title: &'static str,
    /// In force, first the one menus show; empty when the command has no key.
    pub keys: Vec<String>,
    /// True when `[keys]` holds an entry for it, so a reset would do something.
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// Grouped as the cheat sheet groups them, then every other command; an empty group is left out.
/// `query` matches a title's words or a whole key, case-insensitively.
pub fn page(
    bindings: &KeyBindings,
    frontend: Frontend,
    platform: Platform,
    query: &str,
) -> Vec<Section> {
    let keymap = Keymap::resolve_on(bindings, platform);
    let query = query.trim().to_lowercase();
    let mut placed: Vec<(Option<Group>, Row)> = registry::all()
        .filter(|spec| spec.requires.offered_by(frontend))
        .filter(|spec| registry::offered_on(spec.id.into(), platform))
        .map(|spec| {
            let row = Row {
                command: spec.id,
                title: spec.title,
                keys: keymap.bindings(spec.id).to_vec(),
                changed: bindings.binding(spec.id.as_str()).is_some(),
            };
            (keymap_sheet::group(spec.id), row)
        })
        .filter(|(_, row)| matches(row, &query))
        .collect();
    let mut sections: Vec<Section> = Group::ALL
        .iter()
        .map(|group| Section {
            title: group.title(),
            rows: take(&mut placed, |of| *of == Some(*group)),
        })
        .collect();
    sections.push(Section {
        title: OTHER_GROUP,
        rows: take(&mut placed, |_| true),
    });
    sections.retain(|section| !section.rows.is_empty());
    sections
}

fn take(
    placed: &mut Vec<(Option<Group>, Row)>,
    wanted: impl Fn(&Option<Group>) -> bool,
) -> Vec<Row> {
    let (taken, rest): (Vec<_>, Vec<_>) = placed.drain(..).partition(|(of, _)| wanted(of));
    *placed = rest;
    taken.into_iter().map(|(_, row)| row).collect()
}

fn matches(row: &Row, query: &str) -> bool {
    query.is_empty()
        || row.title.to_lowercase().contains(query)
        || row.keys.iter().any(|key| key.to_lowercase() == query)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recording {
    /// A bare key so far: the next press either makes a sequence or, with Return, keeps it.
    Second(String),
    Done(String),
    Cancelled,
}

/// Escape always cancels rather than becoming the binding, so "get me out" stays distinct.
#[derive(Debug, Clone, Default)]
pub struct Recorder {
    first: Option<Chord>,
}

impl Recorder {
    pub fn press(&mut self, chord: Chord) -> Recording {
        if chord.key == Key::Named("Escape") && chord.modifiers.is_empty() {
            self.first = None;
            return Recording::Cancelled;
        }
        match self.first.take() {
            Some(first) if chord.key == Key::Named("Return") && chord.modifiers.is_empty() => {
                Recording::Done(first.to_string())
            }
            Some(first) => Recording::Done(format!("{first} {chord}")),
            None if starts_a_sequence(&chord) => {
                let shown = chord.to_string();
                self.first = Some(chord);
                Recording::Second(shown)
            }
            None => Recording::Done(chord.to_string()),
        }
    }
}

/// Only a typed character: every sequence in the registry starts with one, and a modifier chord or
/// a named key is wanted on its own.
fn starts_a_sequence(chord: &Chord) -> bool {
    types_a_character(chord)
}

/// Not `Chord::survives_text_entry`: the composer's own commands sit on `shift+Return` and `Tab`,
/// which its editor answers; only a character is certain to be typed instead.
fn types_a_character(chord: &Chord) -> bool {
    matches!(chord.key, Key::Char(_)) && chord.modifiers.without(Modifiers::SHIFT).is_empty()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Free,
    /// Already this command's key.
    Unchanged,
    Invalid(String),
    /// Held by `holder` somewhere this command also answers; `question` asks to move it.
    Taken {
        holder: CommandId,
        question: String,
    },
}

/// Text fields own these contexts' bare keys: a binding there would be typed, not run.
const TEXT_FIELD_CONTEXTS: &[Context] = &[Context::Composer, Context::Search, Context::Palette];

pub fn check(
    command: CommandId,
    binding: &str,
    bindings: &KeyBindings,
    platform: Platform,
) -> Verdict {
    let spec = registry::get(command);
    let Some(proposed) = canonical(binding, platform) else {
        let problem = binding_problem(&expand_mod(binding, platform))
            .unwrap_or_else(|| format!("{binding} is not a key"));
        return Verdict::Invalid(problem);
    };
    if spec
        .contexts
        .iter()
        .all(|context| TEXT_FIELD_CONTEXTS.contains(&context))
        && types_a_character(proposed.first())
    {
        return Verdict::Invalid(format!(
            "{binding} would be typed into the text, not run {}",
            spec.title
        ));
    }
    let keymap = Keymap::resolve_on(bindings, platform);
    if keymap
        .bindings(command)
        .iter()
        .filter_map(|held| canonical(held, platform))
        .any(|held| held == proposed)
    {
        return Verdict::Unchanged;
    }
    match holder(&keymap, spec, &proposed, platform) {
        Some(other) => Verdict::Taken {
            holder: other.id,
            question: format!(
                "{binding} is used by {}. Move it to {}?",
                other.title, spec.title
            ),
        },
        None => Verdict::Free,
    }
}

/// The `[keys]` table after giving `binding` to `command`, taking it from any holder (they are
/// left with no key), with every entry that only restates a default dropped.
pub fn assign(
    bindings: &KeyBindings,
    command: CommandId,
    binding: &str,
    platform: Platform,
) -> BTreeMap<String, String> {
    let mut overrides = bindings.overrides().clone();
    let Some(proposed) = canonical(binding, platform) else {
        return overrides;
    };
    let spec = registry::get(command);
    let keymap = Keymap::resolve_on(bindings, platform);
    // Only a primary key is taken by hand; an alternate yields to an explicit entry on its own.
    let primary_holders: Vec<CommandId> = registry::all()
        .filter(|other| other.id != command && other.contexts.intersects(spec.contexts))
        .filter(|other| {
            keymap
                .binding(other.id)
                .and_then(|held| canonical(held, platform))
                .is_some_and(|held| collides(&held, &proposed))
        })
        .map(|other| other.id)
        .collect();
    for holder in primary_holders {
        overrides.insert(holder.as_str().to_owned(), String::new());
    }
    overrides.insert(command.as_str().to_owned(), written(&proposed, platform));
    drop_defaults(&mut overrides, platform);
    overrides
}

/// Also gives back the key of any command left keyless when this one took it, and takes this
/// command's default back from whoever was given it, so no key ends up held twice.
pub fn reset(bindings: &KeyBindings, command: CommandId) -> BTreeMap<String, String> {
    let mut overrides = bindings.overrides().clone();
    let spec = registry::get(command);
    let mine = overrides.remove(command.as_str());
    let platforms = [Platform::Freedesktop, Platform::Apple];
    let overlapping =
        |other: &CommandSpec| other.id != command && other.contexts.intersects(spec.contexts);
    let collides_on_any = |left: &str, right: &str| {
        platforms.iter().any(|platform| {
            canonical(left, *platform)
                .zip(canonical(right, *platform))
                .is_some_and(|(left, right)| collides(&left, &right))
        })
    };
    for other in registry::all().filter(|other| overlapping(other)) {
        let entry = overrides.get(other.id.as_str()).cloned();
        let casualty = entry.as_deref() == Some("")
            && mine
                .as_deref()
                .is_some_and(|mine| collides_on_any(mine, other.default_binding));
        let taker = entry.as_deref().is_some_and(|theirs| {
            !theirs.is_empty() && collides_on_any(theirs, spec.default_binding)
        });
        if casualty || taker {
            overrides.remove(other.id.as_str());
        }
    }
    overrides
}

/// Restores every built-in command; an id this build does not know (an extension's) is kept.
pub fn reset_all(bindings: &KeyBindings) -> BTreeMap<String, String> {
    bindings
        .overrides()
        .iter()
        .filter(|(command, _)| command.parse::<CommandId>().is_err())
        .map(|(command, binding)| (command.clone(), binding.clone()))
        .collect()
}

fn holder(
    keymap: &Keymap,
    spec: &CommandSpec,
    proposed: &Binding,
    platform: Platform,
) -> Option<&'static CommandSpec> {
    registry::all()
        .filter(|other| other.id != spec.id && other.contexts.intersects(spec.contexts))
        .find(|other| {
            keymap
                .bindings(other.id)
                .iter()
                .filter_map(|held| canonical(held, platform))
                .any(|held| collides(&held, proposed))
        })
}

/// The same key, or one a prefix of the other: `g` would swallow `g i`.
fn collides(left: &Binding, right: &Binding) -> bool {
    let (short, long) = if left.len() <= right.len() {
        (left.chords(), right.chords())
    } else {
        (right.chords(), left.chords())
    };
    long.starts_with(short)
}

fn canonical(binding: &str, platform: Platform) -> Option<Binding> {
    let expanded = expand_mod(binding, platform);
    if binding_problem(&expanded).is_some() {
        return None;
    }
    expanded.parse().ok()
}

/// `mod` for the platform's primary modifier, so a synced file means the same on both.
fn written(binding: &Binding, platform: Platform) -> String {
    let primary = match platform {
        Platform::Freedesktop => "ctrl+",
        Platform::Apple => "super+",
    };
    binding
        .chords()
        .iter()
        .map(|chord| chord.to_string().replacen(primary, "mod+", 1))
        .collect::<Vec<_>>()
        .join(" ")
}

fn drop_defaults(overrides: &mut BTreeMap<String, String>, platform: Platform) {
    overrides.retain(|command, binding| {
        let Ok(id) = command.parse::<CommandId>() else {
            return true;
        };
        let default = registry::get(id).default_binding;
        canonical(binding, platform) != canonical(default, platform)
    });
}

use postio_config::KeyBindings;
use postio_config::keys::{binding_problem, expand_mod};
use postio_config::paths::Platform;
use postio_core::config::Keymap;
use postio_core::registry::{self, CommandSpec};
use postio_core::{CommandId, Context, Frontend};

use crate::keymap::{Binding, Chord, Key, Modifiers};
use crate::keymap_sheet::{self, Group};

pub const TITLE: &str = "Shortcuts";
pub const NO_MATCHES: &str = "No command or key matches";
pub const RECORDING: &str = "Press a key…";
pub const RECORD_HINT: &str = "Press a key. Escape cancels.";
pub const NO_KEY: &str = "No key";
pub const MOVE: &str = "Move";
pub const CANCEL: &str = "Cancel";
pub const RESET: &str = "Reset";
pub const RESET_ALL: &str = "Reset all";
pub const ALSO: &str = "also";
pub const RESET_KEY: &str = "Backspace";
pub const OTHER_GROUP: &str = "Everything else";

pub fn command_query(find: &str) -> &str {
    if crate::settings::Section::Keyboard.names(find) {
        ""
    } else {
        find
    }
}

pub fn second_key_hint(first: &str) -> String {
    format!(
        "{first} then… Press a second key for a sequence, or Return to keep {first}. Escape cancels."
    )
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
    pub keys: Vec<String>,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}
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
    Second(String),
    Done(String),
    Cancelled,
}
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
            None if types_a_character(&chord) => {
                let shown = chord.to_string();
                self.first = Some(chord);
                Recording::Second(shown)
            }
            None => Recording::Done(chord.to_string()),
        }
    }
}

fn types_a_character(chord: &Chord) -> bool {
    matches!(chord.key, Key::Char(_)) && chord.modifiers.without(Modifiers::SHIFT).is_empty()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Free,
    Unchanged,
    Invalid(String),
    Taken { holder: CommandId, question: String },
}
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
        Some(other) => {
            let kept = spared(&keymap, other.id, &proposed, platform);
            let after = if kept.is_empty() {
                format!("{} will have no key.", other.title)
            } else {
                format!("{} keeps {}.", other.title, kept.join(", "))
            };
            Verdict::Taken {
                holder: other.id,
                question: format!(
                    "{binding} is used by {}. Move {binding} to {}? {after}",
                    other.title, spec.title
                ),
            }
        }
        None => Verdict::Free,
    }
}

pub fn assign(
    bindings: &KeyBindings,
    command: CommandId,
    binding: &str,
    platform: Platform,
) -> KeyBindings {
    let mut written_back = bindings.clone();
    let Some(proposed) = canonical(binding, platform) else {
        return written_back;
    };
    let spec = registry::get(command);
    let keymap = Keymap::resolve_on(bindings, platform);
    for other in registry::all()
        .filter(|other| other.id != command && other.contexts.intersects(spec.contexts))
    {
        let held = keymap.bindings(other.id);
        let kept = spared(&keymap, other.id, &proposed, platform);
        if kept.len() < held.len() {
            let kept = kept
                .iter()
                .filter_map(|key| canonical(key, platform))
                .map(|key| written(&key, platform))
                .collect();
            written_back.set_many(other.id.as_str(), kept);
        }
    }
    written_back.set(command.as_str(), written(&proposed, platform));
    drop_entries_the_registry_already_gives(&mut written_back, platform);
    written_back
}

fn spared(keymap: &Keymap, holder: CommandId, taken: &Binding, platform: Platform) -> Vec<String> {
    keymap
        .bindings(holder)
        .iter()
        .filter(|held| canonical(held, platform).is_none_or(|held| !collides(&held, taken)))
        .cloned()
        .collect()
}

pub fn reset(bindings: &KeyBindings, command: CommandId) -> KeyBindings {
    let mut written_back = bindings.clone();
    let spec = registry::get(command);
    let mine = written_back.remove(command.as_str()).unwrap_or_default();
    let platforms = [Platform::Freedesktop, Platform::Apple];
    let collides_on_any = |left: &str, right: &str| {
        platforms.iter().any(|platform| {
            canonical(left, *platform)
                .zip(canonical(right, *platform))
                .is_some_and(|(left, right)| collides(&left, &right))
        })
    };
    let defaults_of = |spec: &CommandSpec| -> Vec<&'static str> {
        spec.bindings().filter(|key| !key.is_empty()).collect()
    };
    for other in registry::all()
        .filter(|other| other.id != command && other.contexts.intersects(spec.contexts))
    {
        let Some(theirs) = written_back
            .binding(other.id.as_str())
            .map(<[String]>::to_vec)
        else {
            continue;
        };
        let lost_to_me = defaults_of(other).iter().any(|default| {
            mine.iter().any(|key| collides_on_any(key, default))
                && !theirs.iter().any(|key| collides_on_any(key, default))
        });
        let took_mine = theirs.iter().any(|key| {
            defaults_of(spec)
                .iter()
                .any(|default| collides_on_any(key, default))
        });
        if lost_to_me || took_mine {
            written_back.remove(other.id.as_str());
        }
    }
    written_back
}

pub fn reset_all(bindings: &KeyBindings) -> KeyBindings {
    let mut written_back = bindings.clone();
    written_back.retain(|command, _| command.parse::<CommandId>().is_err());
    written_back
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

fn drop_entries_the_registry_already_gives(bindings: &mut KeyBindings, platform: Platform) {
    bindings.retain(|command, held| {
        let Ok(id) = command.parse::<CommandId>() else {
            return true;
        };
        let spec = registry::get(id);
        let alternates: Vec<Option<Binding>> = spec
            .alternate_bindings
            .iter()
            .map(|key| canonical(key, platform))
            .collect();
        let own: Vec<Option<Binding>> = held
            .iter()
            .map(|key| canonical(key, platform))
            .filter(|key| !alternates.contains(key))
            .collect();
        held.is_empty() || own != [canonical(spec.default_binding, platform)]
    });
}

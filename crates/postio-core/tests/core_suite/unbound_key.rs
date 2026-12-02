use std::collections::BTreeMap;

use postio_config::KeyBindings;
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_core::config::Keymap;

fn bindings(pairs: &[(&str, &str)]) -> KeyBindings {
    let mut keys = KeyBindings::default();
    *keys.overrides_mut() = pairs
        .iter()
        .map(|(command, binding)| ((*command).to_owned(), (*binding).to_owned()))
        .collect::<BTreeMap<_, _>>();
    keys
}

#[test]
fn an_empty_binding_leaves_the_command_without_a_key_and_says_nothing() {
    let keymap = Keymap::resolve_on(&bindings(&[("prev_message", "")]), Platform::Freedesktop);

    assert_eq!(keymap.binding(CommandId::PrevMessage), None);
    assert!(keymap.problems().is_empty(), "{:?}", keymap.problems());
}

#[test]
fn a_key_moved_to_another_command_frees_its_old_holder_without_a_problem() {
    let keymap = Keymap::resolve_on(
        &bindings(&[("next_message", "k"), ("prev_message", "")]),
        Platform::Freedesktop,
    );

    assert_eq!(keymap.binding(CommandId::NextMessage), Some("k"));
    assert_eq!(keymap.binding(CommandId::PrevMessage), None);
    assert!(keymap.problems().is_empty(), "{:?}", keymap.problems());
}

#[test]
fn empty_bindings_are_a_valid_config() {
    let checked =
        postio_config::validate::check_str("[keys]\nprev_message = \"\"\nnext_message = \"\"\n");

    assert!(
        checked.validation.is_valid(),
        "{:?}",
        checked.validation.errors()
    );
}

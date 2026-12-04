use std::time::{Duration, Instant};

use postio_ui::keymap::*;

fn chord(text: &str) -> Chord {
    text.parse().expect("a chord")
}

fn canvas_keymap() -> Keymap {
    let mut keymap = Keymap::new();
    for (binding, command) in [
        ("ctrl+k", "command_palette"),
        ("?", "cheat_sheet"),
        ("ctrl+e", "edit_config"),
        ("c", "compose"),
        ("/", "search"),
        ("u", "undo"),
    ] {
        keymap.bind(KeyContext::Global, binding, command).unwrap();
    }
    for (binding, command) in [
        ("j", "next_message"),
        ("k", "prev_message"),
        ("Return", "open_message"),
        ("Escape", "clear_selection"),
        ("t", "thread"),
        ("a", "archive"),
        ("A", "archive_thread"),
        ("e", "reply"),
        ("E", "reply_all"),
        ("f", "forward"),
        ("g g", "go_to_top"),
        ("G", "go_to_bottom"),
    ] {
        keymap.bind(KeyContext::List, binding, command).unwrap();
    }
    keymap
        .bind(KeyContext::Conversation, "Escape", "back")
        .unwrap();
    keymap
        .bind(KeyContext::Composer, "Escape", "close_composer")
        .unwrap();
    keymap
        .bind(KeyContext::Composer, "ctrl+Return", "send")
        .unwrap();
    keymap
        .bind(KeyContext::Search, "Escape", "close_search")
        .unwrap();
    keymap
        .bind(KeyContext::Palette, "Escape", "close_palette")
        .unwrap();
    keymap
}

fn resolver() -> Resolver {
    Resolver::new(canvas_keymap())
}

fn press(resolver: &mut Resolver, keys: &str, context: KeyContext) -> Outcome {
    let now = Instant::now();
    let mut outcome = Outcome::Unhandled;
    for key in keys.split_whitespace() {
        outcome = resolver.press(&chord(key), context, false, now);
    }
    outcome
}

fn command(resolver: &mut Resolver, keys: &str, context: KeyContext) -> String {
    match press(resolver, keys, context) {
        Outcome::Command(command) => command,
        other => panic!("{keys} in {context:?} resolved to {other:?}"),
    }
}

#[test]
fn a_shifted_character_is_the_same_chord_as_its_uppercase() {
    assert_eq!(chord("shift+a"), chord("A"));
    assert_eq!(chord("ctrl+shift+p"), chord("ctrl+P"));
    assert_eq!(
        chord("A").modifiers,
        Modifiers::NONE,
        "the character carries the shift, so the modifier must not linger"
    );
    assert_ne!(chord("a"), chord("A"), "the canvas binds these separately");
}

#[test]
fn shift_stays_a_modifier_on_a_key_with_no_character() {
    let shifted = chord("shift+Tab");

    assert_eq!(shifted.key, Key::Named("Tab"));
    assert!(shifted.modifiers.contains(Modifiers::SHIFT));
    assert_ne!(shifted, chord("Tab"));
}

#[test]
fn a_key_name_and_the_character_it_produces_are_one_chord() {
    assert_eq!(chord("question"), chord("?"));
    assert_eq!(chord("slash"), chord("/"));
    assert_eq!(chord("+"), chord("plus"), "a lone + is the plus key");
}

#[test]
fn key_names_are_spelled_however_the_user_spelled_them() {
    assert_eq!(chord("esc"), chord("Escape"));
    assert_eq!(chord("escape"), chord("ESCAPE"));
    assert_eq!(chord("enter"), chord("Return"));
    assert_eq!(chord("pageup"), chord("page_up"));
    assert_eq!(
        chord("Escape").to_string(),
        "Escape",
        "displayed canonically"
    );
}

#[test]
fn modifiers_are_spelled_however_the_user_spelled_them() {
    assert_eq!(chord("control+k"), chord("ctrl+k"));
    assert_eq!(chord("meta+k"), chord("super+k"));
}

#[test]
fn a_broken_binding_says_what_is_wrong_with_it() {
    assert_eq!("".parse::<Binding>(), Err(ParseError::Empty));
    assert_eq!("   ".parse::<Binding>(), Err(ParseError::Empty));
    assert!(matches!(
        "ctrl+".parse::<Binding>(),
        Err(ParseError::NoKey { .. })
    ));
    assert!(matches!(
        "hyper+a".parse::<Binding>(),
        Err(ParseError::UnknownModifier { .. })
    ));
    assert!(matches!(
        "Retrun".parse::<Binding>(),
        Err(ParseError::UnknownKey { .. })
    ));
    assert!(matches!(
        "j ctrl+".parse::<Binding>(),
        Err(ParseError::NoKey { .. })
    ));
}

#[test]
fn a_binding_displays_as_something_the_cheat_sheet_can_print() {
    assert_eq!("g g".parse::<Binding>().unwrap().to_string(), "g g");
    assert_eq!("ctrl+k".parse::<Binding>().unwrap().to_string(), "ctrl+k");
    assert_eq!(
        "shift+Tab".parse::<Binding>().unwrap().to_string(),
        "shift+Tab"
    );
}

#[test]
fn the_canvas_bindings_resolve_in_the_list() {
    let mut resolver = resolver();

    for (keys, expected) in [
        ("j", "next_message"),
        ("k", "prev_message"),
        ("Return", "open_message"),
        ("t", "thread"),
        ("a", "archive"),
        ("A", "archive_thread"),
        ("e", "reply"),
        ("E", "reply_all"),
        ("f", "forward"),
        ("u", "undo"),
        ("c", "compose"),
        ("/", "search"),
        ("?", "cheat_sheet"),
        ("ctrl+k", "command_palette"),
    ] {
        assert_eq!(command(&mut resolver, keys, KeyContext::List), expected);
    }
}

#[test]
fn a_lowercase_and_uppercase_binding_are_different_commands() {
    let mut resolver = resolver();

    assert_eq!(command(&mut resolver, "a", KeyContext::List), "archive");
    assert_eq!(
        command(&mut resolver, "A", KeyContext::List),
        "archive_thread",
        "which is what shift+a produces"
    );
    assert_eq!(
        command(&mut resolver, "shift+a", KeyContext::List),
        "archive_thread"
    );
}

#[test]
fn escape_means_something_different_in_every_context() {
    let mut resolver = resolver();

    for (context, expected) in [
        (KeyContext::List, "clear_selection"),
        (KeyContext::Conversation, "back"),
        (KeyContext::Composer, "close_composer"),
        (KeyContext::Search, "close_search"),
        (KeyContext::Palette, "close_palette"),
    ] {
        assert_eq!(command(&mut resolver, "Escape", context), expected);
    }
}

#[test]
fn the_reader_still_walks_the_list() {
    let mut resolver = resolver();

    assert_eq!(
        command(&mut resolver, "j", KeyContext::Reader),
        "next_message",
        "the canvas keeps j/k live while reading"
    );
    assert_eq!(
        command(&mut resolver, "Escape", KeyContext::Reader),
        "back",
        "the thread's Escape, not the list's, is the nearer one"
    );
}

#[test]
fn the_composer_does_not_fall_back_through_the_list() {
    let mut resolver = resolver();

    assert_eq!(
        press(&mut resolver, "a", KeyContext::Composer),
        Outcome::Unhandled,
        "`a` is the letter A while composing, never archive"
    );
    assert_eq!(
        command(&mut resolver, "ctrl+k", KeyContext::Composer),
        "command_palette",
        "but global bindings still reach it"
    );
}

#[test]
fn an_unbound_key_is_left_for_the_widget() {
    let mut resolver = resolver();

    assert_eq!(
        press(&mut resolver, "z", KeyContext::List),
        Outcome::Unhandled
    );
}

#[test]
fn gg_and_g_uppercase_are_different_bindings() {
    let mut resolver = resolver();

    assert_eq!(command(&mut resolver, "g g", KeyContext::List), "go_to_top");
    assert_eq!(
        command(&mut resolver, "G", KeyContext::List),
        "go_to_bottom",
        "one press, not two"
    );
}

#[test]
fn a_half_typed_sequence_is_visibly_pending() {
    let mut resolver = resolver();
    let now = Instant::now();

    assert_eq!(
        resolver.press(&chord("g"), KeyContext::List, false, now),
        Outcome::Pending("g".to_owned())
    );
    assert_eq!(resolver.pending().as_deref(), Some("g"));

    assert_eq!(
        resolver.press(&chord("g"), KeyContext::List, false, now),
        Outcome::Command("go_to_top".to_owned())
    );
    assert_eq!(resolver.pending(), None, "and it stops being pending");
}

#[test]
fn a_sequence_that_goes_nowhere_is_abandoned_whole() {
    let mut resolver = resolver();
    let now = Instant::now();

    resolver.press(&chord("g"), KeyContext::List, false, now);
    assert_eq!(
        resolver.press(&chord("a"), KeyContext::List, false, now),
        Outcome::Unhandled,
        "`g a` must not fall through to archive"
    );
    assert_eq!(resolver.pending(), None);

    assert_eq!(
        command(&mut resolver, "a", KeyContext::List),
        "archive",
        "and the next press starts clean"
    );
}

#[test]
fn a_pending_sequence_expires() {
    let mut resolver = Resolver::with_timeout(canvas_keymap(), Duration::from_millis(500));
    let start = Instant::now();

    resolver.press(&chord("g"), KeyContext::List, false, start);
    let later = start + Duration::from_millis(600);

    assert_eq!(
        resolver.press(&chord("g"), KeyContext::List, false, later),
        Outcome::Pending("g".to_owned()),
        "the first g was forgotten, so this one starts a new sequence"
    );
}

#[test]
fn a_pending_sequence_survives_inside_the_timeout() {
    let mut resolver = Resolver::with_timeout(canvas_keymap(), Duration::from_millis(500));
    let start = Instant::now();

    resolver.press(&chord("g"), KeyContext::List, false, start);
    let later = start + Duration::from_millis(499);

    assert_eq!(
        resolver.press(&chord("g"), KeyContext::List, false, later),
        Outcome::Command("go_to_top".to_owned())
    );
}

#[test]
fn losing_focus_forgets_a_half_typed_sequence() {
    let mut resolver = resolver();
    let now = Instant::now();

    resolver.press(&chord("g"), KeyContext::List, false, now);
    resolver.clear_pending();

    assert_eq!(resolver.pending(), None);
    assert_eq!(
        resolver.press(&chord("g"), KeyContext::List, false, now),
        Outcome::Pending("g".to_owned())
    );
}

#[test]
fn a_shorter_binding_shadows_a_longer_one_and_says_so() {
    let mut keymap = canvas_keymap();
    keymap.bind(KeyContext::List, "g", "go_somewhere").unwrap();
    let shadowed: Vec<&str> = keymap
        .shadowed()
        .into_iter()
        .map(|(_, _, command)| command)
        .collect();

    assert_eq!(shadowed, vec!["go_to_top"]);

    let mut resolver = Resolver::new(keymap);
    assert_eq!(
        command(&mut resolver, "g", KeyContext::List),
        "go_somewhere",
        "the exact match fires rather than waiting for a timeout"
    );
}

#[test]
fn a_shadowed_binding_reaches_the_problems_the_settings_panel_shows() {
    // Rebinding another command to plain `g` shadows `g g` (FirstMessage); the problem must
    // surface through `Resolver::from_commands`.
    let mut overrides = postio_config::KeyBindings::default();
    overrides.set("archive", "g");

    let (_, problems) = Resolver::from_commands(&postio_core::Keymap::resolve(&overrides));

    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("first_message") && problem.contains("`g g`")),
        "a shadowed binding never reached the reported problems: {problems:?}"
    );
}

#[test]
fn typing_never_triggers_a_single_key_action() {
    let mut resolver = resolver();
    let now = Instant::now();

    for character in "already replied".chars().filter(|c| !c.is_whitespace()) {
        let outcome = resolver.press(
            &Chord::new(Key::Char(character), Modifiers::NONE),
            KeyContext::List,
            true,
            now,
        );
        assert_eq!(
            outcome,
            Outcome::Unhandled,
            "`{character}` fired while the user was typing"
        );
    }
    assert_eq!(resolver.pending(), None, "and started no sequence either");
}

#[test]
fn typing_does_not_start_a_sequence() {
    let mut resolver = resolver();
    let now = Instant::now();

    assert_eq!(
        resolver.press(&chord("g"), KeyContext::List, true, now),
        Outcome::Unhandled
    );
    assert_eq!(resolver.pending(), None);
}

#[test]
fn modified_bindings_still_fire_while_typing() {
    let mut resolver = resolver();
    let now = Instant::now();

    assert_eq!(
        resolver.press(&chord("ctrl+k"), KeyContext::Composer, true, now),
        Outcome::Command("command_palette".to_owned()),
        "the palette has to be reachable from inside the composer"
    );
    assert_eq!(
        resolver.press(&chord("ctrl+Return"), KeyContext::Composer, true, now),
        Outcome::Command("send".to_owned())
    );
}

#[test]
fn the_composer_keeps_its_own_keys_while_the_forward_chooser_holds_the_keyboard() {
    let mut resolver = resolver();
    let now = Instant::now();

    for (key, command) in [("Escape", "close_composer"), ("ctrl+Return", "send")] {
        assert_eq!(
            resolver.press(&chord(key), KeyContext::ForwardChooser, false, now),
            Outcome::Command(command.to_owned()),
            "{key} still reaches the composer from the chooser"
        );
    }
}

#[test]
fn escape_still_fires_while_typing() {
    let mut resolver = resolver();
    let now = Instant::now();

    assert_eq!(
        resolver.press(&chord("Escape"), KeyContext::Composer, true, now),
        Outcome::Command("close_composer".to_owned()),
        "Escape is how the composer is closed, and it is always typing"
    );
}

#[test]
fn return_and_tab_belong_to_the_text_field() {
    let mut resolver = resolver();
    let now = Instant::now();

    assert_eq!(
        resolver.press(&chord("Return"), KeyContext::List, true, now),
        Outcome::Unhandled,
        "Return inserts a newline; ctrl+Return is what sends"
    );
    assert!(!chord("Tab").survives_text_entry());
    assert!(!chord("Up").survives_text_entry(), "the caret moves");
    assert!(chord("F5").survives_text_entry());
    assert!(!chord("shift+Tab").survives_text_entry());
}

#[test]
fn rebinding_replaces_rather_than_stacks() {
    let mut keymap = canvas_keymap();
    keymap
        .bind(KeyContext::List, "a", "something_else")
        .unwrap();

    let matches: Vec<&str> = keymap
        .entries()
        .filter(|(context, binding, _)| *context == KeyContext::List && binding.to_string() == "a")
        .map(|(_, _, command)| command)
        .collect();

    assert_eq!(matches, vec!["something_else"]);
}

#[test]
fn a_binding_can_be_looked_up_by_its_command_for_the_cheat_sheet() {
    let keymap = canvas_keymap();

    assert_eq!(
        keymap
            .binding_for(KeyContext::List, "archive_thread")
            .map(Binding::to_string),
        Some("A".to_owned())
    );
    assert_eq!(keymap.binding_for(KeyContext::List, "teleport"), None);
}

#[test]
fn replacing_the_table_drops_a_half_typed_sequence() {
    let mut resolver = resolver();
    let now = Instant::now();
    resolver.press(&chord("g"), KeyContext::List, false, now);

    resolver.set_keymap(canvas_keymap());

    assert_eq!(resolver.pending(), None);
}

mod unexpanded_mod_tests {
    use postio_ui::keymap::*;

    #[test]
    fn the_token_is_rejected_with_a_message_that_names_the_fix() {
        // A literal `mod+k` match would work where nothing expanded it and silently differ from
        // other surfaces.
        let error = "mod+k".parse::<Binding>().expect_err("mod must not parse");
        assert!(matches!(error, ParseError::UnexpandedMod));
        assert!(
            error.to_string().contains("expand_mod"),
            "the message has to name the fix: {error}"
        );
    }

    #[test]
    fn ctrl_still_parses() {
        assert!("ctrl+k".parse::<Binding>().is_ok());
    }
}

mod keysym_tests {
    use postio_ui::keymap::Key;

    #[test]
    fn punctuation_letters_and_named_keys_spell_as_keysyms() {
        assert_eq!(Key::Char('?').keysym_name(), "question");
        assert_eq!(Key::Char('+').keysym_name(), "plus");
        assert_eq!(Key::Char('a').keysym_name(), "a");
        assert_eq!(Key::Char('7').keysym_name(), "7");
        assert_eq!(Key::Named("Space").keysym_name(), "space");
        assert_eq!(Key::Named("Return").keysym_name(), "Return");
    }
}

use postio_config::KeyBindings;
use postio_config::paths::Platform;
use postio_core::{CommandId, Frontend};
use postio_ui::keymap::Chord;
use postio_ui::shortcuts::{self, Recorder, Recording, Verdict};

const LINUX: Platform = Platform::Freedesktop;

fn bindings(pairs: &[(&str, &str)]) -> KeyBindings {
    let mut keys = KeyBindings::default();
    for (command, binding) in pairs {
        if binding.is_empty() {
            keys.unbind(*command);
        } else {
            keys.set(*command, *binding);
        }
    }
    keys
}

fn overrides(pairs: &[(&str, &[&str])]) -> KeyBindings {
    let mut keys = KeyBindings::default();
    for (command, held) in pairs {
        keys.set_many(*command, held.iter().map(|key| (*key).to_owned()).collect());
    }
    keys
}

fn chord(text: &str) -> Chord {
    text.parse()
        .unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

fn row<'a>(page: &'a [shortcuts::Section], title: &str) -> &'a shortcuts::Row {
    page.iter()
        .flat_map(|section| &section.rows)
        .find(|row| row.title == title)
        .unwrap_or_else(|| panic!("no row titled `{title}`"))
}

#[test]
fn the_page_groups_commands_as_the_cheat_sheet_does_and_shows_their_keys() {
    let page = shortcuts::page(&KeyBindings::default(), Frontend::Focus, LINUX, "");

    assert_eq!(page[0].title, "Move and select");
    let next = row(&page, "Next message");
    assert_eq!(next.keys, ["j", "Down"]);
    assert!(!next.changed);
    assert!(
        page.iter()
            .any(|section| section.title == shortcuts::OTHER_GROUP),
        "a command the cheat sheet leaves out is still rebindable here"
    );
}

#[test]
fn a_rebound_command_shows_its_new_key_and_is_marked_changed() {
    let page = shortcuts::page(
        &bindings(&[("next_message", "n")]),
        Frontend::Focus,
        LINUX,
        "",
    );

    let next = row(&page, "Next message");
    assert_eq!(next.keys[0], "n");
    assert!(next.changed);
}

#[test]
fn search_matches_a_title_or_a_key_and_drops_empty_groups() {
    let by_title = shortcuts::page(&KeyBindings::default(), Frontend::Focus, LINUX, "archiv");
    let titles: Vec<&str> = by_title
        .iter()
        .flat_map(|section| section.rows.iter().map(|row| row.title))
        .collect();
    assert!(titles.contains(&"Archive"), "{titles:?}");
    assert!(!titles.contains(&"Next message"), "{titles:?}");
    assert!(by_title.iter().all(|section| !section.rows.is_empty()));

    let by_key = shortcuts::page(&KeyBindings::default(), Frontend::Focus, LINUX, "g i");
    let titles: Vec<&str> = by_key
        .iter()
        .flat_map(|section| section.rows.iter().map(|row| row.title))
        .collect();
    assert_eq!(
        titles,
        ["Go to inbox"],
        "a key is matched whole, not by letter"
    );
}

#[test]
fn a_modifier_chord_records_at_once() {
    let mut recorder = Recorder::default();
    assert_eq!(
        recorder.press(chord("ctrl+k")),
        Recording::Done("ctrl+k".into())
    );
}

#[test]
fn a_bare_key_waits_for_a_second_to_make_a_sequence() {
    let mut recorder = Recorder::default();
    assert_eq!(recorder.press(chord("g")), Recording::Second("g".into()));
    assert_eq!(recorder.press(chord("x")), Recording::Done("g x".into()));
}

#[test]
fn return_after_a_bare_key_keeps_the_single_key() {
    let mut recorder = Recorder::default();
    recorder.press(chord("x"));
    assert_eq!(recorder.press(chord("Return")), Recording::Done("x".into()));
}

#[test]
fn escape_cancels_a_recording_at_any_point() {
    let mut recorder = Recorder::default();
    assert_eq!(recorder.press(chord("Escape")), Recording::Cancelled);
    let mut recorder = Recorder::default();
    recorder.press(chord("g"));
    assert_eq!(recorder.press(chord("Escape")), Recording::Cancelled);
}

#[test]
fn a_free_key_is_free() {
    assert_eq!(
        shortcuts::check(
            CommandId::NextMessage,
            "ctrl+F9",
            &KeyBindings::default(),
            LINUX
        ),
        Verdict::Free
    );
}

#[test]
fn the_key_already_held_is_no_change() {
    assert_eq!(
        shortcuts::check(CommandId::NextMessage, "j", &KeyBindings::default(), LINUX),
        Verdict::Unchanged
    );
}

#[test]
fn a_key_taken_in_an_overlapping_context_names_its_holder_and_what_it_keeps() {
    let verdict = shortcuts::check(CommandId::NextMessage, "k", &KeyBindings::default(), LINUX);

    let Verdict::Taken { holder, question } = verdict else {
        panic!("`k` is Previous message's: {verdict:?}");
    };
    assert_eq!(holder, CommandId::PrevMessage);
    assert_eq!(
        question,
        "k is used by Previous message. Move k to Next message? Previous message keeps Up."
    );
}

#[test]
fn moving_a_holders_only_key_says_it_will_have_none() {
    let verdict = shortcuts::check(CommandId::Archive, "s", &KeyBindings::default(), LINUX);

    let Verdict::Taken { holder, question } = verdict else {
        panic!("`s` is Flag's: {verdict:?}");
    };
    assert_eq!(holder, CommandId::Flag);
    assert!(question.ends_with("Flag will have no key."), "{question}");
}

#[test]
fn a_key_held_only_in_another_context_is_free() {
    assert_eq!(
        shortcuts::check(
            CommandId::NextMessage,
            "mod+shift+Return",
            &KeyBindings::default(),
            LINUX
        ),
        Verdict::Free
    );
}

#[test]
fn a_key_that_starts_a_held_sequence_is_taken() {
    let verdict = shortcuts::check(CommandId::Archive, "g", &KeyBindings::default(), LINUX);
    assert!(matches!(verdict, Verdict::Taken { .. }), "{verdict:?}");
}

#[test]
fn a_bare_letter_is_refused_where_only_a_text_field_has_focus() {
    let verdict = shortcuts::check(CommandId::Send, "x", &KeyBindings::default(), LINUX);
    let Verdict::Invalid(reason) = verdict else {
        panic!("the composer would type x: {verdict:?}");
    };
    assert_eq!(reason, "x would be typed into the text, not run Send");
}

#[test]
fn every_default_passes_its_own_check() {
    for spec in postio_core::registry::all() {
        let verdict = shortcuts::check(
            spec.id,
            spec.default_binding,
            &KeyBindings::default(),
            LINUX,
        );
        assert!(
            !matches!(verdict, Verdict::Invalid(_)),
            "{}: {verdict:?}",
            spec.id
        );
    }
}

#[test]
fn assigning_a_free_key_writes_only_that_override() {
    let written = shortcuts::assign(&KeyBindings::default(), CommandId::NextMessage, "q", LINUX);
    assert_eq!(written, overrides(&[("next_message", &["q"])]));
}

#[test]
fn accepting_a_conflict_moves_the_key_and_spares_the_holders_other_keys() {
    let written = shortcuts::assign(&KeyBindings::default(), CommandId::NextMessage, "k", LINUX);
    assert_eq!(
        written,
        overrides(&[("next_message", &["k"]), ("prev_message", &["Up"])])
    );

    let keymap = postio_core::config::Keymap::resolve_on(&written, LINUX);
    assert_eq!(keymap.bindings(CommandId::NextMessage), ["k", "Down"]);
    assert_eq!(keymap.bindings(CommandId::PrevMessage), ["Up"]);
}

#[test]
fn moving_a_holders_only_key_leaves_it_keyless() {
    let written = shortcuts::assign(&KeyBindings::default(), CommandId::Archive, "s", LINUX);
    assert_eq!(written, overrides(&[("archive", &["s"]), ("flag", &[])]));

    let keymap = postio_core::config::Keymap::resolve_on(&written, LINUX);
    assert_eq!(keymap.bindings(CommandId::Flag), [] as [&str; 0]);
}

#[test]
fn assigning_a_command_its_default_drops_the_override() {
    let written = shortcuts::assign(
        &bindings(&[("next_message", "n"), ("archive", "y")]),
        CommandId::NextMessage,
        "j",
        LINUX,
    );
    assert_eq!(written, overrides(&[("archive", &["y"])]));
}

#[test]
fn mod_is_written_as_mod_so_the_file_means_the_same_on_both_platforms() {
    let written = shortcuts::assign(
        &KeyBindings::default(),
        CommandId::NextMessage,
        "ctrl+F9",
        LINUX,
    );
    assert_eq!(written, overrides(&[("next_message", &["mod+F9"])]));
    let written = shortcuts::assign(
        &KeyBindings::default(),
        CommandId::NextMessage,
        "cmd+F9",
        Platform::Apple,
    );
    assert_eq!(written, overrides(&[("next_message", &["mod+F9"])]));
}

#[test]
fn reset_restores_one_command_and_keeps_the_others() {
    let written = shortcuts::reset(
        &overrides(&[
            ("next_message", &["k"]),
            ("prev_message", &["Up"]),
            ("archive", &["y"]),
        ]),
        CommandId::NextMessage,
    );
    assert_eq!(written, overrides(&[("archive", &["y"])]));
}

#[test]
fn resetting_a_command_whose_key_was_moved_away_takes_it_back() {
    let written = shortcuts::reset(
        &overrides(&[("next_message", &["k"]), ("prev_message", &["Up"])]),
        CommandId::PrevMessage,
    );
    assert!(
        written.is_empty(),
        "both go back to their defaults, or k would still be held twice: {written:?}"
    );
}

#[test]
fn unknown_ids_survive_every_write() {
    let written = shortcuts::assign(
        &bindings(&[("ext.someone.fold", "z")]),
        CommandId::NextMessage,
        "n",
        LINUX,
    );
    assert_eq!(
        written.binding("ext.someone.fold"),
        Some(&["z".to_owned()][..])
    );
}

#[test]
fn a_key_held_through_an_override_names_that_command() {
    let verdict = shortcuts::check(
        CommandId::NextMessage,
        "p",
        &bindings(&[("prev_message", "p")]),
        LINUX,
    );
    assert!(
        matches!(
            verdict,
            Verdict::Taken {
                holder: CommandId::PrevMessage,
                ..
            }
        ),
        "{verdict:?}"
    );
}

#[test]
fn find_a_setting_filters_the_commands_unless_it_names_the_page() {
    assert_eq!(shortcuts::command_query("next message"), "next message");
    assert_eq!(shortcuts::command_query("Shortcuts"), "");
    assert_eq!(shortcuts::command_query("rebind"), "");
}

#[test]
fn a_section_is_named_by_its_title_description_or_keywords_word_by_word() {
    use postio_ui::settings::Section;
    assert!(Section::Filtering.names("spam"));
    assert!(Section::Keyboard.names("change key"));
    assert!(Section::Keyboard.names(""));
    assert!(!Section::Keyboard.names("next message"));
}

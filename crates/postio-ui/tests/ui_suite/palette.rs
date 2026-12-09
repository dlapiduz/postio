use postio_core::{ActionId, Availability, Context, Keymap, registry};

use postio_core::CommandId;
use postio_core::Scope;
use postio_model::AccountId;
use postio_ui::palette::*;

fn an_account() -> Availability {
    Availability::open(Scope::Account(AccountId::new(1)))
}

fn defaults() -> Keymap {
    Keymap::resolve(&postio_config::KeyBindings::default())
}

#[test]
fn a_command_the_platform_does_not_offer_is_not_in_its_palette() {
    use postio_config::paths::Platform;
    for platform in [Platform::Freedesktop, Platform::Apple] {
        let keymap = Keymap::resolve_on(&postio_config::KeyBindings::default(), platform);
        let offered = entries(&keymap, Context::List, an_account(), "next scope")
            .iter()
            .any(|entry| entry.id == ActionId::Builtin(CommandId::NextScope));
        assert_eq!(
            offered,
            postio_core::registry::offered_on(ActionId::Builtin(CommandId::NextScope), platform),
            "{platform:?}"
        );
    }
}

#[test]
fn a_query_that_is_not_a_subsequence_does_not_match() {
    assert!(score("zzz", "Archive").is_none());
    assert!(score("ahcrive", "Archive").is_none(), "order matters");
}

#[test]
fn an_empty_query_matches_everything_equally() {
    assert_eq!(score("", "Archive").expect("a match").score, 0);
    assert_eq!(score("", "Reply to all").expect("a match").score, 0);
}

#[test]
fn matching_is_case_insensitive() {
    let lower = score("arch", "Archive");
    assert!(lower.is_some());
    assert_eq!(score("ARCH", "Archive"), lower);
}

#[test]
fn the_positions_are_where_it_matched() {
    let matched = score("arc", "Archive").expect("a match");

    assert_eq!(matched.positions, vec![0, 1, 2]);
}

#[test]
fn word_initials_beat_a_run_buried_mid_word() {
    let initials = score("ra", "Reply to all").expect("a match").score;
    let buried = score("ra", "Forward").expect("a match").score;

    assert!(
        initials > buried,
        "initials {initials} should beat mid-word {buried}"
    );
}

#[test]
fn a_prefix_beats_the_same_letters_further_in() {
    let prefix = score("com", "compose").expect("a match").score;
    let later = score("com", "recompose").expect("a match").score;

    assert!(prefix > later, "{prefix} vs {later}");
}

#[test]
fn between_equal_matches_the_shorter_title_wins() {
    let short = score("f", "Flag").expect("a match").score;
    let long = score("f", "Forward the whole conversation")
        .expect("a match")
        .score;

    assert!(short > long, "{short} vs {long}");
}

#[test]
fn an_empty_query_lists_everything_reachable_in_registry_order() {
    let keymap = defaults();
    let listed = entries(&keymap, Context::List, an_account(), "");
    let expected: Vec<ActionId> = registry::reachable_in(Context::List, an_account())
        .map(|spec| spec.id)
        .filter(|id| keymap.offers(*id))
        .collect();

    assert_eq!(
        listed.iter().map(|entry| entry.id).collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn every_registry_command_is_reachable_from_some_context() {
    let keymap = defaults();
    let terminal = Availability {
        frontend: postio_core::Frontend::Terminal,
        ..an_account()
    };
    for spec in registry::all().filter(|spec| keymap.offers(spec.id)) {
        let reachable = [an_account(), terminal].into_iter().any(|state| {
            let state = Availability {
                thread_summary: true,
                catch_up: true,
                translator: true,
                ..state
            };
            Context::ALL.iter().any(|context| {
                entries(&keymap, *context, state, spec.title)
                    .iter()
                    .any(|entry| entry.id == spec.id.into())
            })
        });
        assert!(reachable, "`{}` cannot be found in the palette", spec.id);
    }
}

#[test]
fn the_context_filter_hides_what_does_not_apply() {
    let from_the_list = entries(&defaults(), Context::List, an_account(), "send");
    assert!(
        !from_the_list
            .iter()
            .any(|entry| entry.id == ActionId::Builtin(CommandId::Send)),
        "offering to send from the message list is a row that can only disappoint"
    );

    let from_the_composer = entries(&defaults(), Context::Composer, an_account(), "send");
    assert!(
        from_the_composer
            .iter()
            .any(|entry| entry.id == ActionId::Builtin(CommandId::Send))
    );
}

#[test]
fn a_command_is_findable_by_its_id_as_well_as_its_title() {
    let found = entries(&defaults(), Context::List, an_account(), "reply_to_l");

    assert_eq!(
        found.first().map(|entry| entry.id),
        Some(ActionId::Builtin(CommandId::ReplyToLatest))
    );
}

#[test]
fn a_title_match_outranks_an_id_match_for_the_same_query() {
    let found = entries(&defaults(), Context::List, an_account(), "archive");
    let ranks: Vec<ActionId> = found.iter().map(|entry| entry.id).collect();

    let archive = ranks
        .iter()
        .position(|id| *id == ActionId::Builtin(CommandId::Archive));
    assert_eq!(archive, Some(0), "{ranks:?}");
}

#[test]
fn rows_carry_the_binding_in_force() {
    let listed = entries(&defaults(), Context::List, an_account(), "archive");
    let archive = listed
        .iter()
        .find(|entry| entry.id == ActionId::Builtin(CommandId::Archive))
        .expect("archive");

    assert_eq!(archive.binding.as_deref(), Some("e"));
}

#[test]
fn a_rebound_command_shows_its_new_key() {
    let mut overrides = postio_config::KeyBindings::default();
    overrides.set("archive", "y");
    let keymap = Keymap::resolve(&overrides);

    let listed = entries(&keymap, Context::List, an_account(), "archive");
    let archive = listed
        .iter()
        .find(|entry| entry.id == ActionId::Builtin(CommandId::Archive))
        .expect("archive");

    assert_eq!(
        archive.binding.as_deref(),
        Some("y"),
        "the palette reads the live keymap, not the registry default"
    );
}

#[test]
fn a_unified_view_offers_no_move_and_an_account_view_does() {
    let in_account: Vec<&str> = entries(&defaults(), Context::List, an_account(), "move")
        .iter()
        .map(|entry| entry.title)
        .collect();
    assert!(
        in_account.contains(&"Move to…"),
        "an account view is exactly where moving into a folder means something: {in_account:?}"
    );

    let unified: Vec<&str> = entries(
        &defaults(),
        Context::List,
        Availability::open(Scope::Unified),
        "move",
    )
    .iter()
    .map(|entry| entry.title)
    .collect();
    assert!(
        !unified.contains(&"Move to…"),
        "offering Move across every account promises a folder the user was \
         never given the chance to pick: {unified:?}"
    );
}

#[test]
fn a_window_with_no_store_offers_only_what_can_run() {
    let waiting = Availability {
        store_open: false,
        ..Availability::open(Scope::Account(AccountId::new(1)))
    };
    assert!(
        entries(&defaults(), Context::List, waiting, "archive").is_empty(),
        "archive is offered at a window whose store has not opened"
    );
    assert!(
        !entries(&defaults(), Context::List, an_account(), "archive").is_empty(),
        "and comes back once it has, so this is a wait rather than a \
         removal"
    );
    assert!(
        !entries(&defaults(), Context::List, waiting, "").is_empty(),
        "an empty query still has to answer with something, or the box \
         looks broken at exactly the moment it is being consulted"
    );
}

#[test]
fn a_query_that_matches_nothing_lists_nothing() {
    assert!(entries(&defaults(), Context::List, an_account(), "zzzzz").is_empty());
}

#[test]
fn the_list_is_capped() {
    let listed = entries(&defaults(), Context::List, an_account(), "");

    assert!(listed.len() <= MAX_ROWS);
}

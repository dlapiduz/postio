use std::path::Path;

use postio_config::{Config, Density, Theme, keys::KeyBindings};

#[test]
fn missing_file_yields_defaults() {
    let cfg = Config::load_from_path(Path::new("/nonexistent/postio/config.toml"))
        .expect("a missing config file must not be an error");
    assert_eq!(cfg, Config::default());
}

#[test]
fn empty_file_yields_defaults() {
    let cfg = Config::from_toml_str("").expect("an empty file must parse");
    assert_eq!(cfg, Config::default());
}

#[test]
fn empty_sections_yield_defaults() {
    let cfg = Config::from_toml_str("[ui]\n[keys]\n[sync]\n[saved_searches]\n")
        .expect("empty sections must parse");
    assert_eq!(cfg, Config::default());
}

#[test]
fn ui_defaults_match_the_design_canvas() {
    let ui = Config::default().ui;
    assert_eq!(ui.density, Density::Airy, "PLATE is the airy direction");
    assert_eq!(ui.theme, Theme::System);
    assert!(ui.show_hover_actions, "mouse parity is a requirement");
}

#[test]
fn sync_defaults_are_sane() {
    let sync = Config::default().sync;
    assert_eq!(sync.check_for_mail, postio_config::CheckForMail::Idle);
    assert!(sync.sync_on_startup);
    assert!(sync.poll_interval_secs > 0);
    assert!(sync.max_connections >= 1);
}

#[test]
fn parses_every_ui_value() {
    let cfg = Config::from_toml_str(
        r#"
        [ui]
        density = "compact"
        theme = "dark"
        show_hover_actions = false
        "#,
    )
    .unwrap();
    assert_eq!(cfg.ui.density, Density::Compact);
    assert_eq!(cfg.ui.theme, Theme::Dark);
    assert!(!cfg.ui.show_hover_actions);
}

#[test]
fn a_partial_ui_section_still_defaults_the_rest() {
    let cfg = Config::from_toml_str("[ui]\ntheme = \"dark\"\n").unwrap();
    assert_eq!(cfg.ui.theme, Theme::Dark);
    assert!(
        cfg.ui.show_hover_actions,
        "an unrelated field keeps its own default"
    );
}

#[test]
fn ui_density_accepts_all_three_heights() {
    for (text, want) in [
        ("airy", Density::Airy),
        ("comfortable", Density::Comfortable),
        ("compact", Density::Compact),
    ] {
        let cfg = Config::from_toml_str(&format!("[ui]\ndensity = \"{text}\"\n")).unwrap();
        assert_eq!(cfg.ui.density, want);
    }
}

#[test]
fn a_partial_ui_section_keeps_the_other_defaults() {
    let cfg = Config::from_toml_str("[ui]\ndensity = \"compact\"\n").unwrap();
    assert_eq!(cfg.ui.density, Density::Compact);
    assert_eq!(cfg.ui.theme, Theme::System);
    assert!(cfg.ui.show_hover_actions);
}

#[test]
fn an_unknown_enum_value_is_a_parse_error() {
    let err = Config::from_toml_str("[ui]\ndensity = \"enormous\"\n").unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("density") || msg.contains("enormous"), "{msg}");
}

#[test]
fn an_untouched_file_binds_nothing_of_its_own() {
    let k = KeyBindings::default();
    assert_eq!(k.binding("reply"), None);
    assert_eq!(k.binding("archive"), None);
}

#[test]
fn an_override_is_stored_and_nothing_else_is() {
    let cfg = Config::from_toml_str("[keys]\narchive = [\"x\"]\n").unwrap();
    assert_eq!(cfg.keys.binding("archive"), Some(&["x".to_owned()][..]));
    assert_eq!(
        cfg.keys.binding("undo"),
        None,
        "undo keeps its registry default, which this crate does not hold"
    );
    assert_eq!(cfg.keys.entries().count(), 1, "only the override is stored");
}

#[test]
fn bindings_for_unknown_commands_are_kept() {
    let cfg = Config::from_toml_str("[keys]\nsummarize_thread = [\"g s\"]\n").unwrap();
    assert_eq!(
        cfg.keys.binding("summarize_thread"),
        Some(&["g s".to_owned()][..])
    );
}

#[test]
fn a_command_holds_every_key_its_list_names_in_order() {
    let cfg = Config::from_toml_str("[keys]\nprev_message = [\"Up\", \"p\"]\n").unwrap();
    assert_eq!(
        cfg.keys.binding("prev_message"),
        Some(&["Up".to_owned(), "p".to_owned()][..])
    );
}

#[test]
fn an_empty_list_leaves_a_command_without_a_key() {
    let cfg = Config::from_toml_str("[keys]\narchive = []\n").unwrap();
    assert_eq!(cfg.keys.binding("archive"), Some(&[][..]));
}

#[test]
fn a_single_key_from_an_older_file_reads_as_a_list_of_one() {
    let cfg = Config::from_toml_str("[keys]\narchive = \"x\"\n").unwrap();
    assert_eq!(cfg.keys.binding("archive"), Some(&["x".to_owned()][..]));
}

#[test]
fn an_empty_string_from_an_older_file_reads_as_no_key() {
    let cfg = Config::from_toml_str("[keys]\nprev_message = \"\"\n").unwrap();
    assert_eq!(cfg.keys.binding("prev_message"), Some(&[][..]));
}

#[test]
fn an_older_file_is_written_back_in_the_list_form() {
    let cfg = Config::from_toml_str("[keys]\narchive = \"x\"\nprev_message = \"\"\n").unwrap();
    let written = postio_config::patch_keys("[keys]\narchive = \"x\"\n", &cfg.keys).unwrap();
    assert!(written.contains("archive = [\"x\"]"), "{written}");
    assert!(written.contains("prev_message = []"), "{written}");
    assert_eq!(Config::from_toml_str(&written).unwrap().keys, cfg.keys);
}

const ICLOUD: &str = r#"
[accounts.personal]
email = "ada@example.com"
display_name = "Person"
default = true

[accounts.personal.imap]
host = "imap.example.com"
port = 993
security = "implicit-tls"

[accounts.personal.smtp]
host = "smtp.example.com"
port = 465
security = "implicit-tls"
"#;

#[test]
fn parses_the_sync_section() {
    let cfg = Config::from_toml_str(
        r#"
        [sync]
        check_for_mail = "poll"
        poll_interval_secs = 60
        max_connections = 3
        sync_on_startup = false
        body_fetch = "eager"
        "#,
    )
    .unwrap();
    assert_eq!(cfg.sync.check_for_mail, postio_config::CheckForMail::Poll);
    assert_eq!(cfg.sync.poll_interval_secs, 60);
    assert_eq!(cfg.sync.max_connections, 3);
    assert!(!cfg.sync.sync_on_startup);
    assert_eq!(cfg.sync.body_fetch, postio_config::BodyFetch::Eager);
}

#[test]
fn attachments_are_fetched_on_open_unless_the_file_says_otherwise() {
    // ADR 0017: ~90% of a mailbox by weight is attachment bytes nothing can index, so the default
    // leaves them where they are, for a file that never mentions `[sync]`.
    let cfg = Config::from_toml_str("").unwrap();
    assert_eq!(
        cfg.sync.attachment_fetch,
        postio_config::AttachmentFetch::OnOpen
    );

    for (text, expected) in [
        ("eager", postio_config::AttachmentFetch::Eager),
        ("never", postio_config::AttachmentFetch::Never),
        ("on_open", postio_config::AttachmentFetch::OnOpen),
    ] {
        let cfg = Config::from_toml_str(&format!("[sync]\nattachment_fetch = \"{text}\"\n"))
            .unwrap_or_else(|error| panic!("{text} should parse: {error}"));
        assert_eq!(cfg.sync.attachment_fetch, expected);
    }
}

#[test]
fn parses_named_filters() {
    let cfg = Config::from_toml_str(
        r#"
        [saved_searches.needs-reply]
        query = "is:unread from:team"
        pinned = true
        "#,
    )
    .unwrap();
    let f = cfg.filters.get("needs-reply").unwrap();
    assert_eq!(f.query, "is:unread from:team");
    assert!(f.pinned);
}

#[test]
fn defaults_round_trip() {
    let cfg = Config::default();
    let text = cfg.to_toml_string().unwrap();
    assert_eq!(Config::from_toml_str(&text).unwrap(), cfg);
}

#[test]
fn a_full_config_round_trips() {
    let cfg = Config::from_toml_str(ICLOUD).unwrap();
    let text = cfg.to_toml_string().unwrap();
    assert_eq!(Config::from_toml_str(&text).unwrap(), cfg);
}

#[test]
fn unknown_keys_survive_a_round_trip() {
    let text = r#"
future_top_level = "keep me"

[ui]
density = "compact"
ui_future = 7

[keys]
summarize = "g s"

[sync]
sync_future = ["a", "b"]

[accounts.personal]
email = "ada@example.com"
account_future = { nested = true }

[accounts.personal.imap]
host = "imap.example.com"
imap_future = "kept"

[saved_searches.needs-reply]
query = "is:unread"
filter_future = 1
"#;
    let cfg = Config::from_toml_str(text).unwrap();
    let out = cfg.to_toml_string().unwrap();

    for needle in [
        "future_top_level",
        "keep me",
        "ui_future",
        "summarize",
        "sync_future",
        "account_future",
        "imap_future",
        "filter_future",
    ] {
        assert!(out.contains(needle), "lost {needle} in:\n{out}");
    }
    assert_eq!(
        Config::from_toml_str(&out).unwrap(),
        cfg,
        "a second round trip must be stable"
    );
}

#[test]
fn loads_from_a_real_file_and_saves_back() {
    let dir = std::env::temp_dir().join(format!("postio-config-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(&path, ICLOUD).unwrap();

    let cfg = Config::load_from_path(&path).unwrap();
    let out = cfg.to_toml_string().unwrap();
    assert!(
        out.contains("[accounts.personal]"),
        "a retired section must still survive the round trip: {out}"
    );

    let reread = Config::from_toml_str(&cfg.to_toml_string().unwrap()).unwrap();
    assert_eq!(reread, cfg);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_default_path_is_the_xdg_one() {
    use postio_config::paths::Platform;

    let dir = postio_config::paths::config_dir_from(
        |k| match k {
            "XDG_CONFIG_HOME" => Some("/home/x/.conf".into()),
            _ => None,
        },
        Platform::Freedesktop,
    )
    .unwrap();
    assert_eq!(dir, Path::new("/home/x/.conf/postio"));

    let dir = postio_config::paths::config_dir_from(
        |k| match k {
            "HOME" => Some("/home/x".into()),
            _ => None,
        },
        Platform::Freedesktop,
    )
    .unwrap();
    assert_eq!(dir, Path::new("/home/x/.config/postio"));

    assert!(postio_config::paths::config_dir_from(|_| None, Platform::Freedesktop).is_err());
}

#[test]
fn parses_a_mailbox_role_mapping() {
    let cfg = Config::from_toml_str(
        r#"
        [mailboxes]
        archive = "Vecchia Posta"
        trash = "Cestino"
        "#,
    )
    .unwrap();

    assert_eq!(
        cfg.mailboxes.get("archive").map(String::as_str),
        Some("Vecchia Posta")
    );
    assert_eq!(
        cfg.mailboxes.get("trash").map(String::as_str),
        Some("Cestino")
    );
}

#[test]
fn a_mailbox_mapping_becomes_role_overrides() {
    let cfg = Config::from_toml_str(
        r#"
        [mailboxes]
        archive = "Vecchia Posta"
        "#,
    )
    .unwrap();

    let overrides = cfg.role_overrides();
    assert_eq!(
        overrides.role_for("Vecchia Posta"),
        Some(postio_model::MailboxRole::Archive)
    );
    assert_eq!(overrides.role_for("Cestino"), None);
}

#[test]
fn no_mailboxes_section_means_no_overrides() {
    let cfg = Config::from_toml_str("").unwrap();
    assert!(
        cfg.role_overrides().is_empty(),
        "an account that never writes [mailboxes] must resolve exactly as before"
    );
}

#[test]
fn an_unparseable_role_is_dropped_rather_than_guessed() {
    let cfg = Config::from_toml_str(
        r#"
        [mailboxes]
        archiv = "Vecchia Posta"
        "#,
    )
    .unwrap();
    assert!(cfg.role_overrides().is_empty());
}

#[test]
fn a_digest_rule_says_when_it_comes_due() {
    use jiff::civil::{Time, Weekday};
    use postio_config::Due;

    let config = postio_config::Config::from_toml_str(
        r#"[[focus.digests]]
name    = "Newsletters"
match   = ["from:news@localfirst.example", "from:editor@ledger.example"]
cadence = "weekly"
day     = "saturday"
at      = "16:00"

[[focus.digests]]
name    = "Morning"
match   = ["from:alerts@example.org"]
cadence = "daily"
at      = "7:05"

[[focus.digests]]
name    = "Statements"
match   = ["from:bank@example.net"]
cadence = "monthly"
day     = 3
at      = "09:00"
"#,
    )
    .expect("parse");
    let rules = &config.focus.digests;
    assert_eq!(rules[0].name, "Newsletters");
    assert_eq!(
        rules[0].queries,
        ["from:news@localfirst.example", "from:editor@ledger.example"]
    );
    let at = |h, m| Time::new(h, m, 0, 0).expect("a time");
    assert_eq!(
        rules[0].due(),
        Ok(Due::Weekly {
            day: Weekday::Saturday,
            at: at(16, 0)
        })
    );
    assert_eq!(rules[1].due(), Ok(Due::Daily { at: at(7, 5) }));
    assert_eq!(
        rules[2].due(),
        Ok(Due::Monthly {
            day: 3,
            at: at(9, 0)
        })
    );
}

#[test]
fn focus_filtering_is_on_unless_turned_off() {
    let config = postio_config::Config::from_toml_str("").expect("parse");
    assert!(config.focus.filtering, "on when Focus first opens");
    assert!(config.focus.filter.never.is_empty());

    let config = postio_config::Config::from_toml_str(
        r#"[focus]
filtering = false

[focus.filter]
never = ["pinned@example.org", "@example.net"]
"#,
    )
    .expect("parse");
    assert!(!config.focus.filtering);
    assert_eq!(
        config.focus.filter.never,
        ["pinned@example.org", "@example.net"]
    );
}

#[test]
fn a_never_entry_names_an_address_or_a_whole_domain() {
    let config = postio_config::Config::from_toml_str(
        r#"[focus.filter]
never = ["Pinned@Example.org", "@lists.example.net", "not an address"]
"#,
    )
    .expect("parse");
    let never = |address: &str| {
        config
            .focus
            .filter
            .never_filters(&postio_model::EmailAddress::new(None::<&str>, address))
    };

    assert!(never("pinned@example.org"));
    assert!(never("PINNED@EXAMPLE.ORG"));
    assert!(!never("other@example.org"));
    assert!(never("news@lists.example.net"));
    assert!(never("News@LISTS.example.NET"));
    assert!(
        !never("news@example.net"),
        "the domain named, not its parent"
    );
    assert!(!never("news@a.lists.example.net"), "nor one under it");
    assert!(!never("not an address"));
}

#[test]
fn the_gnupg_keyring_is_off_until_turned_on() {
    let config = postio_config::Config::from_toml_str("").expect("an empty config parses");
    assert!(
        !config.signatures.gnupg_keyring,
        "reading ~/.gnupg is asked for, never assumed"
    );
    let on = postio_config::Config::from_toml_str("[signatures]\ngnupg_keyring = true\n")
        .expect("the switch parses");
    assert!(on.signatures.gnupg_keyring);
}

#[test]
fn turning_the_keyring_on_writes_one_key_and_keeps_the_rest_of_the_file() {
    let text = "# mine\n[ui]\ndensity = \"compact\"\n";
    let written = postio_config::signatures::set_gnupg_keyring(text, true)
        .expect("written")
        .expect("a change");
    assert!(
        written.starts_with("# mine\n[ui]\ndensity = \"compact\"\n"),
        "{written}"
    );
    assert!(
        postio_config::Config::from_toml_str(&written)
            .expect("parses")
            .signatures
            .gnupg_keyring
    );
    assert_eq!(
        postio_config::signatures::set_gnupg_keyring(&written, true).expect("read"),
        None,
        "already on"
    );
}

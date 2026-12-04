use postio_body::treatment::Treatment;
use std::path::{Path, PathBuf};

use postio_ui::allowlist::*;

#[test]
fn nobody_is_allowed_to_begin_with() {
    assert!(!AllowList::new().is_allowed("ada@example.com"));
}

#[test]
fn an_allowed_address_is_matched_however_it_is_capitalised() {
    let mut list = AllowList::new();
    list.allow("Ada@Example.com");
    assert!(list.is_allowed("ada@example.com"));
    assert!(list.is_allowed("  ADA@EXAMPLE.COM "));
}

#[test]
fn a_domain_grant_covers_the_addresses_under_it() {
    let mut list = AllowList::new();
    list.allow_domain("notices-3a7f@relay.example.net");
    assert!(list.is_allowed("notices-9c21@relay.example.net"));
    assert!(
        !list.is_allowed("someone@example.net"),
        "and not its parent"
    );
}

#[test]
fn a_domain_grant_does_not_reach_into_subdomains() {
    let mut list = AllowList::new();
    list.allow_domain("example.com");
    assert!(!list.is_allowed("someone@mail.example.com"));
}

#[test]
fn an_address_grant_does_not_leak_to_the_rest_of_the_domain() {
    let mut list = AllowList::new();
    list.allow("ada@example.com");
    assert!(!list.is_allowed("someone-else@example.com"));
}

#[test]
fn a_grant_survives_being_written_and_read_back() {
    let mut list = AllowList::new();
    list.allow("ada@example.com");
    list.allow_domain("relay.example.net");

    let read = AllowList::parse(&list.render());

    assert_eq!(read, list);
    assert!(read.is_allowed("ada@example.com"));
    assert!(read.is_allowed("anything@relay.example.net"));
}

#[test]
fn a_corrupt_file_allows_nobody_rather_than_everybody() {
    let list = AllowList::parse("this is not the file you are looking for\n\0\u{1}");
    assert!(list.is_empty());
    assert!(!list.is_allowed("ada@example.com"));
}

#[test]
fn a_line_before_any_heading_belongs_to_nothing() {
    let list = AllowList::parse("ada@example.com\n\n[domains]\nrelay.example.net\n");
    assert!(!list.is_allowed("ada@example.com"));
    assert!(list.is_allowed("someone@relay.example.net"));
}

#[test]
fn taking_a_grant_back_takes_it_back() {
    let mut list = AllowList::new();
    list.allow("ada@example.com");
    list.revoke("ada@example.com");
    assert!(!list.is_allowed("ada@example.com"));
}

#[test]
fn a_missing_file_is_an_empty_list_rather_than_an_error() {
    let list = AllowList::load_from(Path::new("/nowhere/at/all/allowed-senders.toml"));
    assert!(list.is_empty());
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("postio-allowlist-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("remote-images.ini")
}

#[test]
fn the_key_file_the_desktop_app_wrote_is_read_and_migrated() {
    let path = scratch("glib-written");
    std::fs::write(
        &path,
        "[AlwaysAllow]\nada@example.com=true\nbea@example.com=false\n",
    )
    .unwrap();

    let list = RemoteImageAllowList::load_from(&path);

    assert!(list.is_allowed("ada@example.com"));
    assert!(!list.is_allowed("bea@example.com"));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("[addresses]"), "not rewritten: {text:?}");
    assert!(RemoteImageAllowList::load_from(&path).is_allowed("ada@example.com"));
}

#[test]
fn a_list_already_in_the_shared_format_is_left_alone() {
    let path = scratch("already-shared");
    let mut list = RemoteImageAllowList::default();
    list.allow("ada@example.com");
    list.save_to(&path).unwrap();
    let before = std::fs::read_to_string(&path).unwrap();

    assert!(RemoteImageAllowList::load_from(&path).is_allowed("ada@example.com"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn an_allowed_sender_survives_a_round_trip_through_the_shell() {
    let path = scratch("round-trip");
    let mut list = RemoteImageAllowList::default();
    list.allow("ADA@example.com");
    list.save_to(&path).expect("the allow list should write");

    let reloaded = RemoteImageAllowList::load_from(&path);
    assert!(reloaded.is_allowed("  Ada@Example.com  "));
    assert!(!reloaded.is_allowed("tracker@shop.example.org"));
    assert_eq!(
        reloaded.senders().collect::<Vec<_>>(),
        vec!["ada@example.com"]
    );
}

#[test]
fn the_list_lives_beside_the_other_state_not_in_the_config() {
    let path = RemoteImageAllowList::path();
    assert!(
        path.ends_with("postio/remote-images.ini"),
        "{}",
        path.display()
    );
    assert!(!path.to_string_lossy().contains("/.config/"));
}
#[test]
fn a_senders_treatment_survives_a_round_trip_beside_their_images() {
    let path = scratch("treatment-round-trip");
    let mut list = RemoteImageAllowList::default();
    list.allow("ada@example.com");
    list.set_treatment(" News@Example.com ", Some(Treatment::Paper));
    list.set_treatment("bea@example.org", Some(Treatment::AppColours));
    list.save_to(&path).unwrap();

    let reloaded = RemoteImageAllowList::load_from(&path);
    assert!(
        reloaded.is_allowed("ada@example.com"),
        "the images were lost"
    );
    assert_eq!(
        reloaded.treatment_for("news@example.com"),
        Some(Treatment::Paper)
    );
    assert_eq!(
        reloaded.treatment_for("BEA@example.org"),
        Some(Treatment::AppColours)
    );
    assert_eq!(reloaded.treatment_for("ada@example.com"), None);
    assert!(
        !reloaded.is_allowed("news@example.com"),
        "choosing paper allowed the sender's images"
    );
}

#[test]
fn a_grant_changed_through_the_shell_keeps_the_treatments() {
    // A revoke through `AllowList` alone must not forget treatments.
    let path = scratch("treatment-kept-by-grants");
    let mut list = RemoteImageAllowList::default();
    list.set_treatment("news@example.com", Some(Treatment::Paper));
    list.save_to(&path).unwrap();

    let mut list = RemoteImageAllowList::load_from(&path);
    list.grants_mut().allow_domain("example.org");
    list.save_to(&path).unwrap();

    let reloaded = RemoteImageAllowList::load_from(&path);
    assert!(reloaded.is_allowed("bea@example.org"));
    assert_eq!(
        reloaded.treatment_for("news@example.com"),
        Some(Treatment::Paper)
    );
}

#[test]
fn forgetting_a_senders_treatment_leaves_the_rule_to_decide() {
    let path = scratch("treatment-forget");
    let mut list = RemoteImageAllowList::default();
    list.set_treatment("news@example.com", Some(Treatment::Paper));
    list.set_treatment("news@example.com", None);
    list.save_to(&path).unwrap();
    assert_eq!(
        RemoteImageAllowList::load_from(&path).treatment_for("news@example.com"),
        None
    );
}

#[test]
fn an_unknown_treatment_in_the_file_is_no_choice() {
    let path = scratch("treatment-unknown");
    std::fs::write(&path, "[Treatment]\nnews@example.com=sepia\n").unwrap();
    assert_eq!(
        RemoteImageAllowList::load_from(&path).treatment_for("news@example.com"),
        None
    );
}

#[test]
fn a_treatment_is_nobodys_grant() {
    // The section follows `[domains]`; an unaware reader would take its lines for domains.
    let list = AllowList::parse(
        "[addresses]\nada@example.com\n\n[domains]\nrelay.example.net\n\n\
         [Treatment]\nnews@example.com=paper\n",
    );
    assert!(list.is_allowed("ada@example.com"));
    assert!(!list.is_allowed("news@example.com"));
    assert_eq!(list.domains().count(), 1);
}

use std::time::SystemTime;

use std::time::Duration;

use postio_model::EmailAddress;
use postio_model::account::{Account, AuthMethod, Backend, OAuthConfig};
use postio_ui::account::*;

fn account(backend: Backend, auth: AuthMethod) -> Account {
    let mut account = Account::new(
        "Ada Lovelace",
        EmailAddress::new(Some("Ada Lovelace"), "ada@example.com"),
    );
    account.backend = backend;
    account.auth = auth;
    account
}

fn with_own_client(mut account: Account) -> Account {
    account.oauth = Some(OAuthConfig {
        client_id: "a-client-the-user-registered".to_owned(),
        token_url: "https://oauth.example.com/token".to_owned(),
        authorize_url: "https://oauth.example.com/authorize".to_owned(),
        scopes: "https://oauth.example.com/mail".to_owned(),
        refresh_token_lifetime_days: None,
    });
    account
}

fn noon() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

#[test]
fn a_badge_names_the_backend_and_how_it_signs_in() {
    assert_eq!(
        badge(&account(Backend::Imap, AuthMethod::Password)),
        "IMAP · password"
    );
    assert_eq!(
        badge(&account(Backend::Gmail, AuthMethod::OAuth2)),
        "Gmail · OAuth 2"
    );
    assert_eq!(
        badge(&account(Backend::Imap, AuthMethod::AppPassword)),
        "IMAP · app password"
    );
}

#[test]
fn a_local_maildir_reads_as_mail_that_is_already_here() {
    assert_eq!(
        badge(&account(
            Backend::Maildir {
                root: "/home/ada/mail".to_owned()
            },
            AuthMethod::Password
        )),
        "Local mail"
    );
}

#[test]
fn both_oauth_spellings_read_the_same_to_a_person() {
    assert_eq!(
        badge(&account(Backend::Imap, AuthMethod::XOAuth2)),
        badge(&account(Backend::Imap, AuthMethod::OAuth2))
    );
}

#[test]
fn a_token_whose_moment_has_passed_is_expired_and_says_what_to_do() {
    let standing = TokenStanding::of(Some(noon() - Duration::from_secs(60)), noon());
    assert_eq!(standing, TokenStanding::Expired);
    assert!(standing.is_expired());
    assert_eq!(
        standing.line().as_deref(),
        Some("token expired — re-authorization needed"),
        "the line has to name the repair: 'expired' alone is a dead end"
    );
}

#[test]
fn a_token_with_days_left_counts_the_whole_ones() {
    let standing = TokenStanding::of(
        Some(noon() + Duration::from_secs(41 * 24 * 60 * 60 + 3600)),
        noon(),
    );
    assert_eq!(standing, TokenStanding::Valid { days: 41 });
    assert_eq!(standing.line().as_deref(), Some("token valid 41d"));
    assert!(!standing.is_expired());
}

#[test]
fn a_token_good_for_hours_says_so_in_words_rather_than_zero_days() {
    let standing = TokenStanding::of(Some(noon() + Duration::from_secs(3 * 3600)), noon());
    assert_eq!(standing, TokenStanding::Valid { days: 0 });
    assert_eq!(
        standing.line().as_deref(),
        Some("token valid less than a day")
    );
    assert!(!standing.is_expired());
}

#[test]
fn nothing_on_file_puts_nothing_on_the_row() {
    let standing = TokenStanding::of(None, noon());
    assert_eq!(standing, TokenStanding::Unknown);
    assert_eq!(standing.line(), None);
    assert!(!standing.is_expired());
}

#[test]
fn an_account_that_signs_in_with_a_token_is_repaired_in_the_browser() {
    assert_eq!(
        repair(&with_own_client(account(
            Backend::Imap,
            AuthMethod::XOAuth2
        ))),
        Repair::Browser
    );
    assert_eq!(
        repair(&with_own_client(account(
            Backend::Gmail,
            AuthMethod::OAuth2
        ))),
        Repair::Browser
    );
}

#[test]
fn a_token_account_whose_credential_a_broker_owns_offers_no_repair_here() {
    // Broker-held grant: no client id to sign in with, so Reconnect would open a browser to
    // nowhere.
    assert_eq!(
        repair(&account(Backend::Imap, AuthMethod::XOAuth2)),
        Repair::Nothing
    );
}

#[test]
fn a_token_account_whose_client_id_is_blank_offers_no_repair_either() {
    // The offer must agree with `browser_sign_in_for`, which trims and refuses a blank
    // client id; `oauth.is_some()` is not enough.
    let mut blank = with_own_client(account(Backend::Imap, AuthMethod::XOAuth2));
    blank.oauth.as_mut().expect("an oauth row").client_id = "   ".to_owned();
    assert_eq!(repair(&blank), Repair::Nothing);
}

#[test]
fn an_account_that_signs_in_with_a_password_is_repaired_by_typing_one() {
    assert_eq!(
        repair(&account(Backend::Imap, AuthMethod::Password)),
        Repair::Password
    );
    assert_eq!(
        repair(&account(Backend::Imap, AuthMethod::AppPassword)),
        Repair::Password
    );
}

#[test]
fn a_local_mail_store_has_no_credential_to_repair() {
    assert_eq!(
        repair(&account(
            Backend::Maildir {
                root: "/home/ada/mail".to_owned()
            },
            AuthMethod::Password
        )),
        Repair::Nothing
    );
}

#[test]
fn every_broken_credential_gets_a_reason_and_a_button_by_its_route() {
    let refused = offer(Repair::Password, false, Some(Trouble::Rejected), false)
        .expect("a refused password is something to repair");
    assert_eq!(
        refused.reason,
        "The server refused this account's password."
    );
    assert_eq!(refused.button, Some("New password…"));

    let missing = offer(Repair::Browser, false, Some(Trouble::Missing), false)
        .expect("a missing credential is something to repair");
    assert_eq!(
        missing.reason,
        "This account has no sign-in in your keyring yet."
    );
    assert_eq!(missing.button, Some("Reconnect"));

    let expired = offer(Repair::Browser, true, None, false).expect("an expiry is trouble");
    assert_eq!(expired.reason, "This account's sign-in has expired.");
}

#[test]
fn an_expiry_outranks_what_a_test_found_and_nothing_found_offers_nothing() {
    assert_eq!(
        offer(Repair::Browser, true, Some(Trouble::Rejected), false).map(|offer| offer.reason),
        Some("This account's sign-in has expired.".to_owned())
    );
    assert_eq!(offer(Repair::Password, false, None, false), None);
}

#[test]
fn a_credential_nothing_here_can_mend_is_said_but_offers_no_button() {
    let broker = offer(Repair::Nothing, false, Some(Trouble::Rejected), false)
        .expect("the trouble is still said");
    assert_eq!(
        broker.reason,
        "The server refused this account's credential."
    );
    assert_eq!(broker.button, None);
}

#[test]
fn the_button_says_what_it_is_doing_while_it_runs() {
    assert_eq!(
        offer(Repair::Password, false, Some(Trouble::Rejected), true)
            .and_then(|offer| offer.button),
        Some("Saving…")
    );
    assert_eq!(
        offer(Repair::Browser, true, None, true).and_then(|offer| offer.button),
        Some("Signing in…")
    );
}

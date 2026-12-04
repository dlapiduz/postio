use crate::search_support::asks;
use postio_client::protocol::FocusCounts;
use postio_config::FocusConfig;
use postio_config::paths::Platform;
use postio_core::{CommandId, ConnectionState, Event, FailureReason};
use postio_focus::{
    AccountsRead, BannerButton, BannerView, Effect, FocusController, Input, Intent, NoRows, Opened,
    PageAnswer, Policy, Reply, Request,
};
use postio_model::{AccountId, FocusScope, ListScope, MailboxId};
use postio_ui::focus_state::{self, AccountFacts, Banner, EmptyInbox, EmptyPlace};

const INBOX: ListScope = ListScope::Focus(FocusScope::Inbox);
const ADA: AccountId = AccountId::new(1);

fn at() -> jiff::ZonedDateTime {
    jiff::civil::datetime(2026, 9, 29, 9, 30, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap()
}

fn focus() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    focus.handle(Input::Clock(Some(at())));
    focus
}

fn ada() -> AccountFacts {
    AccountFacts {
        id: ADA,
        server: "imap.example.com".to_owned(),
        address: "ada@example.com".to_owned(),
        name: "Ada".to_owned(),
    }
}

fn connection(state: ConnectionState) -> Input {
    Input::Event(Event::ConnectionChanged {
        account: ADA,
        state,
    })
}

fn progress(done: u32, total: u32) -> Input {
    Input::Event(Event::SyncProgress {
        account: ADA,
        done,
        total,
    })
}

fn banners(effects: &[Effect]) -> Vec<Option<BannerView>> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Show(Intent::Banner(banner)) => Some(banner.clone()),
            _ => None,
        })
        .collect()
}

fn labels(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Show(Intent::SyncLabel(label)) => Some(label.text.clone()),
            _ => None,
        })
        .collect()
}

fn empties(effects: &[Effect]) -> Vec<Option<EmptyInbox>> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Show(Intent::Empty(page)) => Some(page.clone()),
            _ => None,
        })
        .collect()
}

fn key(focus: &FocusController, command: CommandId) -> Option<String> {
    postio_ui::hints::key(focus.keymap(), command)
}

fn counted(focus: &mut FocusController, conversations: u32, filtered_today: u32) -> Vec<Effect> {
    let Effect::Ask(ticket, Request::FocusCounts) = focus.refresh_counts() else {
        panic!("refreshing asks for the counts");
    };
    focus.handle(Input::Reply(
        ticket,
        Reply::FocusCounts(Ok(FocusCounts {
            conversations,
            filtered_today,
            ..FocusCounts::default()
        })),
    ))
}

fn read_accounts(
    focus: &mut FocusController,
    effects: &[Effect],
    last_synced: Option<jiff::Timestamp>,
) -> Vec<Effect> {
    let Some((ticket, _)) = asks(effects)
        .into_iter()
        .find(|(_, request)| *request == Request::Accounts)
    else {
        panic!("the accounts are asked about");
    };
    focus.handle(Input::Reply(
        ticket,
        Reply::Accounts(Ok(AccountsRead {
            facts: vec![ada()],
            last_synced,
        })),
    ))
}

#[test]
fn offline_says_so_in_the_banner_and_the_label() {
    let mut focus = focus();
    // A tracker starts out Offline, so a first report of Offline changes
    // nothing in it; it is still news, the first word about the account.
    let effects = focus.handle(connection(ConnectionState::Offline));
    assert_eq!(
        banners(&effects),
        vec![Some(BannerView {
            heading: Banner::Offline.heading(),
            sentence: Banner::Offline.sentence(),
            button: Some(BannerButton {
                label: "Retry now".to_owned(),
                command: CommandId::Refresh,
                key: key(&focus, CommandId::Refresh),
            }),
            progress: None,
            error: false,
            account: None,
        })]
    );
    assert_eq!(labels(&effects), vec!["Offline".to_owned()]);
}

#[test]
fn a_first_sync_shows_how_far_it_has_come() {
    let mut focus = focus();
    let _ = focus.handle(connection(ConnectionState::Online));
    let effects = focus.handle(progress(1200, 8400));
    let first = Banner::FirstSync {
        done: 1200,
        total: 8400,
    };
    assert_eq!(
        banners(&effects),
        vec![Some(BannerView {
            heading: first.heading(),
            sentence: first.sentence(),
            button: None,
            progress: Some((1200, 8400)),
            error: false,
            account: None,
        })]
    );
    assert_eq!(labels(&effects), vec![focus_state::syncing(1200, 8400)]);
}

#[test]
fn a_finished_pass_says_when_mail_last_synced() {
    let mut focus = focus();
    let _ = focus.handle(connection(ConnectionState::Online));
    let _ = focus.handle(progress(10, 8400));
    let effects = focus.handle(progress(8400, 8400));
    assert_eq!(banners(&effects), vec![None], "the first sync is over");
    assert_eq!(
        labels(&effects),
        vec!["Synced 09:30".to_owned()],
        "the controller's clock is when it finished"
    );
}

#[test]
fn backfill_is_mail_still_arriving() {
    let mut focus = focus();
    let _ = focus.handle(connection(ConnectionState::Online));
    let _ = focus.handle(progress(10, 10));
    let effects = focus.handle(Input::Event(Event::BackfillProgress {
        account: ADA,
        done: 20,
        total: 50,
        footprint: None,
    }));
    assert_eq!(labels(&effects), vec![focus_state::syncing(20, 50)]);
    assert!(
        banners(&effects).is_empty(),
        "the banner did not change, so it is not drawn again"
    );
}

#[test]
fn the_same_news_twice_draws_nothing_again() {
    let mut focus = focus();
    let _ = focus.handle(connection(ConnectionState::Offline));
    let effects = focus.handle(connection(ConnectionState::Offline));
    assert!(banners(&effects).is_empty());
    assert!(labels(&effects).is_empty());
}

#[test]
fn the_first_word_about_an_account_asks_who_it_is() {
    let mut focus = focus();
    let effects = focus.handle(connection(ConnectionState::Connecting));
    assert_eq!(
        asks(&effects)
            .into_iter()
            .map(|(_, request)| request)
            .collect::<Vec<_>>(),
        vec![Request::Accounts]
    );
    let effects = focus.handle(connection(ConnectionState::Online));
    assert!(
        asks(&effects).is_empty(),
        "an account asked about is not asked about again"
    );
}

#[test]
fn a_refused_password_offers_to_update_it() {
    let mut focus = focus();
    let effects = focus.handle(connection(ConnectionState::Failing {
        reason: FailureReason::Auth,
    }));
    assert_eq!(labels(&effects), vec!["Sync failed".to_owned()]);
    let (ticket, _) = asks(&effects).pop().expect("who the account is");
    focus.invalidate();
    let effects = focus.handle(Input::Reply(
        ticket,
        Reply::Accounts(Ok(AccountsRead {
            facts: vec![ada()],
            last_synced: None,
        })),
    ));
    let refused = Banner::SignIn {
        server: "imap.example.com".to_owned(),
        address: "ada@example.com".to_owned(),
        missing: false,
    };
    assert_eq!(
        banners(&effects),
        vec![Some(BannerView {
            heading: "Can't sign in to imap.example.com".to_owned(),
            sentence: refused.sentence(),
            button: Some(BannerButton {
                label: "Update password\u{2026}".to_owned(),
                command: CommandId::UpdateCredential,
                // `update_credential`'s `c` is the settings window's
                // accounts list's; over the list `c` composes, so the
                // banner names no key rather than one that does something
                // else.
                key: None,
            }),
            progress: None,
            error: true,
            account: Some(ADA),
        })]
    );
}

fn skeletons(effects: &[Effect]) -> Vec<bool> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Show(Intent::Skeleton(shown)) => Some(*shown),
            _ => None,
        })
        .collect()
}

fn just_added_with_no_rows_yet(focus: &mut FocusController) -> Vec<Effect> {
    let _ = focus.open(INBOX);
    let effects = counted(focus, 0, 0);
    assert!(
        empties(&effects).is_empty() && skeletons(&effects).is_empty(),
        "nothing is drawn before it is known whether mail ever synced"
    );
    let effects = read_accounts(focus, &effects, None);
    assert!(
        skeletons(&effects).is_empty(),
        "no pass is running yet: {effects:?}"
    );
    let _ = focus.handle(connection(ConnectionState::Online));
    focus.handle(progress(40, 8400))
}

#[test]
fn a_first_sync_with_no_rows_yet_draws_skeleton_rows_under_its_banner() {
    let mut focus = focus();
    let effects = just_added_with_no_rows_yet(&mut focus);
    assert_eq!(skeletons(&effects), vec![true]);
    assert!(
        banners(&effects)
            .iter()
            .flatten()
            .any(|banner| banner.progress == Some((40, 8400))),
        "the First sync banner says what is loading: {effects:?}"
    );
    let effects = focus.handle(progress(80, 8400));
    assert_eq!(skeletons(&effects), Vec::<bool>::new(), "said once");
}

#[test]
fn the_waiting_page_gives_way_to_the_skeleton_last() {
    let mut focus = focus();
    let _ = focus.open(INBOX);
    let effects = counted(&mut focus, 0, 0);
    let _ = read_accounts(&mut focus, &effects, None);
    let _ = focus.handle(connection(ConnectionState::Online));
    let effects = focus.handle(progress(0, 8400));
    let said: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Show(intent @ (Intent::Skeleton(_) | Intent::Empty(_))) => Some(intent.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(said, vec![Intent::Empty(None), Intent::Skeleton(true)]);
}

#[test]
fn a_store_never_synced_with_no_pass_running_draws_no_skeleton() {
    let mut focus = focus();
    let _ = focus.open(INBOX);
    let effects = counted(&mut focus, 0, 0);
    let effects = read_accounts(&mut focus, &effects, None);
    assert_eq!(skeletons(&effects), Vec::<bool>::new());
    assert_eq!(empties(&effects).len(), 1, "the waiting page says why");
}

#[test]
fn the_skeleton_gives_way_when_the_first_rows_land() {
    let mut focus = focus();
    let _ = just_added_with_no_rows_yet(&mut focus);
    let effects = counted(&mut focus, 12, 0);
    assert_eq!(skeletons(&effects), vec![false]);
    assert_eq!(empties(&effects), Vec::<Option<EmptyInbox>>::new());
}

#[test]
fn a_first_sync_backing_off_for_a_rate_limit_keeps_the_skeleton() {
    let mut focus = focus();
    let _ = just_added_with_no_rows_yet(&mut focus);
    let effects = focus.handle(connection(ConnectionState::Connecting));
    assert_eq!(skeletons(&effects), Vec::<bool>::new());
    assert_eq!(empties(&effects), Vec::<Option<EmptyInbox>>::new());
}

#[test]
fn a_first_sync_that_fails_trades_the_skeleton_for_the_failure_page() {
    let mut focus = focus();
    let _ = just_added_with_no_rows_yet(&mut focus);
    let effects = focus.handle(connection(ConnectionState::Failing {
        reason: FailureReason::Config,
    }));
    assert_eq!(skeletons(&effects), vec![false]);
    let page = empties(&effects)
        .pop()
        .flatten()
        .expect("the failure is said");
    assert_eq!(page.heading, "Your inbox hasn't synced yet");
}

#[test]
fn an_ordinary_start_never_draws_the_skeleton() {
    let mut focus = focus();
    let _ = focus.open(INBOX);
    let effects = counted(&mut focus, 0, 0);
    let mut drawn = skeletons(&effects);
    let effects = read_accounts(&mut focus, &effects, Some(at().timestamp()));
    drawn.extend(skeletons(&effects));
    let effects = focus.handle(progress(3, 10));
    drawn.extend(skeletons(&effects));
    assert!(
        !drawn.contains(&true),
        "a store a past pass filled is never a first sync (#1114)"
    );
}

#[test]
fn an_empty_inbox_after_a_pass_offers_only_what_exists() {
    let mut focus = focus();
    let _ = focus.handle(Input::Config(FocusConfig {
        filtering: false,
        ..FocusConfig::default()
    }));
    let _ = focus.open(INBOX);
    let _ = focus.handle(connection(ConnectionState::Online));
    let _ = focus.handle(progress(5, 5));
    let effects = counted(&mut focus, 0, 3);
    let page = empties(&effects)
        .pop()
        .flatten()
        .expect("the inbox says it is empty");
    assert_eq!(page.heading, "Inbox is empty");
    assert_eq!(
        page.shortcuts
            .iter()
            .map(|(_, _, command)| *command)
            .collect::<Vec<_>>(),
        vec![CommandId::GoToArchive, CommandId::Compose],
        "with filtering off, Filtered is not offered"
    );
    let effects = focus.handle(Input::Config(FocusConfig {
        filtering: true,
        ..FocusConfig::default()
    }));
    let page = empties(&effects)
        .pop()
        .flatten()
        .expect("the page again, with Filtered");
    assert_eq!(
        page.shortcuts
            .iter()
            .map(|(_, words, command)| (words.as_str(), *command))
            .collect::<Vec<_>>(),
        vec![
            ("3 filtered today", CommandId::GoToFiltered),
            ("archive", CommandId::GoToArchive),
            ("compose", CommandId::Compose),
        ]
    );
}

#[test]
fn an_empty_inbox_a_past_pass_left_says_it_is_empty_without_sync_news() {
    // A store an earlier run synced, opened while sync has said nothing yet
    // (or never will, as in the demo): no rows is not "Syncing".
    let mut focus = focus();
    let _ = focus.open(INBOX);
    let effects = counted(&mut focus, 0, 186);
    for page in empties(&effects).into_iter().flatten() {
        assert_ne!(
            page.heading, "Syncing your inbox\u{2026}",
            "nothing has said the inbox is syncing"
        );
    }
    assert_eq!(
        asks(&effects)
            .iter()
            .filter(|(_, request)| *request == Request::Accounts)
            .count(),
        1,
        "an empty inbox asks when mail last synced"
    );
    let effects = read_accounts(&mut focus, &effects, Some(at().timestamp()));
    let page = empties(&effects)
        .pop()
        .flatten()
        .expect("the inbox says it is empty");
    assert_eq!(page.heading, "Inbox is empty");
    assert_eq!(
        page.shortcuts
            .iter()
            .map(|(_, words, command)| (words.as_str(), *command))
            .collect::<Vec<_>>(),
        vec![
            ("186 filtered today", CommandId::GoToFiltered),
            ("archive", CommandId::GoToArchive),
            ("compose", CommandId::Compose),
        ],
        "screen 16: Filtered, Archive and Compose"
    );
    assert!(
        asks(&counted(&mut focus, 0, 186))
            .iter()
            .all(|(_, request)| *request != Request::Accounts),
        "the accounts are read once"
    );
}

#[test]
fn an_inbox_with_mail_shows_the_list() {
    let mut focus = focus();
    let _ = focus.open(INBOX);
    assert!(
        empties(&counted(&mut focus, 4, 0)).is_empty(),
        "the list is what is drawn until something says otherwise"
    );
    let effects = counted(&mut focus, 0, 0);
    let synced = Some(at().timestamp());
    assert_eq!(
        empties(&read_accounts(&mut focus, &effects, synced)).len(),
        1
    );
    assert_eq!(
        empties(&counted(&mut focus, 1, 0)),
        vec![None],
        "mail arrived: the list again"
    );
    assert!(
        empties(&counted(&mut focus, 5, 0)).is_empty(),
        "still the list: nothing to draw again"
    );
}

#[test]
fn an_empty_place_says_why() {
    let mut focus = focus();
    let effects = focus.handle(Input::Command(CommandId::GoToSnoozed));
    let snoozed = ListScope::Focus(FocusScope::Snoozed);
    let (ticket, _) = asks(&effects).pop().expect("the view is counted");
    let _ = focus.handle(Input::Reply(
        ticket,
        Reply::Opened(Opened {
            scope: snoozed,
            accounts: vec![ADA],
            folders: vec![(MailboxId::new(1), true)],
            total: Ok(0),
            surfaced: None,
        }),
    ));
    let (ticket, request) = asks(&focus.page_wanted(0, 1))
        .pop()
        .expect("the first page");
    let Request::Page {
        page,
        stamp,
        start,
        count,
        ..
    } = request
    else {
        panic!("a page: {request:?}");
    };
    let _ = focus.handle(Input::Reply(
        ticket,
        Reply::Page {
            page,
            stamp,
            start,
            count,
            answer: Ok(PageAnswer::Threads {
                total: 0,
                rows: Vec::new(),
                labels: Vec::new(),
            }),
        },
    ));
    let effects = focus.landed(&NoRows, true);
    let keymap = focus.keymap().clone();
    assert_eq!(
        empties(&effects),
        vec![Some(focus_state::empty_place(
            &EmptyPlace::Snoozed,
            &keymap
        ))]
    ); // No row is under the cursor, so the footer names none and offers no
    // verb on one: the row of the place left behind is not here (#2195).
    let footers: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Show(Intent::Footer(footer)) => Some(footer.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(footers, vec![postio_ui::scope::FooterView::default()]);
}

#[test]
fn a_first_sync_the_server_slows_says_why_only_past_the_threshold() {
    let mut focus = focus();
    let first = focus.handle(connection(ConnectionState::Online));
    let _ = read_accounts(&mut focus, &first, None);
    let _ = focus.handle(progress(40, 8400));
    let _ = focus.handle(connection(ConnectionState::Connecting));
    let effects = focus.handle(Input::Event(Event::SyncThrottled {
        account: ADA,
        since: at().timestamp(),
    }));
    assert!(
        !banners(&effects)
            .iter()
            .flatten()
            .any(|banner| banner.heading == "First sync is waiting"),
        "a short wait says nothing: {effects:?}"
    );

    let later = at() + jiff::SignedDuration::from_mins(3);
    let _ = focus.handle(Input::Clock(Some(later.clone())));
    let effects = focus.handle(Input::ClockTick(later));
    let said = banners(&effects)
        .into_iter()
        .flatten()
        .next()
        .expect("past the threshold the banner says why");
    assert_eq!(said.heading, "First sync is waiting");
    assert!(
        said.sentence.contains("imap.example.com"),
        "{}",
        said.sentence
    );
    assert_eq!(said.button, None);
}

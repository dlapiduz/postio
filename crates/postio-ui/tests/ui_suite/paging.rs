use postio_core::Event;
use postio_model::ListScope;
use postio_model::ids::{AccountId, MailboxId, MessageId};
use postio_ui::list::PAGE_SIZE;

#[test]
fn a_folder_is_an_inbox_only_when_it_was_named_one() {
    let mut paging = Paging::default();
    let (inbox, travel, unknown) = (MailboxId::new(1), MailboxId::new(2), MailboxId::new(3));
    paging.set_folders([(inbox, true), (travel, false)]);
    assert!(paging.is_inbox(inbox));
    assert!(!paging.is_inbox(travel));
    assert!(
        !paging.is_inbox(unknown),
        "an unplaced folder is not assumed an inbox"
    );
}

use postio_ui::paging::*;

fn ids(range: std::ops::Range<i64>) -> Vec<MessageId> {
    range.map(MessageId::new).collect()
}

const ACCOUNT: AccountId = AccountId::new(1);
const INBOX: MailboxId = MailboxId::new(10);
const ARCHIVE: MailboxId = MailboxId::new(11);

fn inbox() -> Paging {
    let mut paging = Paging::default();
    paging.open(ListScope::Mailbox(INBOX));
    paging
}

#[test]
fn a_name_change_repaints_what_is_on_screen_and_nothing_else() {
    let names = Event::ContactsChanged {
        names_changed: true,
    };
    let quiet = Event::ContactsChanged {
        names_changed: false,
    };
    assert_eq!(inbox().plan(&names), Plan::Repaint);
    assert_eq!(inbox().plan(&quiet), Plan::Ignore);
    assert_eq!(
        Paging::default().plan(&names),
        Plan::Ignore,
        "a list showing nothing has nothing to repaint"
    );
}

fn new_mail(mailbox: MailboxId, count: i64) -> Event {
    Event::NewMail {
        account: ACCOUNT,
        mailbox,
        messages: ids(100..100 + count),
    }
}

fn changed(messages: Vec<MessageId>) -> Event {
    Event::MessagesChanged {
        account: ACCOUNT,
        messages,
    }
}

fn removed(mailbox: MailboxId) -> Event {
    Event::MessagesRemoved {
        account: ACCOUNT,
        mailbox,
        messages: ids(1..3),
    }
}

fn list_changed(mailbox: MailboxId) -> Event {
    Event::MessageListChanged {
        account: ACCOUNT,
        mailbox,
    }
}

#[test]
fn a_page_of_a_scope_is_an_offset_read_of_it() {
    assert_eq!(
        inbox().fetch_for(2),
        Some(Fetch::Scope(PageRequest {
            scope: ListScope::Mailbox(INBOX),
            page: 2,
            offset: 2 * PAGE_SIZE,
            limit: PAGE_SIZE,
        }))
    );
}

#[test]
fn nothing_open_has_nothing_to_read() {
    assert_eq!(Paging::default().fetch_for(0), None);
}

#[test]
fn a_smart_folder_is_not_a_mailbox() {
    let mut paging = Paging::default();
    paging.open(ListScope::Flagged(ACCOUNT));
    assert_eq!(paging.scope(), Some(ListScope::Flagged(ACCOUNT)));
    assert_eq!(paging.mailbox(), None);
}

#[test]
fn unified_ignores_a_folder_it_has_been_told_is_not_an_inbox() {
    // #1692: Unified is the inboxes. A folder the list was never told about still reloads: a
    // reload cannot leave a row behind and an ignore can.
    let mut paging = Paging::default();
    paging.open(ListScope::Unified);
    assert_eq!(
        paging.plan(&new_mail(ARCHIVE, 2)),
        Plan::Reload,
        "not told yet"
    );

    paging.set_folders([(INBOX, true), (ARCHIVE, false)]);
    assert_eq!(paging.plan(&new_mail(ARCHIVE, 2)), Plan::Ignore);
    assert_eq!(paging.plan(&list_changed(ARCHIVE)), Plan::Ignore);
    assert_eq!(paging.plan(&removed(ARCHIVE)), Plan::Ignore);
    assert_eq!(paging.plan(&new_mail(INBOX, 2)), Plan::Reload);
    assert_eq!(paging.plan(&removed(INBOX)), Plan::Reload);
    assert_eq!(
        paging.plan(&new_mail(MailboxId::new(12), 1)),
        Plan::Reload,
        "a folder it cannot place"
    );
}

#[test]
fn mail_landing_in_the_open_mailbox_is_inserted_at_the_top() {
    assert_eq!(inbox().plan(&new_mail(INBOX, 3)), Plan::InsertAtTop(3));
}

#[test]
fn mail_landing_elsewhere_is_ignored() {
    assert_eq!(inbox().plan(&new_mail(ARCHIVE, 3)), Plan::Ignore);
}

#[test]
fn changed_messages_refetch_the_pages_holding_them() {
    let event = changed(ids(5..8));
    assert_eq!(inbox().plan(&event), Plan::Refetch(&ids(5..8)));
}

#[test]
fn rows_leaving_the_open_mailbox_reload_it() {
    assert_eq!(inbox().plan(&removed(INBOX)), Plan::Reload);
    assert_eq!(inbox().plan(&removed(ARCHIVE)), Plan::Ignore);
}

#[test]
fn a_resync_of_the_open_mailbox_reloads_it() {
    assert_eq!(inbox().plan(&list_changed(INBOX)), Plan::Reload);
    assert_eq!(inbox().plan(&list_changed(ARCHIVE)), Plan::Ignore);
}

#[test]
fn a_flagged_view_reloads_on_a_flag_change_because_the_flag_is_its_membership() {
    let mut paging = Paging::default();
    paging.open(ListScope::Flagged(ACCOUNT));
    assert_eq!(paging.plan(&changed(ids(5..8))), Plan::Reload);
    assert_eq!(
        paging.plan(&new_mail(INBOX, 3)),
        Plan::Ignore,
        "a delivery is neither flagged nor snoozed"
    );
    assert_eq!(paging.plan(&removed(INBOX)), Plan::Reload);
}

#[test]
fn nothing_open_ignores_everything() {
    let paging = Paging::default();
    assert_eq!(paging.plan(&new_mail(INBOX, 3)), Plan::Ignore);
    assert_eq!(paging.plan(&changed(ids(1..2))), Plan::Ignore);
    assert_eq!(paging.plan(&list_changed(INBOX)), Plan::Ignore);
}

#[test]
fn events_the_list_is_not_about_are_ignored() {
    assert_eq!(
        inbox().plan(&Event::Error {
            message: "nothing to do with the list".to_owned(),
            account: None,
        }),
        Plan::Ignore
    );
}

#[test]
fn a_failed_page_is_asked_for_again_a_bounded_number_of_times() {
    let mut paging = inbox();
    assert!(paging.retry(2));
    assert!(paging.retry(2));
    assert!(paging.retry(2));
    assert!(!paging.retry(2), "out of attempts: now it is worth saying");
    assert!(paging.retry(3), "another page's attempts are its own");
}

#[test]
fn opening_another_scope_forgets_the_failed_pages() {
    let mut paging = inbox();
    for _ in 0..3 {
        paging.retry(2);
    }
    paging.open(ListScope::Mailbox(ARCHIVE));
    assert!(
        paging.retry(2),
        "page 2 of the folder just left is not page 2 of this one"
    );
}

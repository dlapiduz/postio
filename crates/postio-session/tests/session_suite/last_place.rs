use postio_model::{FocusScope, Label, LastPlace, ListScope, Resumed};
use postio_session::last_place::{last_place, set_last_place};
use postio_storage::repository::{AccountRepository, LabelRepository, MailboxRepository};
use postio_storage::test_support;

#[tokio::test]
async fn nothing_kept_reads_as_nothing() {
    let database = test_support::memory().await;
    assert_eq!(last_place(&database).await.unwrap(), None);
}

#[tokio::test]
async fn a_kept_folder_comes_back_with_its_name_until_it_is_deleted() {
    let database = test_support::memory().await;
    let connection = database.connect().await.unwrap();
    let account = test_support::account(&connection).await;
    let receipts = test_support::mailbox(&connection, &account, "Receipts").await;
    let kept = ListScope::Mailbox(receipts.id);

    set_last_place(&database, LastPlace::Scope(kept))
        .await
        .unwrap();
    assert_eq!(
        last_place(&database).await.unwrap(),
        Some(Resumed::Scope {
            scope: kept,
            name: "Receipts".to_owned()
        })
    );

    MailboxRepository::new(&connection)
        .delete(receipts.id)
        .await
        .unwrap();
    assert_eq!(last_place(&database).await.unwrap(), None);
}

#[tokio::test]
async fn a_kept_label_comes_back_by_id_until_it_is_deleted() {
    let database = test_support::memory().await;
    let connection = database.connect().await.unwrap();
    let account = test_support::account(&connection).await;
    let mut travel = Label::new(account.id, "Travel");
    let id = LabelRepository::new(&connection)
        .create(&mut travel)
        .await
        .unwrap();

    set_last_place(&database, LastPlace::Label(id))
        .await
        .unwrap();
    assert_eq!(
        last_place(&database).await.unwrap(),
        Some(Resumed::Label {
            id,
            name: "Travel".to_owned()
        })
    );

    LabelRepository::new(&connection).delete(id).await.unwrap();
    assert_eq!(last_place(&database).await.unwrap(), None);
}

#[tokio::test]
async fn another_account_s_outbox_is_gone_with_the_account() {
    let database = test_support::memory().await;
    let connection = database.connect().await.unwrap();
    let account = test_support::account(&connection).await;
    let outbox = ListScope::Outbox(account.id);

    set_last_place(&database, LastPlace::Scope(outbox))
        .await
        .unwrap();
    assert!(matches!(
        last_place(&database).await.unwrap(),
        Some(Resumed::Scope { scope, .. }) if scope == outbox
    ));

    AccountRepository::new(&connection)
        .delete(account.id)
        .await
        .unwrap();
    assert_eq!(last_place(&database).await.unwrap(), None);
}

#[tokio::test]
async fn a_saved_search_is_handed_on_for_the_controller_to_check() {
    let database = test_support::memory().await;
    set_last_place(&database, LastPlace::SavedSearch("ada".to_owned()))
        .await
        .unwrap();
    assert_eq!(
        last_place(&database).await.unwrap(),
        Some(Resumed::SavedSearch("ada".to_owned()))
    );
}

#[tokio::test]
async fn a_focus_view_is_named_as_the_bar_names_it() {
    let database = test_support::memory().await;
    set_last_place(
        &database,
        LastPlace::Scope(ListScope::Focus(FocusScope::Flagged)),
    )
    .await
    .unwrap();
    assert_eq!(
        last_place(&database).await.unwrap(),
        Some(Resumed::Scope {
            scope: ListScope::Focus(FocusScope::Flagged),
            name: "Flagged".to_owned()
        })
    );
}

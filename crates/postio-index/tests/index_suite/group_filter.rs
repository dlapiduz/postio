use super::executor::at;

use postio_index::{SearchRequest, search};
use postio_model::{AccountScope, EmailAddress, Message};
use postio_search::facets::Scope;
use postio_search::parse;
use postio_storage::Connection;
use postio_storage::repository::{ContactGroupRepository, ContactRepository, MessageRepository};
use postio_storage::test_support;

struct World {
    _database: postio_storage::Store,
    connection: postio_storage::Checkout,
    from_member: Message,
    to_member: Message,
    from_second_address: Message,
    unrelated: Message,
}

async fn world() -> World {
    let database = test_support::memory().await;
    let connection = database.connect().await.expect("checkout");
    postio_index::index::ensure_schema(&connection)
        .await
        .expect("schema");

    let account = test_support::account(&connection).await;
    let inbox = test_support::mailbox(&connection, &account, "INBOX")
        .await
        .id;

    let contacts = ContactRepository::new(&connection);
    let groups = ContactGroupRepository::new(&connection);

    let ada = contacts
        .create(
            Some("Ada"),
            &[
                EmailAddress::new(None::<String>, "ada@example.com"),
                EmailAddress::new(None::<String>, "ada@home.example"),
            ],
        )
        .await
        .expect("create ada");
    contacts
        .create(
            Some("Quinn"),
            &[EmailAddress::new(None::<String>, "quinn@example.net")],
        )
        .await
        .expect("create quinn");

    let mut family =
        postio_model::ContactGroup::new("family", postio_model::chrono_bridge::to_timestamp(at(0)));
    groups.create(&mut family).await.expect("create group");
    groups.add_member(family.id, ada).await.expect("add ada");

    let mut from_member = Message::new(
        account.id,
        inbox,
        postio_model::chrono_bridge::to_timestamp(at(9)),
    );
    from_member.from = vec![EmailAddress::new(Some("Ada"), "ada@example.com")];
    from_member.subject = Some("From Ada".into());
    MessageRepository::new(&connection)
        .create(&mut from_member)
        .await
        .expect("create");

    let mut to_member = Message::new(
        account.id,
        inbox,
        postio_model::chrono_bridge::to_timestamp(at(8)),
    );
    to_member.from = vec![EmailAddress::new(Some("Someone"), "someone@example.org")];
    to_member.to = vec![EmailAddress::new(Some("Ada"), "ada@example.com")];
    to_member.subject = Some("To Ada".into());
    MessageRepository::new(&connection)
        .create(&mut to_member)
        .await
        .expect("create");

    let mut from_second_address = Message::new(
        account.id,
        inbox,
        postio_model::chrono_bridge::to_timestamp(at(6)),
    );
    from_second_address.from = vec![EmailAddress::new(None::<String>, "Ada@Home.example")];
    from_second_address.subject = Some("Evening note".into());
    MessageRepository::new(&connection)
        .create(&mut from_second_address)
        .await
        .expect("create");

    let mut unrelated = Message::new(
        account.id,
        inbox,
        postio_model::chrono_bridge::to_timestamp(at(7)),
    );
    unrelated.from = vec![EmailAddress::new(Some("Quinn"), "quinn@example.net")];
    unrelated.subject = Some("From Quinn".into());
    MessageRepository::new(&connection)
        .create(&mut unrelated)
        .await
        .expect("create");

    World {
        _database: database,
        connection,
        from_member,
        to_member,
        from_second_address,
        unrelated,
    }
}

async fn run(connection: &Connection, query: &str) -> Vec<postio_model::MessageId> {
    let parsed = parse(
        query,
        postio_model::chrono_bridge::to_date(at(12).date_naive()),
    );
    let request = SearchRequest {
        mailboxes: None,
        account: AccountScope::Unified,
        query: &parsed,
        scope: Scope::AllMail,
        limit: 50,
        order: postio_search::ResultOrder::Relevance,
    };
    search(connection, &request, at(12))
        .await
        .expect("search")
        .hits
        .into_iter()
        .map(|hit| hit.message_id)
        .collect()
}

#[tokio::test]
async fn group_matches_a_message_from_or_to_any_member() {
    let world = world().await;
    let mut hits = run(&world.connection, "group:family").await;
    hits.sort();
    let mut expected = vec![
        world.from_member.id,
        world.to_member.id,
        world.from_second_address.id,
    ];
    expected.sort();
    assert_eq!(
        hits, expected,
        "a message from a member, one to a member, and one from the member's \
         other address all match; the one with none of them does not"
    );
}

#[tokio::test]
async fn group_negation_excludes_members() {
    let world = world().await;
    let hits = run(&world.connection, "-group:family").await;
    assert_eq!(hits, vec![world.unrelated.id], "everyone outside the group");
}

#[tokio::test]
async fn an_unknown_group_name_matches_nothing_never_everything() {
    let world = world().await;
    assert!(run(&world.connection, "group:nonexistent").await.is_empty());
}

#[tokio::test]
async fn group_composes_with_a_text_search() {
    let world = world().await;
    let hits = run(&world.connection, "group:family from").await;
    assert_eq!(
        hits,
        vec![world.from_member.id],
        "group: narrows the same way any other filter does"
    );
}

#[tokio::test]
async fn a_deleted_member_no_longer_widens_the_group() {
    let world = world().await;
    postio_storage::sql::execute(
        &world.connection,
        "UPDATE contacts SET state = 'deleted' WHERE name = 'Ada'",
        (),
    )
    .await
    .expect("delete ada");
    assert!(
        run(&world.connection, "group:family").await.is_empty(),
        "a deleted person is offered nowhere, and a group is no exception"
    );
}

#[tokio::test]
async fn a_group_name_with_a_space_is_found_quoted() {
    let world = world().await;
    let groups = ContactGroupRepository::new(&world.connection);
    let ada = ContactRepository::new(&world.connection)
        .by_address("ada@example.com")
        .await
        .expect("lookup")
        .expect("ada")
        .id;
    let mut club = postio_model::ContactGroup::new(
        "Book club",
        postio_model::chrono_bridge::to_timestamp(at(0)),
    );
    groups.create(&mut club).await.expect("create");
    groups.add_member(club.id, ada).await.expect("add");
    let hits = run(&world.connection, &postio_ui_query("Book club")).await;
    assert!(hits.contains(&world.from_second_address.id), "{hits:?}");
}

fn postio_ui_query(name: &str) -> String {
    format!("group:\"{name}\"")
}

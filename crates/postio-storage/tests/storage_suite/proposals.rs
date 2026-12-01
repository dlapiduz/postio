use postio_model::proposal::{ProposalState, WAITING_CAP};
use postio_storage::repository::ProposalRepository;
use postio_storage::test_support;
use postio_storage::test_support::counting::counted_async;

fn at() -> jiff::Timestamp {
    jiff::Timestamp::from_second(1_790_000_000).expect("a time")
}

#[tokio::test]
async fn an_account_keeps_ten_waiting_and_the_eleventh_is_refused() {
    let store = test_support::memory().await;
    let connection = store.connect().await.expect("a connection");
    let account = test_support::account(&connection).await;
    let proposals = ProposalRepository::new(&connection);

    let mut ids = Vec::new();
    for n in 0..WAITING_CAP {
        let id = proposals
            .propose(
                account.id,
                &format!("from:n{n}@example.com"),
                3,
                at(),
                WAITING_CAP,
            )
            .await
            .expect("written")
            .expect("room for it");
        ids.push(id);
    }
    assert_eq!(
        proposals
            .propose(account.id, "older_than:1y", 40, at(), WAITING_CAP)
            .await
            .expect("written"),
        None,
        "the eleventh waits for a place"
    );

    assert!(
        proposals
            .settle(ids[0], ProposalState::Dismissed)
            .await
            .expect("written")
    );
    assert!(
        !proposals
            .settle(ids[0], ProposalState::Accepted)
            .await
            .expect("written"),
        "a proposal is settled once"
    );
    let again = proposals
        .propose(account.id, "older_than:1y", 40, at(), WAITING_CAP)
        .await
        .expect("written")
        .expect("a dismissal made room");

    let stored = proposals.get(again).await.expect("read").expect("there");
    assert_eq!(stored.account, account.id);
    assert_eq!(stored.query, "older_than:1y");
    assert_eq!(stored.proposed, 40);
    assert_eq!(stored.created_at, at());
    assert_eq!(stored.state, ProposalState::Waiting);

    let counts = counted_async(|| async {
        let waiting = proposals.waiting().await.expect("read");
        assert_eq!(waiting.len(), WAITING_CAP as usize);
        assert!(
            waiting.iter().all(|p| p.id != ids[0]),
            "the dismissed one is not waiting"
        );
    })
    .await;
    assert_eq!(counts.statements, 1, "{counts:?}");
}

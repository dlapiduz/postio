use postio_index::{SCAN_CAP, SearchRequest, Semantic, search_semantic};
use postio_model::{AccountScope, EmailAddress, Message, MessageId};
use postio_search::facets::Scope;
use postio_search::parse;
use postio_storage::repository::{EmbeddingRepository, MessageRepository};
use postio_storage::test_support;

const MODEL: &str = "an-embedder";

struct Corpus {
    connection: postio_storage::Checkout,
    account: postio_model::AccountId,
    lease: MessageId,
    contract: MessageId,
    strangers_contract: MessageId,
    lunch: MessageId,
}

fn now() -> jiff::Timestamp {
    jiff::civil::datetime(2026, 12, 6, 12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

async fn corpus(store: &postio_storage::Store) -> Corpus {
    let connection = store.connect().await.expect("checkout");
    postio_index::index::ensure_schema(&connection)
        .await
        .expect("schema");
    let (account, inbox) = test_support::account_with_inbox(&connection).await;
    let messages = MessageRepository::new(&connection);
    let add = async |hours: i64, from: &str, subject: &str, vector: [f32; 3]| {
        let mut message = Message::new(
            account.id,
            inbox,
            now() - jiff::SignedDuration::from_hours(hours),
        );
        message.from = vec![EmailAddress::new(Some(from), format!("{from}@example.com"))];
        message.subject = Some(subject.to_owned());
        let id = messages.create(&mut message).await.expect("create");
        EmbeddingRepository::new(&connection)
            .store(id, MODEL, &vector)
            .await
            .expect("a vector");
        id
    };
    let lease = add(5, "ada", "Lease renewal", [1.0, 0.0, 0.0]).await;
    let contract = add(
        4,
        "ada",
        "The apartment contract is up in March",
        [0.9, 0.2, 0.0],
    )
    .await;
    let strangers_contract = add(3, "bob", "Apartment contract question", [0.95, 0.1, 0.0]).await;
    let lunch = add(2, "ada", "Lunch menu", [0.0, 0.0, 1.0]).await;
    Corpus {
        connection,
        account: account.id,
        lease,
        contract,
        strangers_contract,
        lunch,
    }
}

async fn ask(corpus: &Corpus, text: &str, cap: u64, model: &str) -> Vec<MessageId> {
    let query = parse(text, jiff::civil::date(2026, 12, 6));
    let request = SearchRequest {
        mailboxes: None,
        account: AccountScope::Account(corpus.account),
        query: &query,
        scope: Scope::AllMail,
        limit: 25,
        order: postio_search::ResultOrder::Relevance,
    };
    let semantic = Semantic {
        vector: &[1.0, 0.1, 0.0],
        model,
        scan_cap: cap,
        known: None,
    };
    search_semantic(&corpus.connection, &request, now(), &semantic)
        .await
        .expect("results")
        .hits
        .into_iter()
        .map(|hit| hit.message_id)
        .collect()
}

#[tokio::test]
async fn a_message_about_the_same_thing_joins_the_words_that_matched() {
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;

    let found = ask(&corpus, "lease", 1_000, MODEL).await;

    assert_eq!(found[0], corpus.lease, "the word match stays first");
    assert!(found.contains(&corpus.contract), "{found:?}");
    assert!(found.contains(&corpus.strangers_contract), "{found:?}");
    assert_eq!(
        found.last(),
        Some(&corpus.lunch),
        "furthest in meaning: {found:?}"
    );
}

#[tokio::test]
async fn the_querys_filters_apply_to_what_meaning_adds() {
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;

    let found = ask(&corpus, "from:ada lease", 1_000, MODEL).await;

    assert!(found.contains(&corpus.lease));
    assert!(found.contains(&corpus.contract));
    assert!(
        !found.contains(&corpus.strangers_contract),
        "from:ada stays a from:ada search: {found:?}"
    );
}

#[tokio::test]
async fn every_full_text_hit_is_kept_even_when_it_is_far_in_meaning() {
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;

    let found = ask(&corpus, "lunch", 1_000, MODEL).await;

    assert!(found.contains(&corpus.lunch), "{found:?}");
}

#[tokio::test]
async fn past_the_scan_cap_or_for_another_model_the_answer_is_the_full_text_one() {
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;

    assert_eq!(ask(&corpus, "lease", 3, MODEL).await, vec![corpus.lease]);
    assert_eq!(
        ask(&corpus, "lease", 1_000, "another").await,
        vec![corpus.lease]
    );
}

#[tokio::test]
async fn meaning_costs_a_fixed_handful_of_statements_on_top_of_the_words() {
    use postio_storage::test_support::counting::{counted_async, install};
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;
    install(&corpus.connection);
    let query = parse("lease", jiff::civil::date(2026, 12, 6));
    let request = SearchRequest {
        mailboxes: None,
        account: AccountScope::Account(corpus.account),
        query: &query,
        scope: Scope::AllMail,
        limit: 25,
        order: postio_search::ResultOrder::Relevance,
    };
    let words = counted_async(async || {
        postio_index::search(&corpus.connection, &request, now())
            .await
            .expect("results");
    })
    .await;
    let semantic = Semantic {
        vector: &[1.0, 0.1, 0.0],
        model: MODEL,
        scan_cap: SCAN_CAP,
        known: None,
    };
    let both = counted_async(async || {
        search_semantic(&corpus.connection, &request, now(), &semantic)
            .await
            .expect("results");
    })
    .await;

    let extra = both.statements - words.statements;
    assert!(
        (1..=5).contains(&extra),
        "meaning added {extra} statements to {}",
        words.statements
    );
}

async fn conversations_for(corpus: &Corpus, text: &str, cap: u64) -> Vec<MessageId> {
    ordered(
        corpus,
        text,
        cap,
        postio_search::results::ConversationOrder::BestMatch,
    )
    .await
}

async fn ordered(
    corpus: &Corpus,
    text: &str,
    cap: u64,
    order: postio_search::results::ConversationOrder,
) -> Vec<MessageId> {
    use postio_index::executor::{ConversationRequest, search_conversations_semantic};
    let query = parse(text, jiff::civil::date(2026, 12, 6));
    let request = ConversationRequest {
        account: AccountScope::Account(corpus.account),
        query: &query,
        order,
        offset: 0,
        limit: 25,
        today: jiff::civil::date(2026, 12, 6),
    };
    let semantic = Semantic {
        vector: &[1.0, 0.1, 0.0],
        model: MODEL,
        scan_cap: cap,
        known: None,
    };
    search_conversations_semantic(&corpus.connection, &request, now(), &semantic)
        .await
        .expect("results")
        .hits
        .into_iter()
        .map(|hit| hit.best)
        .collect()
}

#[tokio::test]
async fn conversations_take_in_what_meaning_finds_and_keep_the_words_first() {
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;

    let found = conversations_for(&corpus, "lease", 1_000).await;

    assert_eq!(found[0], corpus.lease, "{found:?}");
    assert!(found.contains(&corpus.contract), "{found:?}");
    assert!(found.contains(&corpus.strangers_contract), "{found:?}");
    assert_eq!(
        conversations_for(&corpus, "lease", 3).await,
        vec![corpus.lease]
    );
}

#[tokio::test]
async fn the_dated_list_counts_what_meaning_found_as_the_best_match_list_does() {
    use postio_search::results::ConversationOrder::{BestMatch, Newest};
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;

    let best = ordered(&corpus, "lease", 1_000, BestMatch).await;
    let mut newest = ordered(&corpus, "lease", 1_000, Newest).await;
    let mut same = best.clone();
    same.sort();
    newest.sort();

    assert_eq!(
        newest, same,
        "one query, one list, whatever order it is read in"
    );
}

#[tokio::test]
async fn conversations_by_meaning_still_obey_the_querys_filters() {
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;

    let found = conversations_for(&corpus, "from:ada lease", 1_000).await;

    assert!(found.contains(&corpus.contract), "{found:?}");
    assert!(!found.contains(&corpus.strangers_contract), "{found:?}");
}

#[tokio::test]
async fn the_scan_and_the_merge_are_two_counted_steps_and_the_merge_alone_scans_nothing() {
    use postio_storage::test_support::counting::{counted_async, install};
    let store = test_support::memory().await;
    let corpus = corpus(&store).await;
    install(&corpus.connection);
    let query = parse("lease", jiff::civil::date(2026, 12, 6));
    let request = SearchRequest {
        mailboxes: None,
        account: AccountScope::Account(corpus.account),
        query: &query,
        scope: Scope::AllMail,
        limit: 25,
        order: postio_search::ResultOrder::Relevance,
    };
    let semantic = Semantic {
        vector: &[1.0, 0.1, 0.0],
        model: MODEL,
        scan_cap: SCAN_CAP,
        known: None,
    };

    let mut found = None;
    let scan = counted_async(async || {
        found = postio_index::nearest(&corpus.connection, &semantic)
            .await
            .expect("a scan");
    })
    .await;
    let found = found.expect("the corpus holds neighbours");
    let scanned: Vec<_> = search_semantic(&corpus.connection, &request, now(), &semantic)
        .await
        .expect("results")
        .hits
        .into_iter()
        .map(|hit| hit.message_id)
        .collect();

    let known = Semantic {
        known: Some(&found),
        scan_cap: 0,
        ..semantic
    };
    let mut merged = Vec::new();
    let merge = counted_async(async || {
        merged = search_semantic(&corpus.connection, &request, now(), &known)
            .await
            .expect("results")
            .hits
            .into_iter()
            .map(|hit| hit.message_id)
            .collect();
    })
    .await;
    let words = counted_async(async || {
        postio_index::search(&corpus.connection, &request, now())
            .await
            .expect("results");
    })
    .await;

    assert_eq!(merged, scanned, "the same list either way");
    assert!(
        scan.statements <= 3,
        "the scan took {} statements",
        scan.statements
    );
    assert!(
        merge.statements <= words.statements + 3,
        "the merge took {} statements against the words' {}",
        merge.statements,
        words.statements
    );
}

#[test]
fn meaning_is_scanned_for_up_to_a_quarter_million_messages() {
    assert_eq!(SCAN_CAP, 250_000);
}

//! Opening a store at any schema in `tests/schemas/` must end where a fresh store begins, with what
//! it held still in it. A store no migration reaches is refused (`refuses_a_stale_schema.rs`).

use postio_storage::sql::{self, RowExt as _};
use postio_storage::{Store, schema, test_support};

const SCHEMAS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/schemas");

fn recorded() -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(SCHEMAS) else {
        return Vec::new();
    };
    let mut found: Vec<(String, String)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "sql"))
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read_to_string(entry.path()).expect("a schema reads"),
            )
        })
        .collect();
    found.sort();
    found
}

/// Compared on facts: indexes and triggers by statement with spacing and `IF NOT EXISTS` removed (a
/// migration creates with it, a fresh store without).
async fn shape(store: &Store) -> Vec<String> {
    let connection = store.connect().await.expect("a connection");
    let objects = sql::all_unbounded(
        &connection,
        "SELECT type, name, coalesce(sql, '') FROM sqlite_schema
          WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
        (),
        |row| Ok((row.text(0)?, row.text(1)?, row.text(2)?)),
    )
    .await
    .expect("the schema reads");
    let mut facts = Vec::new();
    for (kind, name, statement) in objects {
        if kind == "table" {
            let columns = sql::all_unbounded(
                &connection,
                &format!("PRAGMA table_info({name})"),
                (),
                |row| {
                    Ok(format!(
                        "{} {} notnull={} default={:?} pk={}",
                        row.text(1)?,
                        row.text(2)?,
                        row.int(3)?,
                        row.opt_text(4)?,
                        row.int(5)?,
                    ))
                },
            )
            .await
            .expect("the columns read");
            facts.push(format!("table {name}: {}", columns.join(", ")));
        } else {
            let statement = statement
                .replace("IF NOT EXISTS ", "")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            facts.push(format!("{kind} {name}: {statement}"));
        }
    }
    facts
}

const HELD: &str = "
INSERT INTO accounts (id, display_name, address, incoming_host, incoming_port,
                      incoming_username, outgoing_host, outgoing_port,
                      outgoing_username, created_at)
     VALUES (7, 'Ada', 'ada@example.com', 'imap.example.com', 993,
             'ada@example.com', 'smtp.example.com', 587, 'ada@example.com', 1);
INSERT INTO operation_queue (account_id, op_type, created_at, updated_at)
     VALUES (7, 'archive', 1, 1);
";

#[tokio::test]
async fn every_recorded_schema_is_migrated_in_place_to_head() {
    let schemas = recorded();
    if let Some(first) = schema::MIGRATIONS.first() {
        assert!(
            !schemas.is_empty(),
            "tests/schemas holds baseline and data-migration schemas; with none, \
             nothing here is tested"
        );
        let oldest = format!("{:08x}.sql", first.from as i32 as u32);
        assert!(
            schemas.iter().any(|(file, _)| file == &oldest),
            "tests/schemas must keep the oldest baseline {oldest} so every step in \
             MIGRATIONS is exercised end-to-end"
        );
    }
    if schemas.is_empty() {
        return;
    }
    let fresh_dir = tempfile::tempdir().unwrap();
    let fresh = Store::open(fresh_dir.path().join("postio.db"), &test_support::key())
        .await
        .expect("a fresh store opens");
    let head = shape(&fresh).await;

    for (file, text) in schemas {
        let stamp = schema::fingerprint(&text);
        assert_eq!(
            file,
            format!("{:08x}.sql", stamp as i32 as u32),
            "a recorded schema is named for the fingerprint its text hashes \
             to, so a migration's `from` finds it"
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("postio.db");
        Store::create_at_schema(&path, &test_support::key(), &text, HELD)
            .await
            .expect("a store at the earlier schema is written");

        let store = match Store::open(&path, &test_support::key()).await {
            Ok(store) => store,
            Err(error) => panic!(
                "a store stamped {file} has to open, migrated: an earlier \
                 build's store is the person's, and refusing it costs them \
                 everything only this file holds. Got: {error}"
            ),
        };
        assert_eq!(
            shape(&store).await,
            head,
            "a store migrated from {file} has to be shaped as a fresh one"
        );
        let connection = store.connect().await.expect("a connection");
        assert_eq!(
            sql::scalar(&connection, "PRAGMA user_version", ())
                .await
                .unwrap(),
            schema::FINGERPRINT,
            "a migrated store is stamped as this build's, or it migrates on \
             every open"
        );
        assert_eq!(
            sql::scalar(
                &connection,
                "SELECT count(*) FROM operation_queue WHERE account_id = 7",
                ()
            )
            .await
            .unwrap(),
            1,
            "the change the server has not heard about yet survives the \
             migration"
        );
        drop(connection);
        drop(store);
        Store::open(&path, &test_support::key())
            .await
            .expect("a migrated store opens again as this build's own");
    }
}
#[tokio::test]
async fn a_validation_code_arrives_with_its_check_time_and_pending_flag() {
    let text = std::fs::read_to_string(format!("{SCHEMAS}/dca627a9.sql")).expect("the v0.9.0 head");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("postio.db");
    Store::create_at_schema(&path, &test_support::key(), &text, HELD)
        .await
        .expect("a store at the v0.9.0 head");
    let store = Store::open(&path, &test_support::key())
        .await
        .expect("the v0.9.0 head migrates");
    let connection = store.connect().await.expect("a connection");
    let columns = sql::all_unbounded(&connection, "PRAGMA table_info(messages)", (), |row| {
        Ok((row.text(1)?, row.text(2)?, row.int(3)?, row.opt_text(4)?))
    })
    .await
    .expect("the columns read");

    assert!(
        columns
            .iter()
            .any(|(name, _, _, _)| name == "validation_code")
    );
    assert!(
        columns
            .iter()
            .any(|(name, _, _, _)| name == "validation_checked_at")
    );
    let pending = columns
        .iter()
        .find(|(name, _, _, _)| name == "auto_filing_pending")
        .expect("the pending flag");
    assert_eq!(pending.1, "INTEGER");
    assert_eq!(pending.2, 1, "the flag is never unknown");
    assert_eq!(pending.3.as_deref(), Some("0"));
    let user_moved = columns
        .iter()
        .find(|(name, _, _, _)| name == "validation_user_moved")
        .expect("the user_moved flag");
    assert_eq!(user_moved.1, "INTEGER");
    assert_eq!(user_moved.2, 1);
    assert_eq!(user_moved.3.as_deref(), Some("0"));
}

#[tokio::test]
async fn existing_orders_backfill_their_latest_event_during_migration() {
    let text = std::fs::read_to_string(format!("{SCHEMAS}/dca627a9.sql")).expect("the v0.9.0 head");
    let seed = format!(
        "{HELD}\n\
         INSERT INTO mailboxes (id, account_id, name, path, role)
              VALUES (1, 7, 'INBOX', 'INBOX', 'inbox');
         INSERT INTO messages (id, account_id, mailbox_id, received_at, sort_at, body_state)
              VALUES (10, 7, 1, 1780000000000, 1780000000000, 'full'),
                     (11, 7, 1, 1780050000000, 1780050000000, 'full');
         INSERT INTO orders (id, account_id, domain, number)
              VALUES (3, 7, 'harbor.example.test', '100482');
         INSERT INTO order_events (message_id, order_id, status, sent_at, status_part, status_start, status_end)
              VALUES (10, 3, 'ordered', 1780000000000, 'subject', 0, 5),
                     (11, 3, 'shipped', 1780050000000, 'subject', 0, 5);"
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("postio.db");
    Store::create_at_schema(&path, &test_support::key(), &text, &seed)
        .await
        .expect("seeded store");
    let store = Store::open(&path, &test_support::key())
        .await
        .expect("migrates");
    let connection = store.connect().await.expect("checkout");
    let now = jiff::Timestamp::from_millisecond(1_780_060_000_000).unwrap();
    let active = postio_storage::repository::OrderRepository::new(&connection)
        .on_the_way(now, 10)
        .await
        .expect("on_the_way");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].latest, postio_model::MessageId::new(11));
    assert_eq!(active[0].status, postio_model::OrderStatus::Shipped);
}

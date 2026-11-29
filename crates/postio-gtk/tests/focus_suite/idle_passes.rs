//! The store's idle passes wait for the first frame (#1604): `Session::start_syncing`, called from
//! the frame the stored mail is drawn in, starts them.

use std::sync::Arc;

use chrono::Utc;
use postio_account::backend::MockBackend;
use postio_account::secret::MemorySecretStore;
use postio_index::{SearchRequest, search};
use postio_model::{AccountId, AccountScope, BodyState, MessageId};
use postio_search::facets::Scope;
use postio_search::parse;
use postio_storage::repository::{MessageRepository, StoredBody};

use crate::support::{self, Fixture};

async fn hits(fixture: &Fixture, account: AccountId, query: &str) -> Vec<MessageId> {
    let connection = fixture.database.connect().await.expect("a connection");
    let parsed = parse(
        query,
        postio_model::chrono_bridge::to_date(Utc::now().date_naive()),
    );
    search(
        &connection,
        &SearchRequest {
            mailboxes: None,
            account: AccountScope::Account(account),
            query: &parsed,
            scope: Scope::AllMail,
            limit: 50,
            order: postio_search::ResultOrder::Relevance,
        },
        postio_model::chrono_bridge::to_timestamp(Utc::now()),
    )
    .await
    .expect("the search runs")
    .hits
    .into_iter()
    .map(|hit| hit.message_id)
    .collect()
}

pub fn the_idle_passes_wait_for_the_first_frame() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (target, _) = fixture.file_from_ada("Atlas budget", "x", 5).await;
        {
            let connection = fixture.database.connect().await.expect("a connection");
            MessageRepository::new(&connection)
                .set_body(
                    target,
                    &StoredBody {
                        text: Some(
                            "A word no header in the corpus carries: photogrammetry.".to_owned(),
                        ),
                        html: None,
                        headers: None,
                        headers_truncated: false,
                        encoding_problems: false,
                    },
                    BodyState::Full,
                )
                .await
                .expect("store the body");
        }
        fixture.index().await;
        assert!(
            hits(&fixture, fixture.account.id, "photogrammetry")
                .await
                .is_empty(),
            "the body is not indexed yet, so this cannot be measuring the wiring"
        );

        let host = postio_host::Host::start(fixture.database.clone(), fixture.blob_store(), {
            |wiring| {
                wiring
                    .with_secrets(Arc::new(MemorySecretStore::new()))
                    .with_mail(postio_session::MailOverride {
                        backend: Arc::new(MockBackend::builder().build()),
                        smtp: Arc::new(postio_smtp::transport::ScriptedConnector::new(
                            postio_smtp::transport::SmtpScript::new("220 ready"),
                        )),
                    })
            }
        })
        .expect("a host");
        let window = postio_gtk::window::FocusWindow::new(None);
        gtk::prelude::GtkWindowExt::present(&window);
        let session = postio_gtk::startup::adopt(&window, host, &postio_config::Config::default());
        assert!(
            crate::settle_until(async || !window.rows_on_screen().is_empty()).await,
            "the inbox never reached the screen"
        );
        crate::settle_for(std::time::Duration::from_secs(1)).await;
        assert!(
            hits(&fixture, fixture.account.id, "photogrammetry")
                .await
                .is_empty(),
            "the body index caught up before anything started the idle passes"
        );

        session.start_syncing();
        let found = crate::settle_until(async || {
            hits(&fixture, fixture.account.id, "photogrammetry")
                .await
                .contains(&target)
        })
        .await;
        assert!(found, "the idle passes never ran once sync had started");
        session.stop();
        support::keep(session);
    });
}

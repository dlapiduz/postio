use crate::support::{self, Fixture};

fn said(window: &postio_gtk::window::FocusWindow) -> Vec<String> {
    window.proposal_said().unwrap_or_default()
}

pub fn g_p_reviews_a_proposal_and_hash_deletes_what_it_counted() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Weekly News", "news@example.test"), "Offers", "Sale.", 5)
            .await;
        fixture
            .file(
                ("Weekly News", "news@example.test"),
                "More offers",
                "Sale.",
                9,
            )
            .await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Lunch", "Noon?", 7)
            .await;
        let folder = tempfile::tempdir().expect("a config folder");
        let config = folder.path().join("config.toml");
        std::fs::write(
            &config,
            format!(
                "[mcp.accounts.\"{}\"]\nmailboxes = [\"*\"]\nactions = [\"propose_cleanup\"]\n",
                fixture.account.address.address
            ),
        )
        .expect("the config is written");
        let host = fixture.host();
        host.read_config_at(config);
        let (window, client) = fixture.open_on(host, None).await;
        client
            .propose(fixture.account.id, "from:news@example.test".to_owned())
            .await
            .expect("the host answers")
            .expect("the proposal waits");
        assert!(
            crate::settle_until(async || window
                .chrome()
                .and_then(|chrome| chrome.proposals_said())
                .as_deref()
                == Some("1 cleanup proposal"))
            .await,
            "the strip says what waits"
        );

        support::keys(&window, &["g", "p"]);
        assert!(
            crate::settle_until(async || said(&window)
                .iter()
                .any(|line| line == "Delete 2 messages"))
            .await,
            "g p shows what Postio counted: {:?}",
            said(&window)
        );
        assert!(said(&window).iter().any(|line| line == "news@example.test"));

        support::keys(&window, &["numbersign"]);
        assert!(
            crate::settle_until(async || window.proposal_said().is_none()
                && support::subjects(&window) == ["Lunch"])
            .await,
            "# deletes the two it showed and the review closes: {:?}",
            support::subjects(&window)
        );
        assert!(
            window
                .chrome()
                .and_then(|chrome| chrome.proposals_said())
                .is_none(),
            "nothing waits now"
        );
    });
}

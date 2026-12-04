use postio_model::{LastPlace, ListScope};

use crate::support::{self, Fixture};

pub fn a_start_opens_the_folder_left_at_quit() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        let receipts = fixture.folder("Receipts").await;
        fixture.file_in(receipts, "Receipt 42", 10).await;
        postio_session::last_place::set_last_place(
            &fixture.database,
            LastPlace::Scope(ListScope::Mailbox(receipts)),
        )
        .await
        .expect("kept");

        let (window, _client) = fixture.open().await;

        assert!(
            crate::settle_until(async || !support::subjects(&window).is_empty()).await,
            "mail shows"
        );
        assert_eq!(support::subjects(&window), vec!["Receipt 42".to_owned()]);
        assert_eq!(window.place_name(), "Receipts");
    });
}

use crate::support::{self, Fixture};

const ASKED: &str = "Send me the code from your phone today.";

pub fn a_warning_stands_over_the_message_and_dismissing_it_takes_it_away() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let (message, _) = fixture
            .file(("Sender", "help@example.net"), "Strange", "Hello", 5)
            .await;
        fixture
            .write_body(message, &format!("Hello,\n\n{ASKED}"))
            .await;
        let connection = fixture.database.connect().await.expect("a connection");
        postio_storage::repository::WatchRepository::new(&connection)
            .warn(message, ASKED, jiff::Timestamp::now())
            .await
            .expect("a warning");
        let (window, client) = fixture.open().await;
        support::rows_shown(&window, 1).await;
        support::keys(&window, &["j"]);
        support::press(&window, "Return", gtk::gdk::ModifierType::empty());
        let reading = window.reading().expect("open");
        assert!(
            crate::settle_until(async || reading.warned_said().as_deref() == Some(ASKED)).await,
            "the sentence that asks stands over the message: {:?}",
            reading.warned_said()
        );

        let dismiss =
            support::button_labelled(&reading.view(), postio_ui::reader::watched::DISMISS);
        assert!(
            support::texts(&dismiss).iter().any(|label| label == "_"),
            "the line shows the key that dismisses it"
        );
        support::keys(&window, &["underscore"]);
        assert!(crate::settle_until(async || reading.warned_said().is_none()).await);
        assert!(
            crate::settle_until(async || client
                .watched(message)
                .await
                .is_ok_and(|watched| watched.warning.is_none()))
            .await,
            "the host keeps the dismissal"
        );
    });
}

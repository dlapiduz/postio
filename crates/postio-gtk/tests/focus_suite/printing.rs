use crate::support::{self, Fixture};

pub fn ctrl_p_prints_the_row_s_conversation() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(
                ("Ada Moreno", "ada@example.test"),
                "Atlas budget",
                "Numbers.",
                5,
            )
            .await;
        let (window, _client) = fixture.open().await;
        assert!(crate::settle_until(async || !support::subjects(&window).is_empty()).await);
        let dir = tempfile::tempdir().expect("a directory");
        let pdf = dir.path().join("printed.pdf");
        window.print_to_file(pdf.clone());
        support::press(&window, "p", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || {
                window.printed_pages() > 0
                    && std::fs::read(&pdf)
                        .is_ok_and(|bytes| bytes.starts_with(b"%PDF") && bytes.len() > 1024)
            })
            .await,
            "the operation finished and wrote a PDF"
        );
        assert_eq!(window.printed_pages(), 1, "one short message is one page");
    });
}

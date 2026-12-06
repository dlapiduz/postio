use crate::support::{self, Fixture};

pub fn mod_3_shows_today_with_its_parts_and_escape_goes_back_to_mail() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture
            .file(("Ada Moreno", "ada@example.test"), "Hello", "Hi.", 5)
            .await;
        let (window, _client) = fixture.open().await;

        support::deliver_with(&window, "3", gtk::gdk::ModifierType::CONTROL_MASK);
        assert!(
            crate::settle_until(async || window.today().is_some_and(|today| today
                .said()
                .contains(&"Nothing is waiting on you.".to_owned())))
            .await,
            "Today says nothing waits once it has read the store"
        );
        let said = window.today().expect("Today").said();
        assert!(said.contains(&"Needs you".to_owned()) && said.contains(&"Calendar".to_owned()));
        assert_eq!(window.chrome_section(), "Today");

        support::keys(&window, &["Escape"]);
        assert!(crate::settle_until(async || window.today().is_none()).await);
        assert_eq!(window.chrome_section(), "Mail");
        assert!(!support::subjects(&window).is_empty());

        support::keys(&window, &["g", "y"]);
        assert!(crate::settle_until(async || window.today().is_some()).await);
    });
}

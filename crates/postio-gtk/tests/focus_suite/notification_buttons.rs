use std::cell::RefCell;
use std::rc::Rc;

use postio_storage::repository::MessageRepository;
use postio_ui::notify::{NewMailAction, Notification};

use crate::support::{self, Fixture};

async fn notified_of_two() -> (Fixture, postio_gtk::window::FocusWindow, Notification) {
    let fixture = Fixture::empty().await;
    let (first, _) = fixture
        .file_from_ada("Atlas budget", "The numbers.", 6)
        .await;
    let (second, _) = fixture
        .file(
            ("Lena Park", "lena@example.org"),
            "Harbor draft",
            "Uploaded.",
            5,
        )
        .await;
    let (host, sink) = fixture.host_telling();
    let window = postio_gtk::window::FocusWindow::new(None);
    gtk::prelude::GtkWindowExt::present(&window);
    support::keep(postio_gtk::startup::adopt(
        &window,
        host,
        &postio_config::Config::default(),
    ));
    support::rows_shown(&window, 2).await;
    let told: Rc<RefCell<Vec<Notification>>> = Rc::default();
    window.set_notification_sink({
        let told = Rc::clone(&told);
        move |notification| told.borrow_mut().push(notification.clone())
    });
    support::keys(&window, &["g", "f"]);
    crate::settle();
    assert!(sink.emit(postio_core::Event::NewMail {
        account: fixture.account.id,
        mailbox: fixture.inbox,
        messages: vec![first, second],
    }));
    assert!(
        crate::settle_until(async || !told.borrow().is_empty()).await,
        "no notification"
    );
    let notification = told.borrow()[0].clone();
    support::keys(&window, &["g", "i"]);
    (fixture, window, notification)
}

pub fn archive_on_a_new_mail_notification_archives_its_arrivals() {
    crate::gtk_case(async {
        let (_fixture, window, notification) = notified_of_two().await;
        window.new_mail_pressed(NewMailAction::Archive, &notification);
        support::rows_shown(&window, 0).await;
    });
}

pub fn mark_as_read_on_a_new_mail_notification_reads_its_arrivals() {
    crate::gtk_case(async {
        let (fixture, window, notification) = notified_of_two().await;
        window.new_mail_pressed(NewMailAction::MarkRead, &notification);
        let read = async || {
            let connection = fixture.database.connect().await.expect("a connection");
            let repository = MessageRepository::new(&connection);
            let mut all = true;
            for message in &notification.messages {
                let stored = repository.get(*message).await.expect("a read");
                all &=
                    stored.is_some_and(|stored| stored.flags.contains(&postio_model::Flag::Seen));
            }
            all
        };
        assert!(
            crate::settle_until(read).await,
            "the arrivals stayed unread"
        );
        support::rows_shown(&window, 2).await;
    });
}

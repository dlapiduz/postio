use gtk::prelude::*;
use postio_core::{ConnectionState, Event};

use crate::support::{self, Fixture};

fn bounds(widget: &impl IsA<gtk::Widget>, window: &postio_gtk::window::FocusWindow) -> [f32; 4] {
    let rect = widget.compute_bounds(window).expect("on screen");
    [rect.x(), rect.y(), rect.width(), rect.height()]
}

fn skeleton_rows(window: &postio_gtk::window::FocusWindow) -> Vec<postio_gtk::list::RowWidget> {
    support::with_class(window, "focus-skeleton")
        .into_iter()
        .flat_map(|skeleton| support::descendants(&skeleton))
        .filter(|widget| widget.is_mapped())
        .filter_map(|widget| widget.downcast::<postio_gtk::list::RowWidget>().ok())
        .collect()
}

pub fn a_first_sync_draws_skeleton_rows_where_the_real_rows_land() {
    crate::gtk_case(async {
        let fixture = Fixture::just_added().await;
        let (host, sink) = fixture.host_telling();
        let window = postio_gtk::window::FocusWindow::new(None);
        window.set_default_size(1280, 800);
        window.present();
        support::keep(postio_gtk::startup::adopt(
            &window,
            host,
            &postio_config::Config::default(),
        ));
        let account = fixture.account.id;
        let tell = |event| assert!(sink.emit(event), "the hub took the event");
        tell(Event::ConnectionChanged {
            account,
            state: ConnectionState::Online,
        });
        tell(Event::SyncProgress {
            account,
            done: 0,
            total: 8_400,
        });
        assert!(
            crate::settle_until(async || window.skeleton_showing()).await,
            "an account's first sync with nothing yet draws the skeleton"
        );
        assert!(
            window.banner_showing().is_some(),
            "the First sync banner stays"
        );
        assert!(
            crate::settle_until(async || skeleton_rows(&window)
                .first()
                .is_some_and(|row| row.height() > 0 && row.width() > 0))
            .await,
            "the skeleton is laid out"
        );
        let skeleton = skeleton_rows(&window);
        assert!(skeleton.len() > 5, "rows fill the list: {}", skeleton.len());
        let first = bounds(&skeleton[0], &window);

        fixture.file_from_ada("Budget", "Numbers.", 5).await;
        tell(Event::MessageListChanged {
            account,
            mailbox: fixture.inbox,
        });
        tell(Event::SyncProgress {
            account,
            done: 50,
            total: 8_400,
        });
        let laid_out = || {
            window
                .pane()
                .and_then(|pane| {
                    pane.rows_on_screen()
                        .first()
                        .map(|row| row.height() > 0 && row.width() > 0)
                })
                .unwrap_or(false)
        };
        assert!(
            crate::settle_until(async || laid_out()).await,
            "the first page lands"
        );
        assert!(!window.skeleton_showing(), "the rows replace it");
        let pane = window.pane().expect("a list");
        let real = pane.rows_on_screen();
        assert_eq!(
            bounds(&real[0], &window),
            first,
            "the first row lands exactly where its skeleton was"
        );
    });
}

pub fn a_first_sync_the_server_slows_says_why_and_nothing_moves() {
    crate::gtk_case(async {
        let fixture = Fixture::just_added().await;
        let (host, sink) = fixture.host_telling();
        let window = postio_gtk::window::FocusWindow::new(None);
        window.set_default_size(1280, 800);
        window.present();
        support::keep(postio_gtk::startup::adopt(
            &window,
            host,
            &postio_config::Config::default(),
        ));
        let account = fixture.account.id;
        let tell = |event| assert!(sink.emit(event), "the hub took the event");
        tell(Event::ConnectionChanged {
            account,
            state: ConnectionState::Online,
        });
        tell(Event::SyncProgress {
            account,
            done: 40,
            total: 8_400,
        });
        let laid_out = || {
            skeleton_rows(&window)
                .first()
                .is_some_and(|row| row.height() > 0 && row.width() > 0)
        };
        assert!(
            crate::settle_until(async || laid_out()).await,
            "the skeleton"
        );
        let before = bounds(&skeleton_rows(&window)[0], &window);

        tell(Event::ConnectionChanged {
            account,
            state: ConnectionState::Connecting,
        });
        tell(Event::SyncThrottled {
            account,
            since: postio_ui::clock::now().timestamp() - jiff::SignedDuration::from_mins(5),
        });
        assert!(
            crate::settle_until(async || window
                .banner_showing()
                .is_some_and(|(title, ..)| title.starts_with("First sync is waiting")))
            .await,
            "a long throttle says why: {:?}",
            window.banner_showing()
        );
        let (title, button, _) = window.banner_showing().expect("a banner");
        assert!(title.contains("slow down"), "{title}");
        assert_eq!(button, None);
        assert!(window.skeleton_showing(), "the skeleton stays");
        assert!(crate::settle_until(async || laid_out()).await);
        assert_eq!(
            bounds(&skeleton_rows(&window)[0], &window),
            before,
            "the banner's words change; the rows under it do not move"
        );
    });
}

pub fn the_skeleton_asks_no_more_height_than_its_heading_and_a_row() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        let window = postio_gtk::window::FocusWindow::new(None);
        window.set_default_size(1024, 700);
        window.present();
        support::keep(postio_gtk::startup::adopt(
            &window,
            fixture.host(),
            &postio_config::Config::default(),
        ));
        crate::settle();
        let skeleton = support::with_class(&window, "focus-skeleton")
            .into_iter()
            .next()
            .expect("the list's stack holds the skeleton page");
        let (minimum, _, _, _) = skeleton.measure(gtk::Orientation::Vertical, -1);
        assert!(
            minimum <= 120,
            "the skeleton's {} blank rows asked {minimum} px, and a window cannot be shorter than \
             its list stack's tallest page",
            postio_gtk::list::skeleton::ROWS
        );
    });
}

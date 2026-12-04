use gtk::prelude::*;

use crate::support::{self, Fixture};

pub fn the_places_fit_the_window_and_keep_their_footer_in_view() {
    crate::gtk_case(async {
        let fixture = Fixture::empty().await;
        fixture.file_from_ada("Budget", "Numbers.", 5).await;
        for n in 0..30 {
            fixture.folder(&format!("Folder {n:02}")).await;
        }
        let (window, _client) = fixture.open_sized(Some((1280, 800))).await;
        support::rows_shown(&window, 1).await;
        support::keys(&window, &["g", "l"]);
        let places = window.places().expect("g l opened the folders popover");
        assert!(
            crate::settle_until(async || places.names().len() > 30).await,
            "the places never listed: {:?}",
            places.names()
        );
        assert!(
            crate::settle_frames(&window, 3).await,
            "the window drew no frames, so the popover never refit"
        );
        let bottom = places.bottom_in(&window).expect("the popover is placed");
        assert!(
            bottom <= window.height() as f32,
            "the popover ends at {bottom}, past the window's {}",
            window.height()
        );
        assert!(
            places.footer_in_view(),
            "the footer is cut off: {:?}",
            places.footer()
        );
    });
}

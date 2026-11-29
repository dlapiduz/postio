use chrono::NaiveDate;
use postio_ui::calendar::grid::{
    AllDayCell, Moment, Occurrence, Placed, TimeAxis, View, all_day_cells, columns, place_day,
};

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
}

fn at(d: u32, h: u16, m: u16) -> Moment {
    Moment::new(day(d), h, m)
}

fn timed(id: &str, start: (u16, u16), end: (u16, u16)) -> Occurrence {
    Occurrence::timed(id, id, at(30, start.0, start.1), at(30, end.0, end.1))
}

fn place(events: &[Occurrence], width: f32) -> Vec<Placed> {
    place_day(day(30), events, width, &TimeAxis::default())
}

fn by<'a>(placed: &'a [Placed], id: &str) -> &'a Placed {
    placed.iter().find(|p| p.id == id).unwrap()
}

#[test]
fn plan_gives_today_380_and_the_next_six_days_the_rest() {
    let cols = columns(View::Plan, 1440.0);
    assert_eq!(cols.len(), 7);
    assert_eq!((cols[0].x, cols[0].w), (44.0, 380.0));
    let rest: f32 = cols[1..].iter().map(|c| c.w).sum();
    assert_eq!(rest, 1440.0 - 44.0 - 380.0);
    assert!(cols[1..].iter().all(|c| (c.w - 169.3).abs() < 1.0));
}

#[test]
fn columns_tile_the_area_without_gaps() {
    for view in [View::Plan, View::Week] {
        let cols = columns(view, 1333.0);
        for pair in cols.windows(2) {
            assert_eq!(pair[0].x + pair[0].w, pair[1].x);
        }
        assert_eq!(cols.last().map(|c| c.x + c.w), Some(1333.0));
    }
}

#[test]
fn plan_shrinks_today_before_the_other_days_get_narrower_than_110() {
    let cols = columns(View::Plan, 1000.0);
    assert!(cols[1..].iter().all(|c| c.w >= 110.0));
    assert_eq!(cols[0].w, 1000.0 - 44.0 - 6.0 * 110.0);
}

#[test]
fn plan_falls_back_to_seven_equal_columns_below_814_wide() {
    let cols = columns(View::Plan, 700.0);
    assert_eq!(cols.len(), 7);
    let widest = cols.iter().map(|c| c.w).fold(0.0, f32::max);
    let narrowest = cols.iter().map(|c| c.w).fold(f32::MAX, f32::min);
    assert!(widest - narrowest <= 1.0);
    assert_eq!(cols[0].x, 44.0);
}

#[test]
fn day_is_one_column_after_the_gutter() {
    let cols = columns(View::Day, 660.0);
    assert_eq!(cols.len(), 1);
    assert_eq!((cols[0].x, cols[0].w), (44.0, 616.0));
}

#[test]
fn week_is_seven_equal_columns() {
    let cols = columns(View::Week, 1440.0);
    assert_eq!(cols.len(), 7);
    assert!(cols.iter().all(|c| (c.w - 199.4).abs() < 1.0));
}

#[test]
fn a_lone_event_is_inset_3_and_sits_one_point_under_its_hour() {
    let placed = place(&[timed("a", (9, 0), (10, 0))], 380.0);
    let a = by(&placed, "a");
    assert_eq!((a.x, a.w), (3.0, 374.0));
    assert_eq!(a.y, 62.0 + 1.0);
    assert_eq!(a.h, 62.0 - 3.0);
    assert_eq!((a.start_minute, a.end_minute), (540, 600));
}

#[test]
fn two_overlapping_events_split_the_column_in_half() {
    let placed = place(
        &[timed("a", (9, 0), (10, 0)), timed("b", (9, 30), (10, 30))],
        380.0,
    );
    let (a, b) = (by(&placed, "a"), by(&placed, "b"));
    assert_eq!((a.lane, a.lanes, b.lane, b.lanes), (0, 2, 1, 2));
    assert_eq!(a.w, 187.0);
    assert_eq!(b.x, 3.0 + 187.0);
}

#[test]
fn three_at_once_take_a_third_each() {
    let placed = place(
        &[
            timed("a", (9, 0), (10, 0)),
            timed("b", (9, 0), (10, 0)),
            timed("c", (9, 0), (10, 0)),
        ],
        300.0,
    );
    assert!(placed.iter().all(|p| p.lanes == 3));
    let mut lanes: Vec<_> = placed.iter().map(|p| p.lane).collect();
    lanes.sort();
    assert_eq!(lanes, [0, 1, 2]);
    assert!(placed.iter().all(|p| (p.w - 98.0).abs() < 0.01));
}

#[test]
fn a_chain_reuses_a_lane_once_it_is_free_and_stays_one_cluster() {
    let placed = place(
        &[
            timed("a", (9, 0), (10, 0)),
            timed("b", (9, 30), (11, 0)),
            timed("c", (10, 0), (11, 0)),
        ],
        300.0,
    );
    assert_eq!(by(&placed, "c").lane, 0);
    assert!(placed.iter().all(|p| p.lanes == 2));
}

#[test]
fn an_event_is_widened_into_free_lanes_to_its_right() {
    let placed = place(
        &[
            timed("a", (9, 0), (12, 0)),
            timed("b", (9, 0), (10, 0)),
            timed("c", (9, 0), (10, 0)),
            timed("d", (10, 0), (11, 0)),
        ],
        300.0,
    );
    let d = by(&placed, "d");
    assert_eq!(d.lanes, 3);
    assert!(d.w > by(&placed, "b").w);
}

#[test]
fn a_nested_event_shares_with_its_parent_and_the_parent_keeps_its_lane() {
    let placed = place(
        &[
            timed("outer", (9, 0), (12, 0)),
            timed("inner", (10, 0), (11, 0)),
        ],
        300.0,
    );
    assert_eq!(by(&placed, "outer").lane, 0);
    assert_eq!(by(&placed, "inner").lane, 1);
}

#[test]
fn back_to_back_events_do_not_share_a_column() {
    let placed = place(
        &[timed("a", (9, 0), (10, 0)), timed("b", (10, 0), (11, 0))],
        300.0,
    );
    assert!(placed.iter().all(|p| p.lanes == 1 && p.w == 294.0));
}

#[test]
fn a_five_minute_event_is_drawn_16_tall() {
    let placed = place(&[timed("a", (9, 0), (9, 5))], 300.0);
    assert_eq!(by(&placed, "a").h, 16.0);
}

#[test]
fn a_short_event_still_crowds_the_event_right_after_it() {
    let placed = place(
        &[timed("a", (9, 0), (9, 5)), timed("b", (9, 10), (10, 0))],
        300.0,
    );
    assert!(placed.iter().all(|p| p.lanes == 2));
}

#[test]
fn an_event_starting_before_the_window_keeps_a_negative_y_and_is_not_dropped() {
    let placed = place(&[timed("a", (7, 0), (9, 0))], 300.0);
    let a = by(&placed, "a");
    assert_eq!(a.y, -62.0 + 1.0);
    assert_eq!(a.start_minute, 420);
}

#[test]
fn an_event_after_the_window_is_placed_below_it() {
    let placed = place(&[timed("a", (20, 0), (21, 0))], 300.0);
    assert_eq!(by(&placed, "a").y, 12.0 * 62.0 + 1.0);
}

#[test]
fn an_overnight_event_is_clipped_to_the_day_and_says_it_continues() {
    let late = Occurrence::timed("n", "n", at(29, 22, 0), at(30, 1, 0));
    let placed = place(&[late], 300.0);
    let n = by(&placed, "n");
    assert_eq!((n.start_minute, n.end_minute), (0, 60));
    assert!(n.continues_before && !n.continues_after);

    let early = Occurrence::timed("m", "m", at(29, 23, 0), at(30, 2, 0));
    let placed = place_day(day(29), &[early], 300.0, &TimeAxis::default());
    let m = by(&placed, "m");
    assert_eq!((m.start_minute, m.end_minute), (1380, 1440));
    assert!(m.continues_after && !m.continues_before);
}

#[test]
fn events_of_other_days_and_all_day_events_are_not_placed() {
    let other = Occurrence::timed("x", "x", at(29, 9, 0), at(29, 10, 0));
    let all_day = Occurrence::all_day("y", "y", day(30), day(30));
    assert!(place(&[other, all_day], 300.0).is_empty());
}

#[test]
fn the_day_a_clock_skips_an_hour_is_placed_by_wall_clock_and_nothing_is_lost() {
    let sunday = NaiveDate::from_ymd_opt(2027, 3, 14).unwrap();
    let before = Occurrence::timed(
        "a",
        "a",
        Moment::new(sunday, 1, 30),
        Moment::new(sunday, 3, 30),
    );
    let after = Occurrence::timed(
        "b",
        "b",
        Moment::new(sunday, 3, 30),
        Moment::new(sunday, 4, 0),
    );
    let placed = place_day(sunday, &[before, after], 300.0, &TimeAxis::default());
    assert_eq!(placed.len(), 2);
    assert_eq!(by(&placed, "a").end_minute, 210);
    assert_eq!(by(&placed, "b").start_minute, 210);
    assert!(placed.iter().all(|p| p.lanes == 1));
}

#[test]
fn a_nonstandard_axis_moves_every_event() {
    let axis = TimeAxis {
        first_hour: 6,
        last_hour: 20,
        points_per_hour: 40.0,
    };
    let placed = place_day(day(30), &[timed("a", (9, 0), (10, 0))], 300.0, &axis);
    assert_eq!(placed[0].y, 3.0 * 40.0 + 1.0);
}

fn all_day_over(first: u32, last: u32, id: &str) -> Occurrence {
    Occurrence::all_day(id, id, day(first), day(last))
}

#[test]
fn an_all_day_event_spanning_a_week_shows_in_every_column_with_its_ends_marked() {
    let dates: Vec<NaiveDate> = (23..=29).map(day).collect();
    let cells = all_day_cells(&dates, &[all_day_over(22, 30, "trip")], 2);
    assert_eq!(cells.len(), 7);
    assert!(cells.iter().all(|c| c.chips.len() == 1 && c.overflow == 0));
    assert!(cells[0].chips[0].continues_before);
    assert!(cells[6].chips[0].continues_after);
    let inner = &cells[3].chips[0];
    assert!(inner.continues_before && inner.continues_after);
}

#[test]
fn a_chip_starts_and_ends_here_when_the_event_does() {
    let cells = all_day_cells(&[day(23)], &[all_day_over(23, 23, "a")], 2);
    let chip = &cells[0].chips[0];
    assert!(!chip.continues_before && !chip.continues_after);
}

#[test]
fn all_day_overflow_counts_what_does_not_fit() {
    let events = [
        all_day_over(23, 23, "a"),
        all_day_over(23, 23, "b"),
        all_day_over(23, 23, "c"),
        all_day_over(23, 23, "d"),
    ];
    let cells = all_day_cells(&[day(23), day(24)], &events, 2);
    assert_eq!(cells[0].chips.len(), 2);
    assert_eq!(cells[0].overflow, 2);
    assert_eq!(cells[1], AllDayCell::default());
}

#[test]
fn a_timed_event_of_a_day_or_more_goes_to_the_all_day_row() {
    let long = Occurrence::timed("c", "c", at(23, 9, 0), at(24, 9, 0));
    let overnight = Occurrence::timed("n", "n", at(23, 22, 0), at(24, 1, 0));
    let cells = all_day_cells(&[day(23), day(24)], &[long, overnight], 3);
    assert_eq!(cells[0].chips.len(), 1);
    assert_eq!(cells[0].chips[0].id, "c");
    assert_eq!(cells[1].chips.len(), 1);
}

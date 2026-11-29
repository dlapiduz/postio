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

mod card {
    use super::*;
    use postio_ui::calendar::card::{CardLine, accessible_label, card, hour_marks, now_line};
    use postio_ui::calendar::grid::Reply;

    fn rich() -> Occurrence {
        let mut o = timed("a", (9, 0), (10, 30));
        o.title = "Atlas standup".to_owned();
        o.calendar_name = "Work".to_owned();
        o.detail = "Room 2".to_owned();
        o.people = vec!["A".to_owned(), "B".to_owned()];
        o
    }

    fn kinds(lines: &[CardLine]) -> Vec<&'static str> {
        lines
            .iter()
            .map(|l| match l {
                CardLine::Title(_) => "title",
                CardLine::Time(_) => "time",
                CardLine::Detail(_) => "detail",
                CardLine::Avatars(_) => "avatars",
            })
            .collect()
    }

    #[test]
    fn a_wide_card_under_34_tall_shows_only_the_title() {
        assert_eq!(kinds(&card(&rich(), 300.0, 33.0).lines), ["title"]);
    }

    #[test]
    fn a_wide_card_from_34_tall_adds_time_and_calendar() {
        let lines = card(&rich(), 300.0, 34.0).lines;
        assert_eq!(kinds(&lines), ["title", "time"]);
        assert_eq!(
            lines[1],
            CardLine::Time("09:00\u{2013}10:30 \u{b7} Work".to_owned())
        );
    }

    #[test]
    fn a_wide_card_from_56_tall_adds_the_location_or_notes() {
        let lines = card(&rich(), 300.0, 56.0).lines;
        assert_eq!(kinds(&lines), ["title", "time", "detail"]);
        assert_eq!(lines[2], CardLine::Detail("Room 2".to_owned()));
    }

    #[test]
    fn a_wide_card_from_84_tall_adds_the_attendees() {
        let lines = card(&rich(), 300.0, 84.0).lines;
        assert_eq!(kinds(&lines), ["title", "time", "detail", "avatars"]);
    }

    #[test]
    fn a_narrow_card_shows_the_time_from_34_without_the_calendar() {
        let narrow = card(&rich(), 159.0, 200.0);
        assert!(narrow.narrow);
        assert_eq!(kinds(&narrow.lines), ["title", "time"]);
        assert_eq!(
            narrow.lines[1],
            CardLine::Time("09:00\u{2013}10:30".to_owned())
        );
        assert_eq!(kinds(&card(&rich(), 159.0, 33.0).lines), ["title"]);
    }

    #[test]
    fn a_card_exactly_160_wide_is_wide() {
        assert!(!card(&rich(), 160.0, 100.0).narrow);
    }

    #[test]
    fn empty_detail_and_no_attendees_leave_no_empty_lines() {
        let mut o = rich();
        o.detail.clear();
        o.people.clear();
        assert_eq!(kinds(&card(&o, 300.0, 120.0).lines), ["title", "time"]);
    }

    #[test]
    fn an_unanswered_invitation_is_hatched_with_a_question_mark_after_the_title() {
        let mut o = rich();
        o.reply = Reply::NeedsAction;
        let c = card(&o, 300.0, 20.0);
        assert!(c.hatched);
        assert_eq!(c.lines[0], CardLine::Title("Atlas standup ?".to_owned()));
        assert!(!card(&rich(), 300.0, 20.0).hatched);
    }

    #[test]
    fn the_accessible_label_is_title_time_calendar_and_your_reply() {
        let mut o = rich();
        o.reply = Reply::Accepted;
        assert_eq!(
            accessible_label(&o),
            "Atlas standup, 09:00\u{2013}10:30, Work calendar, you accepted"
        );
        o.reply = Reply::NeedsAction;
        assert!(accessible_label(&o).ends_with("you have not answered"));
        o.reply = Reply::Tentative;
        assert!(accessible_label(&o).ends_with("you said maybe"));
        o.reply = Reply::Declined;
        assert!(accessible_label(&o).ends_with("you declined"));
    }

    #[test]
    fn with_no_reply_to_give_the_label_stops_at_the_calendar() {
        assert_eq!(
            accessible_label(&rich()),
            "Atlas standup, 09:00\u{2013}10:30, Work calendar"
        );
    }

    #[test]
    fn an_all_day_event_is_labelled_all_day() {
        let mut o = Occurrence::all_day("y", "Offsite", day(23), day(25));
        o.calendar_name = "Work calendar".to_owned();
        assert_eq!(accessible_label(&o), "Offsite, all day, Work calendar");
    }

    #[test]
    fn the_now_line_sits_in_todays_column_with_the_time_as_its_label() {
        let cols = columns(View::Plan, 1440.0);
        let dates: Vec<NaiveDate> = (0..7).map(|i| day(30 - i as u32)).rev().collect();
        let now = at(30, 11, 20);
        let line = now_line(now, &dates, &cols, &TimeAxis::default()).unwrap();
        assert_eq!(line.column, 6);
        assert_eq!((line.x, line.w), (cols[6].x, cols[6].w));
        assert_eq!(line.label, "11:20");
        assert!((line.y - 206.67).abs() < 0.01);
        assert_eq!(line.label_y, line.y - 7.0);
    }

    #[test]
    fn the_now_line_is_absent_when_today_is_not_on_screen() {
        let cols = columns(View::Day, 660.0);
        assert!(now_line(at(30, 9, 0), &[day(29)], &cols, &TimeAxis::default()).is_none());
    }

    #[test]
    fn hour_marks_run_from_the_first_to_the_last_visible_hour() {
        let marks = hour_marks(&TimeAxis::default());
        assert_eq!(marks.len(), 12);
        assert_eq!((marks[0].y, marks[0].label.as_str()), (0.0, "08:00"));
        assert_eq!(
            (marks[11].y, marks[11].label.as_str()),
            (11.0 * 62.0, "19:00")
        );
    }
}

mod load {
    use super::*;
    use postio_ui::calendar::grid::Reply;
    use postio_ui::calendar::load::{
        DayLoad, WorkDay, day_load, duration, header_note, month_summary, week_summary,
    };

    fn load_of(events: &[Occurrence]) -> DayLoad {
        day_load(day(30), events, &WorkDay::default())
    }

    fn booked(meetings: usize, meeting_minutes: u32, focus_minutes: u32) -> DayLoad {
        DayLoad {
            meetings,
            meeting_minutes,
            focus_minutes,
            work_minutes: 540,
        }
    }

    #[test]
    fn durations_read_as_hours_and_minutes() {
        let words: Vec<String> = [0, 45, 60, 90, 120, 750].map(duration).to_vec();
        assert_eq!(words, ["0m", "45m", "1h", "1h 30m", "2h", "12h 30m"]);
    }

    #[test]
    fn overlapping_meetings_count_their_union_not_their_sum() {
        let load = load_of(&[timed("a", (9, 0), (10, 0)), timed("b", (9, 30), (10, 30))]);
        assert_eq!((load.meetings, load.meeting_minutes), (2, 90));
    }

    #[test]
    fn only_the_working_day_counts_and_an_event_across_its_edge_is_clipped() {
        let load = load_of(&[
            timed("early", (7, 0), (8, 0)),
            timed("edge", (8, 0), (10, 0)),
            timed("late", (17, 30), (19, 0)),
        ]);
        assert_eq!((load.meetings, load.meeting_minutes), (2, 60 + 30));
    }

    #[test]
    fn all_day_and_declined_events_are_not_meetings() {
        let mut declined = timed("d", (11, 0), (12, 0));
        declined.reply = Reply::Declined;
        let banner = Occurrence::all_day("b", "b", day(30), day(30));
        assert_eq!(load_of(&[declined, banner]).meetings, 0);
    }

    #[test]
    fn a_configured_working_day_moves_the_window() {
        let work = WorkDay {
            start_minute: 8 * 60,
            minutes: 8 * 60,
        };
        let load = day_load(day(30), &[timed("a", (8, 0), (9, 0))], &work);
        assert_eq!((load.meeting_minutes, load.work_minutes), (60, 480));
    }

    #[test]
    fn the_header_summary_names_meetings_and_free_time() {
        assert_eq!(booked(6, 330, 0).summary(), "6 meetings \u{b7} 3h 30m free");
    }

    #[test]
    fn focus_joins_the_summary_once_it_exists() {
        assert_eq!(
            booked(6, 330, 120).summary(),
            "6 meetings \u{b7} 2h focus \u{b7} 1h 30m free"
        );
    }

    #[test]
    fn one_meeting_and_none_and_a_full_day_are_worded_alone() {
        assert_eq!(booked(1, 60, 0).summary(), "1 meeting \u{b7} 8h free");
        assert_eq!(booked(0, 0, 0).summary(), "No meetings \u{b7} 9h free");
        assert_eq!(
            booked(9, 600, 0).summary(),
            "9 meetings \u{b7} no free time"
        );
    }

    #[test]
    fn the_bar_is_meetings_then_focus_as_fractions_of_the_working_day() {
        let load = booked(6, 270, 135);
        assert_eq!(load.meeting_fraction(), 0.5);
        assert_eq!(load.focus_fraction(), 0.25);
    }

    #[test]
    fn the_bar_never_overflows_its_track() {
        let load = booked(9, 700, 200);
        assert_eq!(load.meeting_fraction(), 1.0);
        assert_eq!(load.focus_fraction(), 0.0);
    }

    #[test]
    fn the_bar_has_a_spoken_equivalent() {
        assert_eq!(
            booked(6, 330, 0).tooltip(),
            "6 meetings, 5h 30m booked of 9h, 3h 30m free"
        );
        assert_eq!(
            booked(6, 330, 120).tooltip(),
            "6 meetings, 5h 30m booked of 9h, 2h focus, 1h 30m free"
        );
    }

    #[test]
    fn a_header_says_as_much_as_its_column_has_room_for() {
        let load = booked(6, 330, 0);
        assert_eq!(header_note(&load, 380.0), load.summary());
        assert_eq!(header_note(&load, 199.0), "5h 30m meetings");
        assert_eq!(header_note(&load, 120.0), "");
        assert_eq!(header_note(&booked(0, 0, 0), 199.0), "No meetings");
    }

    #[test]
    fn the_week_footer_totals_meetings() {
        let week = [booked(3, 480, 0), booked(4, 360, 0)];
        assert_eq!(week_summary(&week), "This week: 14h meetings");
        assert_eq!(week_summary(&[booked(0, 0, 0)]), "This week: no meetings");
    }

    #[test]
    fn the_week_footer_adds_blocked_focus_only_when_there_is_some() {
        let week = [booked(3, 480, 180), booked(4, 360, 180)];
        assert_eq!(
            week_summary(&week),
            "This week: 14h meetings \u{b7} 6h focus blocked"
        );
    }

    #[test]
    fn the_month_footer_names_the_month() {
        let loads = [booked(3, 3660, 0)];
        assert_eq!(month_summary(day(30), &loads), "November: 61h meetings");
    }
}

mod month {
    use super::*;
    use chrono::Weekday;
    use postio_ui::calendar::load::WorkDay;
    use postio_ui::calendar::month::{MonthCell, MonthGrid, month_grid};

    fn grid(week_start: Weekday, events: &[Occurrence]) -> MonthGrid {
        month_grid(day(15), week_start, day(24), events, &WorkDay::default())
    }

    fn cell(grid: &MonthGrid, date: NaiveDate) -> &MonthCell {
        grid.weeks
            .iter()
            .flatten()
            .find(|c| c.date == date)
            .unwrap()
    }

    #[test]
    fn a_month_starting_on_a_sunday_opens_on_the_first_with_sunday_weeks() {
        let g = grid(Weekday::Sun, &[]);
        assert_eq!(g.weeks.len(), 5);
        assert!(g.weeks.iter().all(|w| w.len() == 7));
        assert_eq!(g.weeks[0][0].date, day(1));
        assert_eq!(
            g.weeks[4][6].date,
            NaiveDate::from_ymd_opt(2026, 12, 5).unwrap()
        );
    }

    #[test]
    fn the_same_month_with_monday_weeks_opens_in_october_and_needs_a_sixth_row() {
        let g = grid(Weekday::Mon, &[]);
        assert_eq!(g.weeks.len(), 6);
        assert_eq!(
            g.weeks[0][0].date,
            NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()
        );
        assert!(!g.weeks[0][0].in_month && g.weeks[0][6].in_month);
    }

    #[test]
    fn a_month_starting_on_a_monday_opens_on_the_first_with_monday_weeks_and_a_week_early_with_sunday()
     {
        let june = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
        let work = WorkDay::default();
        let mon = month_grid(june, Weekday::Mon, june, &[], &work);
        assert_eq!(mon.weeks.len(), 5);
        assert_eq!(
            mon.weeks[0][0].date,
            NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()
        );
        let sun = month_grid(june, Weekday::Sun, june, &[], &work);
        assert_eq!(
            sun.weeks[0][0].date,
            NaiveDate::from_ymd_opt(2026, 5, 31).unwrap()
        );
    }

    #[test]
    fn weekends_are_saturday_and_sunday_whatever_the_week_start() {
        for start in [Weekday::Sun, Weekday::Mon] {
            let g = grid(start, &[]);
            assert!(cell(&g, day(14)).weekend && !cell(&g, day(13)).weekend);
            assert!(cell(&g, day(8)).weekend && !cell(&g, day(9)).weekend);
        }
    }

    #[test]
    fn today_is_marked_once() {
        let g = grid(Weekday::Sun, &[]);
        let todays: Vec<_> = g.weeks.iter().flatten().filter(|c| c.today).collect();
        assert_eq!(todays.len(), 1);
        assert_eq!(todays[0].date, day(24));
    }

    #[test]
    fn the_first_of_a_month_carries_its_month_name() {
        let g = grid(Weekday::Sun, &[]);
        assert_eq!(cell(&g, day(2)).label, "2");
        assert_eq!(cell(&g, day(1)).label, "Nov 1");
        let dec1 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(cell(&g, dec1).label, "Dec 1");
    }

    #[test]
    fn a_cell_shows_three_events_and_counts_the_rest() {
        let events: Vec<Occurrence> = (0..5)
            .map(|i| Occurrence::timed(&format!("e{i}"), "x", at(18, 9 + i, 0), at(18, 10 + i, 0)))
            .collect();
        let g = grid(Weekday::Sun, &events);
        let c = cell(&g, day(18));
        assert_eq!(c.items.len(), 3);
        assert_eq!((c.more, c.more_label.as_deref()), (2, Some("+2 more")));
        assert_eq!(cell(&g, day(19)).more_label, None);
    }

    #[test]
    fn all_day_events_come_first_then_timed_ones_by_start() {
        let events = [
            timed_on(18, "late", (15, 0), (16, 0)),
            timed_on(18, "early", (9, 0), (10, 0)),
            Occurrence::all_day("trip", "Offsite", day(17), day(19)),
        ];
        let g = grid(Weekday::Sun, &events);
        let ids: Vec<_> = cell(&g, day(18))
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect();
        assert_eq!(ids, ["trip", "early", "late"]);
        assert_eq!(cell(&g, day(18)).items[0].time, "");
        assert_eq!(cell(&g, day(18)).items[1].time, "09:00");
        assert_eq!(cell(&g, day(19)).items[0].id, "trip");
        assert!(cell(&g, day(20)).items.is_empty());
    }

    fn timed_on(d: u32, id: &str, start: (u16, u16), end: (u16, u16)) -> Occurrence {
        Occurrence::timed(id, id, at(d, start.0, start.1), at(d, end.0, end.1))
    }

    #[test]
    fn the_load_line_follows_the_days_meetings() {
        let events = [timed_on(18, "a", (9, 0), (13, 30))];
        let g = grid(Weekday::Sun, &events);
        assert_eq!(cell(&g, day(18)).load.meeting_fraction(), 0.5);
        assert_eq!(cell(&g, day(19)).load.meeting_fraction(), 0.0);
    }

    #[test]
    fn the_footer_totals_the_days_of_the_month_only() {
        let events = [
            timed_on(18, "a", (9, 0), (11, 0)),
            Occurrence::timed(
                "o",
                "o",
                Moment::new(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(), 9, 0),
                Moment::new(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(), 12, 0),
            ),
        ];
        assert_eq!(grid(Weekday::Sun, &events).summary, "November: 2h meetings");
    }

    #[test]
    fn a_cell_has_a_spoken_form() {
        let events = [
            timed_on(18, "a", (9, 0), (10, 0)),
            timed_on(18, "b", (11, 0), (12, 0)),
        ];
        let g = grid(Weekday::Sun, &events);
        assert_eq!(
            cell(&g, day(18)).accessible,
            "Wednesday 18 November, 2 events"
        );
        assert_eq!(
            cell(&g, day(19)).accessible,
            "Thursday 19 November, no events"
        );
    }
}

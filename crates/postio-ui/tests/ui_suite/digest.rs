use postio_config::DigestRule;

use postio_ui::digest::*;

#[test]
fn the_list_tab_counts_the_messages() {
    assert_eq!(list_tab(1), "1 message");
    assert_eq!(list_tab(14), "14 messages");
}

#[test]
fn a_topic_heading_carries_its_count_and_its_sources() {
    let mut statements = vec![
        statement("Rates", 1),
        statement("Rates", 2),
        statement("Rates", 3),
        statement("Engineering reading", 4),
    ];
    statements[1].reference.message = statements[0].reference.message;
    let runs = topics(&statements);
    assert_eq!(
        topic_heading(&runs[0]),
        "Rates \u{b7} 3 statements from 2 messages"
    );
    assert_eq!(
        topic_heading(&runs[1]),
        "Engineering reading \u{b7} 1 statement from 1 message"
    );
}

#[test]
fn a_reference_card_names_its_number_sender_and_subject() {
    assert_eq!(
        reference_title(3, Some("Ada Moreno"), Some("The rate decision")),
        "Reference 3 \u{b7} Ada Moreno \u{b7} The rate decision"
    );
    assert_eq!(
        reference_title(3, None, Some("Plans")),
        "Reference 3 \u{b7} Plans"
    );
    assert_eq!(reference_title(3, None, None), "Reference 3");
}

fn today() -> jiff::civil::Date {
    jiff::civil::Date::new(2026, 9, 26).expect("a real date")
}

fn rule(name: &str, queries: &[&str]) -> DigestRule {
    DigestRule {
        name: name.to_owned(),
        queries: queries.iter().map(|query| (*query).to_owned()).collect(),
        ..DigestRule::default()
    }
}

#[test]
fn an_operator_the_language_cannot_read_is_named_by_rule_and_place() {
    let found = unreadable_queries(
        &rule(
            "Newsletters",
            &["from:news@localfirst.example", "from:", "after:2026-"],
        ),
        today(),
    );
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found[0].contains("Newsletters") && found[0].contains('2') && found[0].contains("from:"),
        "{}",
        found[0]
    );
    assert!(
        found[1].contains('3') && found[1].contains("after:2026-"),
        "{}",
        found[1]
    );
}

#[test]
fn a_blank_query_reads_as_nothing() {
    let found = unreadable_queries(&rule("School", &["   "]), today());
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("School"), "{}", found[0]);
}

#[test]
fn queries_the_language_reads_in_full_are_not_reported() {
    let found = unreadable_queries(
        &rule(
            "Lists",
            &[
                "from:news@localfirst.example",
                "list:harbour-dev.lists.example.org",
                "is:unread invoice after:yesterday",
            ],
        ),
        today(),
    );
    assert!(found.is_empty(), "{found:?}");
    assert_eq!(
        unreadable_queries(&rule("Lists", &["is:someday"]), today()).len(),
        1,
        "and one it cannot read is reported"
    );
}

#[test]
fn a_rule_says_when_it_delivers() {
    let toml = |text: &str| {
        postio_config::Config::from_toml_str(text)
            .expect("a config")
            .focus
            .digests
            .remove(0)
    };
    let weekly = toml(
        "[[focus.digests]]\nname = \"N\"\nmatch = [\"from:a@b.test\"]\ncadence = \"weekly\"\nday = \"sunday\"\nat = \"09:00\"\n",
    );
    assert_eq!(rule_when(&weekly).as_deref(), Some("Weekly, Sunday 09:00"));
    let daily = toml(
        "[[focus.digests]]\nname = \"N\"\nmatch = [\"from:a@b.test\"]\ncadence = \"daily\"\nat = \"08:00\"\n",
    );
    assert_eq!(rule_when(&daily).as_deref(), Some("Daily, 08:00"));
    let monthly = toml(
        "[[focus.digests]]\nname = \"N\"\nmatch = [\"from:a@b.test\"]\ncadence = \"monthly\"\nday = 1\nat = \"09:00\"\n",
    );
    assert_eq!(rule_when(&monthly).as_deref(), Some("Monthly, day 1 09:00"));
}

#[test]
fn the_window_says_how_much_from_how_many_and_when() {
    let now = jiff::civil::datetime(2026, 9, 26, 16, 9, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap();
    let at = jiff::civil::datetime(2026, 9, 26, 16, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap();
    assert_eq!(
        window_subtitle(14, 6, at.clone(), now.clone()),
        "14 messages from 6 senders \u{b7} came due today 16:00"
    );
    assert_eq!(
        window_subtitle(
            1,
            1,
            at.clone() - jiff::SignedDuration::from_hours(24),
            now.clone()
        ),
        "1 message from 1 sender \u{b7} came due Fri 25 Sep, 16:00"
    );
}

#[test]
fn the_rule_dialog_says_what_it_would_catch_and_what_it_is_called() {
    assert_eq!(
        preview_heading(9),
        "Would have caught 9 messages in the last 90 days"
    );
    assert_eq!(
        preview_heading(1),
        "Would have caught 1 message in the last 90 days"
    );
    assert_eq!(preview_more(9, 4).as_deref(), Some("and 5 more"));
    assert_eq!(preview_more(3, 3), None);
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(rule_name(&names(&["Ledger"])), "Ledger");
    assert_eq!(
        rule_name(&names(&["Ledger", "Forge", "Rates", "Tides"])),
        "Ledger, Forge and 2 others"
    );
    let now = jiff::civil::datetime(2026, 9, 26, 16, 9, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .unwrap();
    assert_eq!(preview_day(now.clone(), now.clone()), "Today");
    assert_eq!(
        preview_day(
            now.clone() - jiff::SignedDuration::from_hours(24 * 3),
            now.clone()
        ),
        "Wed"
    );
    assert_eq!(
        preview_day(
            now.clone() - jiff::SignedDuration::from_hours(24 * 14),
            now.clone()
        ),
        "12 Sep"
    );
}

#[test]
fn the_rules_list_says_what_each_holds_and_how_to_make_one() {
    assert_eq!(holds(3), "holds 3");
    assert_eq!(
        rules_empty_hint(postio_core::Keymap::defaults()),
        "Press d on a message to digest its sender"
    );
    let linux = postio_core::Keymap::resolve_on(
        &Default::default(),
        postio_config::paths::Platform::Freedesktop,
    );
    assert_eq!(
        postio_ui::hints::line(&rules_footer(&linux)),
        "Return edit \u{b7} # remove and release \u{b7} Escape inbox"
    );
    assert!(remove_body(1).contains("1 message "));
}

fn statement(topic: &str, number: u32) -> postio_model::summary::SummaryStatement {
    postio_model::summary::SummaryStatement {
        topic: topic.to_owned(),
        text: format!("s{number}"),
        reference: postio_model::summary::SummaryReference {
            number,
            message: postio_model::MessageId::new(i64::from(number)),
            excerpt: String::new(),
        },
    }
}

#[test]
fn pages_toggle_only_with_a_summary_and_back_leaves_only_an_email() {
    assert_eq!(Page::opening(true), Page::Summary);
    assert_eq!(Page::opening(false), Page::List);
    assert_eq!(Page::Summary.toggled(true), Some(Page::List));
    assert_eq!(Page::List.toggled(true), Some(Page::Summary));
    assert_eq!(Page::List.toggled(false), None);
    assert_eq!(Page::Email.toggled(true), None);
    assert_eq!(Page::Email.back(), Some(Page::Summary));
    assert_eq!(Page::List.back(), None);
    assert!(!Page::Email.shows_header());
}

#[test]
fn stepping_a_reference_clamps_to_the_summarys_ends() {
    assert_eq!(step_reference(Some(0), -1, 3), Some(0));
    assert_eq!(step_reference(Some(1), 1, 3), Some(2));
    assert_eq!(step_reference(Some(2), 1, 3), Some(2));
    assert_eq!(step_reference(None, 1, 3), Some(1));
    assert_eq!(step_reference(None, 1, 0), None);
}

#[test]
fn statements_group_by_consecutive_topic() {
    let all = vec![
        statement("Sync", 1),
        statement("Sync", 2),
        statement("Town", 3),
        statement("Sync", 4),
    ];
    let runs = topics(&all);
    let shape: Vec<(&str, usize, usize)> = runs
        .iter()
        .map(|run| (run.name, run.start, run.statements.len()))
        .collect();
    assert_eq!(shape, vec![("Sync", 0, 2), ("Town", 2, 1), ("Sync", 3, 1)]);
}

#[test]
fn the_digest_windows_words() {
    use postio_model::listing::Cadence;
    assert_eq!(
        window_title(Some(Cadence::Weekly), "Newsletters"),
        "Weekly \u{b7} Newsletters"
    );
    assert_eq!(window_title(None, "Newsletters"), "Newsletters");
    assert_eq!(archive_all(14), "Archive all 14");
    assert_eq!(rule_line(None), "Edit rule and cadence");
    assert_eq!(
        rule_line(Some("Weekly, Sunday 09:00")),
        "Weekly, Sunday 09:00 \u{b7} Edit rule and cadence"
    );
    assert_eq!(source_line(Some(1), 14), "Source 2 of 14");
    assert_eq!(source_line(None, 14), "Source 0 of 14");
    assert!(cited_banner(3).starts_with("Cited as 3 in the summary"));
    assert_eq!(rule_count(1), "1 rule");
    assert_eq!(rule_count(4), "4 rules");
}

#[test]
fn like_this_without_a_model_names_the_table_to_fill_in() {
    assert!(LIKE_THIS_NEEDS_A_MODEL.contains("[focus.model]"));
    assert!(LIKE_THIS_NEEDS_A_MODEL.contains("like_this"));
}

#[test]
fn a_new_rule_is_weekly_on_sunday_at_nine() {
    let due = Schedule::new_rule().due().expect("a rule");
    assert_eq!(
        due,
        postio_config::Due::Weekly {
            day: jiff::civil::Weekday::Sunday,
            at: jiff::civil::Time::new(9, 0, 0, 0).ok().unwrap(),
        }
    );
}

#[test]
fn a_schedule_round_trips_and_a_bad_time_says_so() {
    let monthly = postio_config::Due::Monthly {
        day: 15,
        at: jiff::civil::Time::new(18, 30, 0, 0).ok().unwrap(),
    };
    let shown = Schedule::of(&monthly);
    assert_eq!(
        (shown.cadence, shown.month_day, shown.at.as_str()),
        (2, 14, "18:30")
    );
    assert_eq!(shown.due(), Ok(monthly));
    let mut bad = Schedule::new_rule();
    bad.at = "nine".into();
    assert_eq!(bad.due(), Err(TIME_ERROR.to_owned()));
}

#[test]
fn senders_make_from_queries_and_anything_else_opens_as_a_query() {
    let senders = vec![postio_model::EmailAddress::new(
        Some("Ada"),
        "Ada@Example.com",
    )];
    assert_eq!(sender_queries(&senders), vec!["from:ada@example.com"]);
    assert_eq!(sender_line(&senders), "ada@example.com");
    assert!(is_sender_rule(&sender_queries(&senders)));
    assert!(!is_sender_rule(&["list:weekly.example.org".to_owned()]));
    assert_eq!(split_queries(" a , ,b "), vec!["a", "b"]);
    assert_eq!(new_rule_heading(2), "Digest these senders");
    assert_eq!(create_words(true), "Save");
}

#[test]
fn a_rule_row_says_what_it_matches_when_it_comes_and_what_it_holds() {
    let mut daily = rule("Newsletters", &["from:news@example.com", "list:weekly"]);
    daily.cadence = "daily".to_owned();
    daily.at = "09:00".to_owned();
    let now = jiff::civil::date(2026, 9, 26)
        .at(12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .expect("a time");
    let rows = rule_rows(&[daily, rule("Odd", &["from:x@example.com"])], &[3], &now);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "Newsletters");
    assert_eq!(rows[0].matches, "from:news@example.com, list:weekly");
    assert_eq!(rows[0].when.as_deref(), Some("Daily, 09:00"));
    assert_eq!(rows[0].next.as_deref(), Some("next Sun 27 Sep, 09:00"));
    assert_eq!((rows[0].holds.as_str(), rows[0].held), ("holds 3", 3));
    assert_eq!(
        (rows[1].when.clone(), rows[1].held),
        (None, 0),
        "no cadence, nothing read yet"
    );
}

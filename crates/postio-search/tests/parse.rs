use postio_search::parse;
use postio_search::query::{Field, Filter, ParsedQuery, State, TokenKind};

fn today() -> jiff::civil::Date {
    jiff::civil::Date::new(2026, 8, 22).ok().unwrap()
}

fn q(input: &str) -> ParsedQuery {
    parse(input, today())
}

fn filters(input: &str) -> Vec<Filter> {
    q(input).filters().map(|c| c.filter.clone()).collect()
}

fn text(input: &str) -> Vec<String> {
    q(input).text_terms().map(|t| t.value.clone()).collect()
}

fn date(y: i32, m: u32, d: u32) -> jiff::civil::Date {
    jiff::civil::Date::new(y as i16, m as i8, d as i8)
        .ok()
        .unwrap()
}

#[test]
fn from_operator() {
    assert_eq!(filters("from:lena"), vec![Filter::From("lena".into())]);
}

#[test]
fn from_operator_with_full_address() {
    assert_eq!(
        filters("from:alice@example.com"),
        vec![Filter::From("alice@example.com".into())]
    );
}

#[test]
fn to_operator() {
    assert_eq!(
        filters("to:bob@example.com"),
        vec![Filter::To("bob@example.com".into())]
    );
}

#[test]
fn subject_operator() {
    assert_eq!(
        filters("subject:invoice"),
        vec![Filter::Subject("invoice".into())]
    );
}

#[test]
fn has_attach_and_has_attachment_are_the_same_filter() {
    assert_eq!(filters("has:attach"), vec![Filter::HasAttachment]);
    assert_eq!(filters("has:attachment"), vec![Filter::HasAttachment]);
    assert_eq!(filters("has:attachments"), vec![Filter::HasAttachment]);
}

#[test]
fn is_unread_and_is_flagged() {
    assert_eq!(filters("is:unread"), vec![Filter::Is(State::Unread)]);
    assert_eq!(filters("is:flagged"), vec![Filter::Is(State::Flagged)]);
    assert_eq!(filters("is:read"), vec![Filter::Is(State::Read)]);
}

#[test]
fn is_bulk_and_is_automated_are_states_of_their_own() {
    assert_eq!(filters("is:bulk"), vec![Filter::Is(State::Bulk)]);
    assert_eq!(filters("is:BULK"), vec![Filter::Is(State::Bulk)]);
    assert_eq!(filters("is:automated"), vec![Filter::Is(State::Automated)]);
    assert_eq!(filters("is:bul"), Vec::<Filter>::new());
}

#[test]
fn is_replied_is_a_state_of_its_own_and_its_prefix_stays_partial() {
    assert_eq!(filters("is:replied"), vec![Filter::Is(State::Replied)]);
    assert_eq!(filters("is:Replied"), vec![Filter::Is(State::Replied)]);
    assert_eq!(filters("is:repl"), Vec::<Filter>::new());
}

#[test]
fn is_starred_is_accepted_as_a_synonym_for_flagged() {
    assert_eq!(filters("is:starred"), vec![Filter::Is(State::Flagged)]);
}

#[test]
fn before_and_after_operators() {
    assert_eq!(
        filters("after:2026-01-01"),
        vec![Filter::After(date(2026, 1, 1))]
    );
    assert_eq!(
        filters("before:2026-02-01"),
        vec![Filter::Before(date(2026, 2, 1))]
    );
}

#[test]
fn in_operator() {
    assert_eq!(filters("in:archive"), vec![Filter::In("archive".into())]);
}

#[test]
fn filename_operator() {
    assert_eq!(
        filters("filename:contract"),
        vec![Filter::Filename("contract".into())]
    );
}

#[test]
fn list_operator() {
    assert_eq!(filters("list:lkml"), vec![Filter::List("lkml".into())]);
}

#[test]
fn account_operator() {
    assert_eq!(
        filters("account:work"),
        vec![Filter::Account("work".into())]
    );
    assert_eq!(
        filters(r#"account:"Work Mail""#),
        vec![Filter::Account("Work Mail".into())]
    );
    assert_eq!(
        filters("account:ada@example.com"),
        vec![Filter::Account("ada@example.com".into())]
    );
}

#[test]
fn account_composes_with_other_operators_and_with_negation() {
    assert_eq!(
        filters("account:work is:unread"),
        vec![Filter::Account("work".into()), Filter::Is(State::Unread),]
    );

    let parsed = q("-account:work");
    let clause = parsed.filters().next().unwrap();
    assert!(clause.negated, "`-account:` means every other account");
    assert_eq!(clause.filter, Filter::Account("work".into()));
}

#[test]
fn group_operator() {
    assert_eq!(
        filters("group:family"),
        vec![Filter::Group("family".into())]
    );
    assert_eq!(
        filters(r#"group:"Book club""#),
        vec![Filter::Group("Book club".into())]
    );
}

#[test]
fn group_composes_with_other_operators_and_with_negation() {
    assert_eq!(
        filters("group:family is:unread"),
        vec![Filter::Group("family".into()), Filter::Is(State::Unread)]
    );

    let parsed = q("-group:family");
    let clause = parsed.filters().next().unwrap();
    assert!(clause.negated, "`-group:` means everyone outside the group");
    assert_eq!(clause.filter, Filter::Group("family".into()));
}

#[test]
fn with_operator_lists_the_addresses_a_person_owns() {
    assert_eq!(
        filters("with:ada@work.example,ada@home.example"),
        vec![Filter::With(vec![
            "ada@work.example".into(),
            "ada@home.example".into()
        ])]
    );
    assert_eq!(
        filters("with:grace@example.org"),
        vec![Filter::With(vec!["grace@example.org".into()])]
    );
}

#[test]
fn a_half_typed_with_is_never_an_error() {
    let parsed = q("with:");
    assert!(
        matches!(
            parsed.tokens().first().map(|t| &t.kind),
            Some(TokenKind::Partial(_))
        ),
        "an empty `with:` is a partial, not a filter that matches nothing"
    );
    assert!(
        matches!(
            q("with:,").tokens().first().map(|t| &t.kind),
            Some(TokenKind::Partial(_))
        ),
        "nor is a value of nothing but separators"
    );
    assert_eq!(
        filters("with:ada@example.com,"),
        vec![Filter::With(vec!["ada@example.com".into()])],
        "a trailing comma is someone about to type the next address"
    );
    assert_eq!(
        filters("with:ada@"),
        vec![Filter::With(vec!["ada@".into()])],
        "half an address is still an address to look for, the way `group:fam` is"
    );
}

#[test]
fn with_composes_and_negates_like_any_other_filter() {
    assert_eq!(
        filters("with:ada@example.com is:unread"),
        vec![
            Filter::With(vec!["ada@example.com".into()]),
            Filter::Is(State::Unread)
        ]
    );
    let parsed = q("-with:ada@example.com");
    let clause = parsed.filters().next().unwrap();
    assert!(clause.negated, "`-with:` is mail not involving them");
    assert_eq!(clause.filter.field(), Field::With);
}

#[test]
fn header_operator_asks_whether_a_field_is_present() {
    // `header:x-mailer` (presence) must stay distinguishable from "value contains" all the way to
    // the executor: `value: None`, not an empty string (ADR 0025 Q6).
    assert_eq!(
        filters("header:x-mailer"),
        vec![Filter::Header {
            name: "x-mailer".into(),
            value: None
        }]
    );
}

#[test]
fn header_operator_binds_a_value_to_the_name_it_was_typed_with() {
    assert_eq!(
        filters("header:x-mailer=mutt"),
        vec![Filter::Header {
            name: "x-mailer".into(),
            value: Some("mutt".into())
        }]
    );
}

#[test]
fn a_header_name_is_stored_in_the_one_case_the_index_holds() {
    assert_eq!(
        filters("header:X-Mailer=Mutt"),
        vec![Filter::Header {
            name: "x-mailer".into(),
            // The value keeps the case it was typed in: a chip that lower-cased it would lie about
            // the query.
            value: Some("Mutt".into())
        }]
    );
}

#[test]
fn a_header_value_is_normalized_the_same_way_the_stored_one_is() {
    assert_eq!(
        filters("header:x-mailer=\"mutt   1.5.24\""),
        vec![Filter::Header {
            name: "x-mailer".into(),
            value: Some("mutt 1.5.24".into())
        }]
    );
}

#[test]
fn a_header_value_is_split_at_the_first_equals_not_the_last() {
    assert_eq!(
        filters("header:authentication-results=spf=pass"),
        vec![Filter::Header {
            name: "authentication-results".into(),
            value: Some("spf=pass".into())
        }]
    );
}

#[test]
fn a_header_value_may_contain_spaces_when_it_is_quoted() {
    assert_eq!(
        filters(r#"header:x-mailer="mutt 1.5""#),
        vec![Filter::Header {
            name: "x-mailer".into(),
            value: Some("mutt 1.5".into())
        }]
    );
}

#[test]
fn a_half_typed_header_value_means_presence_never_an_error() {
    assert_eq!(
        filters("header:x-mailer="),
        vec![Filter::Header {
            name: "x-mailer".into(),
            value: None
        }]
    );
}

#[test]
fn a_header_with_no_name_yet_is_a_partial() {
    for input in ["header:", "header:=", "header:=mutt"] {
        let parsed = q(input);
        assert_eq!(parsed.filters().count(), 0, "{input}");
        assert_eq!(parsed.partials().count(), 1, "{input}");
    }
}

#[test]
fn header_composes_with_other_operators_and_with_negation() {
    assert_eq!(
        filters("header:x-mailer=mutt is:unread"),
        vec![
            Filter::Header {
                name: "x-mailer".into(),
                value: Some("mutt".into())
            },
            Filter::Is(State::Unread)
        ]
    );

    let parsed = q("-header:precedence=bulk");
    let clause = parsed.filters().next().unwrap();
    assert!(
        clause.negated,
        "`-header:` excludes, like every other operator"
    );
    assert_eq!(
        clause.filter,
        Filter::Header {
            name: "precedence".into(),
            value: Some("bulk".into())
        }
    );
}

#[test]
fn larger_operator_with_size_suffixes() {
    assert_eq!(filters("larger:1M"), vec![Filter::Larger(1024 * 1024)]);
    assert_eq!(filters("larger:1m"), vec![Filter::Larger(1024 * 1024)]);
    assert_eq!(filters("larger:1MB"), vec![Filter::Larger(1024 * 1024)]);
    assert_eq!(filters("larger:512k"), vec![Filter::Larger(512 * 1024)]);
    assert_eq!(
        filters("larger:2G"),
        vec![Filter::Larger(2 * 1024 * 1024 * 1024)]
    );
    assert_eq!(filters("larger:1024"), vec![Filter::Larger(1024)]);
    assert_eq!(filters("larger:1.5M"), vec![Filter::Larger(1_572_864)]);
}

#[test]
fn smaller_operator() {
    assert_eq!(filters("smaller:1M"), vec![Filter::Smaller(1024 * 1024)]);
}

#[test]
fn operator_names_are_case_insensitive_but_values_are_not() {
    assert_eq!(filters("FROM:Alice"), vec![Filter::From("Alice".into())]);
    assert_eq!(filters("Is:Unread"), vec![Filter::Is(State::Unread)]);
}

#[test]
fn operators_compose_with_each_other_and_with_free_text() {
    let parsed = q("from:alice after:2026-01-01 has:attachment kubernetes");
    assert_eq!(
        parsed
            .filters()
            .map(|c| c.filter.clone())
            .collect::<Vec<_>>(),
        vec![
            Filter::From("alice".into()),
            Filter::After(date(2026, 1, 1)),
            Filter::HasAttachment,
        ]
    );
    assert_eq!(
        parsed
            .text_terms()
            .map(|t| t.value.clone())
            .collect::<Vec<_>>(),
        vec!["kubernetes".to_string()]
    );
}

#[test]
fn the_canvas_query_parses() {
    let parsed = q("from:lena after:aug1 has:attach");
    assert_eq!(
        parsed
            .filters()
            .map(|c| c.filter.clone())
            .collect::<Vec<_>>(),
        vec![
            Filter::From("lena".into()),
            Filter::After(date(2026, 8, 1)),
            Filter::HasAttachment,
        ]
    );
    assert!(parsed.text_terms().next().is_none());
    assert!(parsed.partials().next().is_none());
}

#[test]
fn free_text_can_surround_operators() {
    let parsed = q("kubernetes from:alice migration");
    assert_eq!(
        parsed
            .text_terms()
            .map(|t| t.value.clone())
            .collect::<Vec<_>>(),
        vec!["kubernetes".to_string(), "migration".to_string()]
    );
    assert_eq!(filters("kubernetes from:alice migration").len(), 1);
}

#[test]
fn repeated_operators_are_all_kept() {
    assert_eq!(
        filters("from:alice from:bob"),
        vec![Filter::From("alice".into()), Filter::From("bob".into())]
    );
}

#[test]
fn extra_whitespace_is_irrelevant() {
    let parsed = q("   from:alice \t  has:attach   kubernetes  ");
    assert_eq!(parsed.filters().count(), 2);
    assert_eq!(parsed.text_terms().count(), 1);
}

#[test]
fn quoted_operator_value() {
    assert_eq!(
        filters(r#"subject:"quarterly report""#),
        vec![Filter::Subject("quarterly report".into())]
    );
}

#[test]
fn quoted_free_text_is_one_term() {
    assert_eq!(
        text(r#""quarterly report" kubernetes"#),
        vec!["quarterly report".to_string(), "kubernetes".to_string()]
    );
}

#[test]
fn a_quoted_word_says_it_was_quoted() {
    let quoted: Vec<(String, bool)> = q(r#""hanah" hannah"#)
        .text_terms()
        .map(|term| (term.value.clone(), term.quoted))
        .collect();
    assert_eq!(
        quoted,
        vec![("hanah".to_owned(), true), ("hannah".to_owned(), false)]
    );
}

#[test]
fn an_unterminated_quote_is_still_a_value() {
    assert_eq!(
        filters(r#"subject:"quarterly rep"#),
        vec![Filter::Subject("quarterly rep".into())]
    );
    assert_eq!(
        text(r#"hello "world"#),
        vec!["hello".to_string(), "world".to_string()]
    );
}

#[test]
fn a_lone_quote_is_not_a_term() {
    let parsed = q(r#"from:alice ""#);
    assert_eq!(parsed.filters().count(), 1);
    assert_eq!(parsed.text_terms().count(), 0);
}

#[test]
fn quoted_value_may_contain_a_colon() {
    assert_eq!(
        filters(r#"subject:"re: invoice""#),
        vec![Filter::Subject("re: invoice".into())]
    );
}

#[test]
fn negated_operator() {
    let parsed = q("-from:bob");
    let clause = parsed.filters().next().unwrap();
    assert!(clause.negated);
    assert_eq!(clause.filter, Filter::From("bob".into()));
}

#[test]
fn negated_free_text() {
    let parsed = q("kubernetes -docker");
    let terms: Vec<_> = parsed.text_terms().collect();
    assert_eq!(terms.len(), 2);
    assert!(!terms[0].negated);
    assert!(terms[1].negated);
    assert_eq!(terms[1].value, "docker");
}

#[test]
fn not_prefix_is_also_negation() {
    let parsed = q("NOT:from:bob");
    assert!(parsed.filters().next().is_none());
}

#[test]
fn a_bare_dash_is_free_text_not_a_negation() {
    let parsed = q("-");
    assert_eq!(parsed.filters().count(), 0);
    assert_eq!(parsed.partials().count(), 0);
    assert_eq!(parsed.text_terms().count(), 0);
}

#[test]
fn a_dash_inside_a_word_does_not_negate() {
    assert_eq!(text("re-index"), vec!["re-index".to_string()]);
}

#[test]
fn negated_partial_is_still_partial() {
    let parsed = q("-is:");
    let partial = parsed.partials().next().unwrap();
    assert!(partial.negated);
    assert_eq!(partial.field, Field::Is);
}

#[test]
fn empty_input_is_an_empty_query() {
    let parsed = q("");
    assert!(parsed.is_empty());
    assert_eq!(parsed.tokens().len(), 0);
    assert_eq!(parsed.fts_match(), None);
}

#[test]
fn whitespace_only_input_is_an_empty_query() {
    assert!(q("   \t ").is_empty());
}

#[test]
fn operator_with_no_value_yet_is_a_partial() {
    for (input, field) in [
        ("from:", Field::From),
        ("to:", Field::To),
        ("subject:", Field::Subject),
        ("has:", Field::Has),
        ("is:", Field::Is),
        ("before:", Field::Before),
        ("after:", Field::After),
        ("in:", Field::In),
        ("filename:", Field::Filename),
        ("larger:", Field::Larger),
        ("list:", Field::List),
    ] {
        let parsed = q(input);
        assert_eq!(parsed.filters().count(), 0, "{input} should not filter yet");
        let partial = parsed
            .partials()
            .next()
            .unwrap_or_else(|| panic!("{input} should be a partial"));
        assert_eq!(partial.field, field, "{input}");
        assert_eq!(partial.value, "", "{input}");
        assert_eq!(parsed.text_terms().count(), 0, "{input}");
    }
}

#[test]
fn half_typed_text_value_filters_immediately() {
    assert_eq!(filters("from:al"), vec![Filter::From("al".into())]);
    assert_eq!(
        filters("subject:quar"),
        vec![Filter::Subject("quar".into())]
    );
}

#[test]
fn half_typed_enumerated_value_is_a_partial_not_an_error() {
    for input in ["is:unr", "is:", "is:x", "has:att", "has:zz"] {
        let parsed = q(input);
        assert_eq!(parsed.filters().count(), 0, "{input}");
        assert_eq!(parsed.partials().count(), 1, "{input}");
    }
    let parsed = q("is:unr");
    assert_eq!(parsed.partials().next().unwrap().value, "unr");
}

#[test]
fn half_typed_date_is_a_partial_not_an_error() {
    for input in ["after:2026-", "after:20", "before:au", "after:notadate"] {
        let parsed = q(input);
        assert_eq!(parsed.filters().count(), 0, "{input} should not filter");
        assert_eq!(parsed.partials().count(), 1, "{input} should be partial");
    }
}

#[test]
fn an_impossible_date_is_a_partial_not_an_error() {
    assert_eq!(q("after:2026-13-45").partials().count(), 1);
    assert_eq!(q("after:2026-02-30").partials().count(), 1);
}

#[test]
fn half_typed_size_is_a_partial_not_an_error() {
    for input in ["larger:", "larger:big", "larger:M", "larger:1X"] {
        let parsed = q(input);
        assert_eq!(parsed.filters().count(), 0, "{input}");
        assert_eq!(parsed.partials().count(), 1, "{input}");
    }
}

#[test]
fn an_unknown_operator_is_free_text() {
    assert_eq!(text("foo:bar"), vec!["foo:bar".to_string()]);
    assert_eq!(
        text("https://example.com"),
        vec!["https://example.com".to_string()]
    );
}

#[test]
fn a_lone_colon_is_free_text() {
    assert_eq!(text(":"), vec![":".to_string()]);
}

#[test]
fn every_prefix_of_a_complex_query_parses_cleanly() {
    let full = r#"-from:alice@example.com to:bob subject:"quarterly report" has:attach is:unread before:2026-02-01 after:aug1 in:archive filename:contract.pdf larger:1.5M list:lkml kubernetes -docker "release notes""#;
    for end in 0..=full.len() {
        if !full.is_char_boundary(end) {
            continue;
        }
        let prefix = &full[..end];
        let parsed = parse(prefix, today());
        let mut cursor = 0usize;
        for token in parsed.tokens() {
            assert!(
                token.span.start >= cursor,
                "overlapping spans in {prefix:?}"
            );
            assert!(
                token.span.end <= prefix.len(),
                "span past end in {prefix:?}"
            );
            assert!(
                token.span.start <= token.span.end,
                "inverted span in {prefix:?}"
            );
            assert_eq!(
                &prefix[token.span.start..token.span.end],
                token.raw,
                "raw does not match its span in {prefix:?}"
            );
            cursor = token.span.end;
        }
        let _ = parsed.fts_match();
    }
}

#[test]
fn growing_a_query_one_character_at_a_time_never_panics() {
    let inputs = [
        "from:lena after:aug1 has:attach",
        r#"subject:"re: invoice" -is:unread larger:1M"#,
        "\u{1f600} from:josé in:Travées/2026 \"naïve phrase\"",
        "::::",
        "----",
        "\"\"\"\"",
        "a:b:c:d",
        "  \t\n  ",
    ];
    for input in inputs {
        for end in 0..=input.len() {
            if input.is_char_boundary(end) {
                let _ = parse(&input[..end], today());
            }
        }
    }
}

#[test]
fn iso_dates() {
    let cases = [
        ("after:2026-01-01", date(2026, 1, 1)),
        ("after:2026/01/01", date(2026, 1, 1)),
        ("after:2026-1-1", date(2026, 1, 1)),
        ("after:20260101", date(2026, 1, 1)),
        ("after:2026.01.01", date(2026, 1, 1)),
    ];
    for (input, expected) in cases {
        assert_eq!(filters(input), vec![Filter::After(expected)], "{input}");
    }
}

#[test]
fn loose_month_name_dates() {
    let cases = [
        ("after:aug1", date(2026, 8, 1)),
        ("after:Aug1", date(2026, 8, 1)),
        ("after:august1", date(2026, 8, 1)),
        ("after:aug-1", date(2026, 8, 1)),
        ("after:1aug", date(2026, 8, 1)),
        ("after:aug1,2025", date(2025, 8, 1)),
        ("after:aug-1-2025", date(2025, 8, 1)),
        (r#"after:"august 1""#, date(2026, 8, 1)),
        (r#"after:"1 august 2025""#, date(2025, 8, 1)),
        ("after:sept1", date(2025, 9, 1)),
    ];
    for (input, expected) in cases {
        assert_eq!(filters(input), vec![Filter::After(expected)], "{input}");
    }
}

#[test]
fn a_bare_month_name_is_the_first_of_that_month() {
    assert_eq!(filters("after:aug"), vec![Filter::After(date(2026, 8, 1))]);
    assert_eq!(filters("after:dec"), vec![Filter::After(date(2025, 12, 1))]);
}

#[test]
fn numeric_dates_without_a_year_infer_the_most_recent_past_year() {
    assert_eq!(filters("after:8/1"), vec![Filter::After(date(2026, 8, 1))]);
    assert_eq!(filters("after:9/1"), vec![Filter::After(date(2025, 9, 1))]);
}

#[test]
fn month_day_year_numeric_dates() {
    assert_eq!(
        filters("after:1/2/2026"),
        vec![Filter::After(date(2026, 1, 2))]
    );
}

#[test]
fn relative_dates() {
    let cases = [
        ("after:today", date(2026, 8, 22)),
        ("after:yesterday", date(2026, 8, 21)),
        ("after:last-week", date(2026, 8, 15)),
        (r#"after:"last week""#, date(2026, 8, 15)),
        ("after:lastweek", date(2026, 8, 15)),
        (r#"after:"last month""#, date(2026, 7, 22)),
        (r#"after:"last quarter""#, date(2026, 5, 22)),
        (r#"after:"last year""#, date(2025, 8, 22)),
        ("after:7d", date(2026, 8, 15)),
        ("after:2w", date(2026, 8, 8)),
        ("after:3m", date(2026, 5, 22)),
        ("after:1y", date(2025, 8, 22)),
        (r#"after:"3 days ago""#, date(2026, 8, 19)),
    ];
    for (input, expected) in cases {
        assert_eq!(filters(input), vec![Filter::After(expected)], "{input}");
    }
}

#[test]
fn relative_dates_clamp_at_month_ends() {
    let parsed = parse(r#"after:"last month""#, date(2026, 3, 31));
    assert_eq!(
        parsed
            .filters()
            .map(|c| c.filter.clone())
            .collect::<Vec<_>>(),
        vec![Filter::After(date(2026, 2, 28))]
    );
}

#[test]
fn match_expression_only_carries_free_text() {
    let parsed = q("from:alice kubernetes migration");
    assert_eq!(
        parsed.fts_match().as_deref(),
        Some(r#""kubernetes" AND "migration""#)
    );
}

#[test]
fn match_expression_is_none_when_there_is_no_free_text() {
    assert_eq!(q("from:alice is:unread").fts_match(), None);
}

#[test]
fn match_expression_quotes_phrases() {
    let parsed = q(r#""quarterly report""#);
    assert_eq!(parsed.fts_match().as_deref(), Some(r#""quarterly report""#));
}

#[test]
fn match_expression_escapes_embedded_quotes() {
    let parsed = q(r#""say ""#);
    let expr = parsed.fts_match().unwrap();
    assert!(expr.starts_with('"') && expr.ends_with('"'), "{expr}");
}

#[test]
fn match_expression_uses_not_for_negated_text() {
    let parsed = q("kubernetes -docker");
    assert_eq!(
        parsed.fts_match().as_deref(),
        Some(r#"("kubernetes") NOT ("docker")"#)
    );
}

#[test]
fn match_expression_is_none_when_only_negated_text_is_present() {
    // FTS5 has no unary NOT; the executor must handle exclusion itself.
    let parsed = q("-docker");
    assert_eq!(parsed.fts_match(), None);
    assert_eq!(parsed.text_terms().count(), 1);
}

#[test]
fn match_expression_strips_fts_syntax_from_user_text() {
    let parsed = q("kubernetes AND (docker OR podman)*");
    let expr = parsed.fts_match().unwrap();
    for term in expr.split(" AND ") {
        assert!(term.starts_with('"') && term.ends_with('"'), "{expr}");
    }
}

#[test]
fn tokens_carry_their_source_span_in_order() {
    let input = "from:lena after:aug1 has:attach";
    let parsed = q(input);
    let spans: Vec<(usize, usize)> = parsed
        .tokens()
        .iter()
        .map(|t| (t.span.start, t.span.end))
        .collect();
    assert_eq!(spans, vec![(0, 9), (10, 20), (21, 31)]);
    for token in parsed.tokens() {
        assert_eq!(&input[token.span.start..token.span.end], token.raw);
    }
}

#[test]
fn a_negated_token_span_includes_the_dash() {
    let input = "-from:bob";
    let parsed = q(input);
    let token = &parsed.tokens()[0];
    assert_eq!((token.span.start, token.span.end), (0, input.len()));
    assert_eq!(token.raw, "-from:bob");
}

#[test]
fn a_quoted_token_span_includes_the_quotes() {
    let input = r#"subject:"quarterly report" x"#;
    let parsed = q(input);
    let token = &parsed.tokens()[0];
    assert_eq!(token.raw, r#"subject:"quarterly report""#);
}

#[test]
fn every_token_reports_the_field_it_belongs_to() {
    let parsed = q("from:lena is: kubernetes");
    let fields: Vec<Option<Field>> = parsed.tokens().iter().map(|t| t.field()).collect();
    assert_eq!(fields, vec![Some(Field::From), Some(Field::Is), None]);
}

#[test]
fn field_keywords_round_trip() {
    for field in Field::ALL {
        assert_eq!(Field::parse(field.keyword()), Some(*field));
    }
}

#[test]
fn parsing_is_deterministic_for_a_given_reference_date() {
    let input = "from:alice after:yesterday has:attach kubernetes";
    let a = parse(input, today());
    let b = parse(input, today());
    assert_eq!(a, b);
}

#[test]
fn the_reference_date_is_the_only_source_of_now() {
    let input = "after:yesterday";
    assert_eq!(
        parse(input, date(2020, 1, 1))
            .filters()
            .map(|c| c.filter.clone())
            .collect::<Vec<_>>(),
        vec![Filter::After(date(2019, 12, 31))]
    );
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

#[test]
fn fuzzing_the_parser_with_query_shaped_noise_never_errors() {
    let alphabet: Vec<&str> = vec![
        "from:",
        "to:",
        "subject:",
        "has:",
        "is:",
        "before:",
        "after:",
        "in:",
        "filename:",
        "larger:",
        "smaller:",
        "list:",
        "-",
        "\"",
        ":",
        " ",
        "  ",
        "\t",
        "a",
        "z1",
        "aug1",
        "2026-01-01",
        "1M",
        "unread",
        "attach",
        "last week",
        "@",
        "/",
        ".",
        ",",
        "é",
        "🙂",
        "AND",
        "*",
        "(",
        ")",
        "NEAR",
        "^",
    ];
    let mut rng = Lcg(0x5eed_1234);
    for _ in 0..4000 {
        let len = (rng.next() % 12) as usize;
        let mut input = String::new();
        for _ in 0..len {
            input.push_str(alphabet[(rng.next() as usize) % alphabet.len()]);
        }
        let parsed = parse(&input, today());

        let mut cursor = 0usize;
        for token in parsed.tokens() {
            assert!(token.span.start >= cursor, "{input:?}");
            assert!(token.span.end <= input.len(), "{input:?}");
            assert_eq!(
                &input[token.span.start..token.span.end],
                token.raw,
                "{input:?}"
            );
            cursor = token.span.end;
        }
        assert_eq!(
            parsed.filters().count() + parsed.partials().count() + parsed.text_terms().count(),
            parsed.tokens().len(),
            "{input:?}"
        );
        let _ = parsed.fts_match();
    }
}

#[test]
fn label_operator() {
    assert_eq!(filters("label:Atlas"), vec![Filter::Label("Atlas".into())]);
    assert_eq!(
        q("label:Atlas").tokens()[0].field(),
        Some(Field::Label),
        "a label chip names its own field"
    );
}

#[test]
fn a_quoted_label_keeps_its_spaces() {
    assert_eq!(
        filters(r#"label:"Q3 close" budget"#),
        vec![Filter::Label("Q3 close".into())]
    );
    assert_eq!(text(r#"label:"Q3 close" budget"#), vec!["budget"]);
}

#[test]
fn a_label_can_be_excluded() {
    let parsed = q("-label:atlas");
    let clause = parsed.filters().next().expect("a filter");
    assert!(clause.negated);
    assert_eq!(clause.filter, Filter::Label("atlas".into()));
}

#[test]
fn label_with_no_value_yet_is_a_partial() {
    let parsed = q("label:");
    let partial = parsed.partials().next().expect("label: is a partial");
    assert_eq!(partial.field, Field::Label);
    assert_eq!(partial.value, "");
    assert_eq!(parsed.filters().count(), 0);
}

#[test]
fn has_action_and_has_actions_are_the_open_marker_filter() {
    assert_eq!(filters("has:action"), vec![Filter::HasAction]);
    assert_eq!(filters("has:actions"), vec![Filter::HasAction]);
    assert_eq!(filters("has:Action"), vec![Filter::HasAction]);
    assert_eq!(Filter::HasAction.field(), Field::Has);
}

#[test]
fn has_action_can_be_excluded() {
    let parsed = q("-has:action");
    let clause = parsed.filters().next().expect("a filter");
    assert!(clause.negated);
    assert_eq!(clause.filter, Filter::HasAction);
}

#[test]
fn a_half_typed_has_value_is_still_a_partial() {
    let parsed = q("has:act");
    assert_eq!(parsed.filters().count(), 0);
    let partial = parsed.partials().next().expect("has:act is a partial");
    assert_eq!(partial.field, Field::Has);
    assert_eq!(partial.value, "act");
}

#[test]
fn label_and_has_action_compose_with_the_rest() {
    assert_eq!(
        filters("from:ada label:atlas has:action has:attach budget"),
        vec![
            Filter::From("ada".into()),
            Filter::Label("atlas".into()),
            Filter::HasAction,
            Filter::HasAttachment,
        ]
    );
}

fn set(members: Vec<Filter>) -> Filter {
    Filter::any_of(members).expect("a set of one field")
}

#[test]
fn braces_after_an_operator_hold_either_of_several_values() {
    let parsed = q("from:{ada tomas} budget");
    assert_eq!(parsed.tokens().len(), 2, "the set is one token");
    assert_eq!(parsed.tokens()[0].raw, "from:{ada tomas}");
    assert_eq!(
        filters("from:{ada tomas} budget"),
        vec![set(vec![
            Filter::From("ada".into()),
            Filter::From("tomas".into())
        ])]
    );
    assert_eq!(text("from:{ada tomas} budget"), vec!["budget"]);
    let held = filters("from:{ada tomas}");
    assert_eq!(held[0].field(), Field::From);
    assert_eq!(
        held[0].alternatives(),
        [Filter::From("ada".into()), Filter::From("tomas".into())]
    );
}

#[test]
fn a_set_member_may_be_quoted() {
    assert_eq!(
        filters(r#"label:{"Q3 close" atlas}"#),
        vec![set(vec![
            Filter::Label("Q3 close".into()),
            Filter::Label("atlas".into())
        ])]
    );
    assert_eq!(
        filters(r#"in:{"a}b" Archive}"#),
        vec![set(vec![
            Filter::In("a}b".into()),
            Filter::In("Archive".into())
        ])],
        "a quote suspends the closing brace"
    );
}

#[test]
fn a_negated_set_excludes_every_value() {
    let parsed = q("-to:{ada tomas}");
    let clause = parsed.filters().next().expect("a filter");
    assert!(clause.negated);
    assert_eq!(
        clause.filter,
        set(vec![Filter::To("ada".into()), Filter::To("tomas".into())])
    );
}

#[test]
fn one_value_in_braces_is_the_plain_clause() {
    assert_eq!(filters("from:{ada}"), vec![Filter::From("ada".into())]);
    assert_eq!(
        filters("label:{ \"Q3 close\" }"),
        vec![Filter::Label("Q3 close".into())]
    );
}

#[test]
fn a_half_typed_set_is_a_partial() {
    for (input, value) in [
        ("from:{ada", "{ada"),
        ("from:{ada tomas", "{ada tomas"),
        ("from:{", "{"),
        ("from:{}", "{}"),
        ("from:{ }", "{ }"),
        ("from:{ada}x", "{ada}x"),
        ("is:{unread flagged}", "{unread flagged}"),
        ("after:{jan feb}", "{jan feb}"),
        ("from:{ada {tomas}}", "{ada {tomas}}"),
    ] {
        let parsed = q(input);
        assert_eq!(parsed.tokens().len(), 1, "{input:?} is one token");
        assert_eq!(parsed.filters().count(), 0, "{input:?} constrains nothing");
        let partial = parsed
            .partials()
            .next()
            .unwrap_or_else(|| panic!("{input:?} is a partial"));
        assert_eq!(partial.value, value, "{input:?}");
    }
}

#[test]
fn an_open_set_runs_to_the_end_as_an_open_quote_does() {
    let parsed = q("budget from:{ada tomas");
    assert_eq!(parsed.tokens().len(), 2);
    assert_eq!(text("budget from:{ada tomas"), vec!["budget"]);
}

#[test]
fn a_brace_anywhere_else_is_the_character_it_was() {
    assert_eq!(text("{ada tomas}"), vec!["{ada", "tomas}"]);
    assert_eq!(text("foo:{ada tomas}"), vec!["foo:{ada", "tomas}"]);
    assert_eq!(
        filters("subject:a{b c}"),
        vec![Filter::Subject("a{b".into())]
    );
}

#[test]
fn a_set_only_holds_one_name_valued_field() {
    use postio_search::query::AnyOf;
    assert!(AnyOf::new(vec![Filter::From("ada".into())]).is_none());
    assert!(AnyOf::new(vec![]).is_none());
    assert!(AnyOf::new(vec![Filter::From("ada".into()), Filter::To("bo".into())]).is_none());
    assert!(AnyOf::new(vec![Filter::HasAttachment, Filter::HasAction]).is_none());
    let inner = set(vec![Filter::From("a".into()), Filter::From("b".into())]);
    assert!(AnyOf::new(vec![inner, Filter::From("c".into())]).is_none());
    assert_eq!(
        Filter::any_of(vec![Filter::Label("atlas".into())]),
        Some(Filter::Label("atlas".into())),
        "one member is that filter"
    );
    assert!(Field::From.takes_set() && Field::Label.takes_set() && Field::In.takes_set());
    assert!(!Field::Is.takes_set() && !Field::Header.takes_set() && !Field::After.takes_set());
}

mod quick_add {
    use jiff::{SignedDuration, ZonedDateTime};
    use postio_search::quick_add::{Defaults, Found, Length, QuickAdd, When, parse};

    fn now() -> ZonedDateTime {
        jiff::civil::datetime(2026, 9, 28, 11, 20, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::fixed(jiff::tz::offset(2)))
            .unwrap()
    }

    fn defaults() -> Defaults {
        Defaults {
            length: SignedDuration::from_mins(30),
            lengths: vec![("lunch".to_owned(), SignedDuration::from_hours(1))],
            calendars: vec![
                "Work".to_owned(),
                "Personal".to_owned(),
                "Team Offsite".to_owned(),
            ],
        }
    }

    fn when_words(when: &When) -> String {
        match when {
            When::AllDay(day) => format!("{} all day", day.strftime("%a %-d %b")),
            When::At { start, end, .. } => format!(
                "{} {}-{}",
                start.strftime("%a %-d %b"),
                start.strftime("%H:%M"),
                end.strftime("%H:%M")
            ),
        }
    }

    struct Row {
        line: &'static str,
        what: &'static str,
        when: Option<&'static str>,
        place: Option<&'static str>,
        invitees: &'static [&'static str],
        calendar: Option<&'static str>,
        reminder: Option<i64>,
    }

    const fn row(line: &'static str, what: &'static str, when: Option<&'static str>) -> Row {
        Row {
            line,
            what,
            when,
            place: None,
            invitees: &[],
            calendar: None,
            reminder: None,
        }
    }

    fn seen(line: &str, parsed: &QuickAdd) -> String {
        format!(
            "{line}: what {:?} when {:?} place {:?} invitees {:?} calendar {:?} reminder {:?}",
            parsed.what.value,
            parsed.when.as_ref().map(|when| when_words(&when.value)),
            parsed.place.as_ref().map(|place| &place.value),
            parsed
                .invitees
                .iter()
                .map(|name| &name.value)
                .collect::<Vec<_>>(),
            parsed.calendar.as_ref().map(|calendar| &calendar.value),
            parsed
                .reminder
                .as_ref()
                .map(|reminder| reminder.value.as_mins()),
        )
    }

    #[test]
    fn a_table_of_typed_lines_reads_into_its_fields() {
        let rows = [
            Row {
                place: Some("Harbor Café"),
                invitees: &["Ana"],
                ..row(
                    "Lunch with Ana thursday 12:30 at Harbor Café",
                    "Lunch with Ana",
                    Some("Thu 1 Oct 12:30-13:30"),
                )
            },
            row(
                "Dentist tomorrow 3pm",
                "Dentist",
                Some("Tue 29 Sep 15:00-15:30"),
            ),
            row(
                "Standup today 4:30pm",
                "Standup",
                Some("Mon 28 Sep 16:30-17:00"),
            ),
            row(
                "Call the bank at 16:00",
                "Call the bank",
                Some("Mon 28 Sep 16:00-16:30"),
            ),
            row(
                "Review next tuesday 10am",
                "Review",
                Some("Tue 29 Sep 10:00-10:30"),
            ),
            row(
                "Ship the release in 2 hours",
                "Ship the release",
                Some("Mon 28 Sep 13:20-13:50"),
            ),
            row(
                "Design review friday 3-4pm",
                "Design review",
                Some("Fri 2 Oct 15:00-16:00"),
            ),
            row(
                "Retro 11-1pm thursday",
                "Retro",
                Some("Thu 1 Oct 11:00-13:00"),
            ),
            row(
                "Planning wednesday 10:00 to 11:30",
                "Planning",
                Some("Wed 30 Sep 10:00-11:30"),
            ),
            row("Offsite friday", "Offsite", Some("Fri 2 Oct all day")),
            row(
                "Mum's birthday tomorrow",
                "Mum's birthday",
                Some("Tue 29 Sep all day"),
            ),
            row(
                "Team lunch next week",
                "Team lunch",
                Some("Mon 5 Oct all day"),
            ),
            row(
                "Interview 10/2 11am",
                "Interview",
                Some("Fri 2 Oct 11:00-11:30"),
            ),
            row("Drinks at 6pm", "Drinks", Some("Mon 28 Sep 18:00-18:30")),
            Row {
                place: Some("The Anchor"),
                ..row(
                    "Drinks at The Anchor at 6pm",
                    "Drinks",
                    Some("Mon 28 Sep 18:00-18:30"),
                )
            },
            Row {
                place: Some("Blue Door"),
                ..row(
                    "Coffee @ Blue Door tomorrow 8am",
                    "Coffee",
                    Some("Tue 29 Sep 08:00-08:30"),
                )
            },
            Row {
                place: Some("Luigi's"),
                invitees: &["Sam"],
                ..row(
                    "Dinner with Sam at Luigi's 19:30",
                    "Dinner with Sam",
                    Some("Mon 28 Sep 19:30-20:00"),
                )
            },
            row(
                "Look at the report friday",
                "Look at the report",
                Some("Fri 2 Oct all day"),
            ),
            Row {
                invitees: &["Ana", "Ben Ruiz"],
                calendar: Some("Work"),
                ..row(
                    "Sync with Ana and Ben Ruiz monday 2pm on work",
                    "Sync with Ana and Ben Ruiz",
                    Some("Mon 28 Sep 14:00-14:30"),
                )
            },
            Row {
                calendar: Some("Personal"),
                ..row(
                    "Gym tomorrow 7am #personal",
                    "Gym",
                    Some("Tue 29 Sep 07:00-07:30"),
                )
            },
            Row {
                calendar: Some("Team Offsite"),
                ..row(
                    "Kickoff friday on Team Offsite",
                    "Kickoff",
                    Some("Fri 2 Oct all day"),
                )
            },
            Row {
                reminder: Some(15),
                ..row(
                    "Board call friday 9am remind me 15 minutes before",
                    "Board call",
                    Some("Fri 2 Oct 09:00-09:30"),
                )
            },
            Row {
                reminder: Some(60),
                ..row(
                    "Flight oct 12 6:45am an hour before",
                    "Flight",
                    Some("Mon 12 Oct 06:45-07:15"),
                )
            },
            row(
                "Workshop friday 9am for 3 hours",
                "Workshop",
                Some("Fri 2 Oct 09:00-12:00"),
            ),
            row(
                "Read the quarterly report",
                "Read the quarterly report",
                None,
            ),
            row("Read 2 chapters", "Read 2 chapters", None),
            row(
                "Pick up the morning paper",
                "Pick up the morning paper",
                None,
            ),
            row("Coffee with the team", "Coffee with the team", None),
            row("Tag it #urgent", "Tag it #urgent", None),
        ];
        for row in rows {
            let parsed = parse(row.line, now(), &defaults());
            let expected = format!(
                "{}: what {:?} when {:?} place {:?} invitees {:?} calendar {:?} reminder {:?}",
                row.line, row.what, row.when, row.place, row.invitees, row.calendar, row.reminder,
            );
            assert_eq!(seen(row.line, &parsed), expected);
        }
    }

    fn words(line: &str, found: &Found<impl Sized>) -> String {
        found.words(line)
    }

    #[test]
    fn each_field_names_the_words_it_came_from() {
        let line = "Lunch with Ana thursday 12:30 at Harbor Café";
        let parsed = parse(line, now(), &defaults());
        assert_eq!(words(line, &parsed.what), "Lunch with Ana");
        assert_eq!(words(line, parsed.when.as_ref().unwrap()), "thursday 12:30");
        assert_eq!(
            words(line, parsed.place.as_ref().unwrap()),
            "at Harbor Café"
        );
        assert_eq!(words(line, &parsed.invitees[0]), "Ana");
    }

    #[test]
    fn the_title_keeps_words_on_both_sides_of_the_time() {
        let line = "Call Bob at 3pm about taxes";
        let parsed = parse(line, now(), &defaults());
        assert_eq!(parsed.what.value, "Call Bob about taxes");
        assert_eq!(words(line, &parsed.what), "Call Bob about taxes");
        assert_eq!(
            parsed.what.from.len(),
            2,
            "two runs of words: {:?}",
            parsed.what.from
        );
    }

    #[test]
    fn the_length_says_where_it_came_from() {
        let length = |line: &str| match parse(line, now(), &defaults()).when.unwrap().value {
            When::At { length, .. } => length,
            When::AllDay(_) => panic!("{line} is timed"),
        };
        assert_eq!(
            length("Lunch thursday 12:30"),
            Length::Keyword("lunch".to_owned())
        );
        assert_eq!(length("Call thursday 12:30"), Length::Default);
        assert_eq!(length("Call thursday 12-1pm"), Length::Typed);
        assert_eq!(length("Call thursday 12:30 for 45 min"), Length::Typed);
    }
}

#[test]
fn what_a_search_by_meaning_must_obey_is_the_filters_and_the_words_ruled_out() {
    let query = parse("from:ada lease -spam", jiff::civil::date(2026, 12, 6));
    let kept = query.predicates();
    assert_eq!(kept.filters().count(), 1);
    let words: Vec<(&str, bool)> = kept
        .text_terms()
        .map(|term| (term.value.as_str(), term.negated))
        .collect();
    assert_eq!(words, [("spam", true)]);
}
